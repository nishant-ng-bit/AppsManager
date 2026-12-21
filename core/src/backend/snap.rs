//! Snap backend.
//!
//! Snaps are the one ecosystem here with a genuinely useful enable/disable switch, and
//! the one where the same package legitimately exists several times over: snapd keeps the
//! previous revision of everything so it can roll back. Those superseded revisions are
//! usually the single largest block of reclaimable disk space on an Ubuntu machine, and
//! modelling revisions as first-class items is what lets us offer them.

use anyhow::{Context, Result};
use std::collections::HashMap;

use crate::cmd;
use crate::model::*;

/// Where snapd keeps the squashfs image for every installed revision. The files are
/// root-only but their sizes are readable, which is all we need.
const SNAP_BLOB_DIR: &str = "/var/lib/snapd/snaps";

/// Where snapd writes the desktop launchers it exports to the session, named
/// `<snap>_<app>.desktop`. Matching against these is what lets a snap be looked up in the
/// desktop's usage history — and snaps are most of what a person actually launches on
/// Ubuntu, so without this the usage feature would miss the interesting half of the system.
const SNAP_DESKTOP_DIR: &str = "/var/lib/snapd/desktop/applications";

/// Base and framework snaps that other snaps run inside. Removing one breaks every snap
/// built on it, which on Ubuntu includes parts of the default desktop.
const RUNTIME_PREFIXES: &[&str] = &[
    "core",
    "bare",
    "snapd",
    "gtk-common-themes",
    "gnome-",
    "kf5-",
    "kf6-",
    "qt5-",
    "qt6-",
    "mesa-",
    "ffmpeg-",
];

pub struct Snap {
    available: bool,
}

impl Snap {
    pub fn new() -> Self {
        Self {
            available: cmd::have("snap"),
        }
    }
}

/// One row of `snap list --all` — that is, one *revision*, not one snap.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnapRevision {
    pub name: String,
    pub version: String,
    pub revision: String,
    pub tracking: String,
    pub publisher: String,
    /// Comma-separated flags from the Notes column: `base`, `disabled`, `classic`, …
    pub notes: Vec<String>,
}

impl SnapRevision {
    /// snapd only ever runs one revision of a snap; the others are kept for rollback and
    /// are marked disabled.
    pub fn is_disabled(&self) -> bool {
        self.notes.iter().any(|n| n == "disabled")
    }

    /// A base or framework snap that other snaps execute inside.
    pub fn is_base(&self) -> bool {
        self.notes.iter().any(|n| n == "base")
    }

    /// Something other snaps run inside, rather than something a person launches.
    ///
    /// The `base` note alone is not enough: `gnome-46-2404` and `mesa-2404` are *content*
    /// snaps, not bases, so snapd does not flag them — yet a 644 MB GNOME runtime has no
    /// business appearing in a list of the user's applications, and rating one removable
    /// would be worse.
    ///
    /// Beyond the known prefixes, Canonical's content snaps are named for the Ubuntu
    /// release they target — `mesa-2404`, `gnome-46-2404`, `ffmpeg-2404` — so a trailing
    /// `-YYMM` platform suffix is treated as a runtime marker too. Both rules only ever
    /// escalate caution, so a false positive costs the user a listing, not their desktop.
    pub fn is_runtime(&self) -> bool {
        self.is_base()
            || self.name == "snapd"
            || RUNTIME_PREFIXES.iter().any(|p| self.name.starts_with(p))
            || has_platform_suffix(&self.name)
    }
}

/// Whether a snap name ends in an Ubuntu release stamp such as `-2404` or `-2204`.
///
/// Canonical's content snaps are versioned against the Ubuntu release they build for, so this
/// suffix is a reliable marker for "runtime other snaps consume". Four digits, first pair a
/// plausible year (20–39) and second a month, to avoid catching an application that merely
/// ends in a number.
fn has_platform_suffix(name: &str) -> bool {
    let Some((_, tail)) = name.rsplit_once('-') else {
        return false;
    };
    if tail.len() != 4 || !tail.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    let year: u32 = tail[..2].parse().unwrap_or(0);
    let month: u32 = tail[2..].parse().unwrap_or(0);
    (20..=39).contains(&year) && (1..=12).contains(&month)
}

/// Parse `snap list --all`.
///
/// The output is a fixed six-column table with a header row:
/// ```text
/// Name             Version    Rev   Tracking       Publisher     Notes
/// core22           20260410   2437  latest/stable  canonical**   base
/// core22           20260225   2411  latest/stable  canonical**   base,disabled
/// ```
/// Columns are whitespace-separated and none of the values contain spaces, so a plain
/// split is correct and survives snapd changing its column widths.
pub fn parse_snap_list(output: &str) -> Vec<SnapRevision> {
    output
        .lines()
        .skip(1) // header
        .filter_map(|line| {
            let f: Vec<&str> = line.split_whitespace().collect();
            if f.len() < 6 {
                return None;
            }
            Some(SnapRevision {
                name: f[0].to_string(),
                version: f[1].to_string(),
                revision: f[2].to_string(),
                tracking: f[3].to_string(),
                publisher: f[4].to_string(),
                notes: f[5]
                    .split(',')
                    .map(str::trim)
                    .filter(|n| !n.is_empty() && *n != "-")
                    .map(str::to_string)
                    .collect(),
            })
        })
        .collect()
}

/// Size and install time of every revision's squashfs image, keyed by `"name_revision"`.
///
/// The mtime is snapd's own record of when it downloaded that revision, which is the only
/// install date available — `snap list` does not report one. It matters for more than display:
/// without it the access-time fallback has no install to compare against and would credit a
/// filesystem scan as a use.
fn read_blobs() -> HashMap<String, (u64, Option<i64>)> {
    use std::time::UNIX_EPOCH;

    let Ok(dir) = std::fs::read_dir(SNAP_BLOB_DIR) else {
        return HashMap::new();
    };
    dir.flatten()
        .filter_map(|e| {
            let path = e.path();
            let key = path.file_stem()?.to_str()?.to_string();
            let meta = e.metadata().ok()?;
            let installed_at = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_secs() as i64);
            Some((key, (meta.len(), installed_at)))
        })
        .collect()
}

#[derive(Debug, Clone, Default)]
struct SnapDesktopMeta {
    ids: Vec<String>,
    display_name: Option<String>,
    summary: Option<String>,
    icon: Option<String>,
    categories: Option<String>,
}

/// Desktop launcher file names and metadata grouped by the snap that owns them.
fn read_desktop_meta() -> HashMap<String, SnapDesktopMeta> {
    let Ok(dir) = std::fs::read_dir(SNAP_DESKTOP_DIR) else {
        return HashMap::new();
    };
    let mut out: HashMap<String, SnapDesktopMeta> = HashMap::new();
    for entry in dir.flatten() {
        let path = entry.path();
        let file_name = entry.file_name();
        let Some(name) = file_name.to_str() else {
            continue;
        };
        if !name.ends_with(".desktop") {
            continue;
        }
        if let Some((snap, _)) = name.split_once('_') {
            let meta = out.entry(snap.to_string()).or_default();
            meta.ids.push(name.to_string());
            if meta.display_name.is_none() {
                if let Some((n, c, ico, cat)) =
                    super::apt::parse_desktop_entry(&path.to_string_lossy())
                {
                    meta.display_name = Some(n);
                    meta.summary = c;
                    meta.icon = ico.and_then(|i| crate::model::resolve_icon_data_uri(&i));
                    meta.categories = cat;
                }
            }
        }
    }
    out
}

/// Snaps deliberately contribute no executable path to the usage lookup.
///
/// Every wrapper in `/snap/bin` is a symlink to `/usr/bin/snap` — verified: `/snap/bin/pinta`
/// and `/snap/bin/antigravity-cli` both resolve there. Following one and reading its access
/// time therefore reports when *any* snap last ran, which would mark every snap on the system
/// as used today. Snaps rely on the desktop launcher history instead, which is per-application
/// and correct.
const NO_BINARIES: &[String] = &[];

/// Classify one snap revision.
///
/// The interesting case is the superseded revision: snapd keeps the previous version of
/// every snap so it can roll back, and on a typical desktop that is well over a gigabyte
/// of squashfs images for versions that will never run again. Those are genuinely safe,
/// and they are worth calling out because nothing else on the system will.
fn classify(rev: &SnapRevision) -> Safety {
    if rev.is_disabled() {
        return Safety::new(
            SafetyTier::Safe,
            "Superseded revision",
            "A superseded revision, kept only so the snap could be rolled back. \
             Removing it frees disk space and does not affect the version you run.",
        );
    }

    if rev.name == "snapd" {
        return Safety::new(
            SafetyTier::Protected,
            "snapd itself",
            "snapd itself. Removing it would break every snap on the system.",
        );
    }

    if rev.is_runtime() {
        return Safety::new(
            SafetyTier::Protected,
            "Runtime other snaps use",
            "A base or framework snap that other snaps run inside. Removing it breaks \
             everything built on top of it.",
        );
    }

    Safety::new(
        SafetyTier::Risky,
        "You installed it",
        "A snap you installed. Nothing else depends on it, but removing it deletes the \
         application and, unless you take a snapshot, its data.",
    )
}

impl super::PackageBackend for Snap {
    fn id(&self) -> BackendId {
        BackendId::Snap
    }

    fn is_available(&self) -> bool {
        self.available
    }

    fn health(&self) -> BackendHealth {
        if !self.available {
            return BackendHealth::Absent;
        }
        // The `snap` command exists on systems where snapd has been masked or removed —
        // notably Linux Mint, which ships the binary but blocks the daemon. Detect it by
        // actually asking for the list rather than trusting the binary's presence.
        match cmd::run("snap", &["list"]) {
            Ok(r) if r.ok() => BackendHealth::Ready,
            Ok(r) if r.stderr.contains("cannot communicate with server") => {
                BackendHealth::DaemonStopped {
                    detail: "snapd is installed but not running, so snaps cannot be \
                             listed or changed."
                        .into(),
                    fix_unit: Some("snapd.socket".into()),
                }
            }
            Ok(r) => BackendHealth::Error {
                detail: r
                    .stderr
                    .lines()
                    .find(|l| !l.trim().is_empty())
                    .unwrap_or("snapd returned an error")
                    .to_string(),
            },
            Err(e) => BackendHealth::Error {
                detail: e.to_string(),
            },
        }
    }

    fn list(&self) -> Result<Vec<Item>> {
        let run = cmd::run("snap", &["list", "--all"]).context("listing snaps")?;
        let revisions = parse_snap_list(run.stdout_or_err("snap list --all")?);
        let blobs = read_blobs();
        let desktop_meta = read_desktop_meta();
        let usage_index = crate::usage::UsageIndex::load();

        Ok(revisions
            .iter()
            .map(|rev| {
                let inactive = rev.is_disabled();
                let disabled = inactive && revisions.iter().any(|r| r.name==rev.name && !r.is_disabled());
                let switched_off = inactive && !disabled;
                let current_off=switched_off && std::fs::read_link(format!("/snap/{}/current",rev.name)).ok()
                    .and_then(|p|p.file_name().map(|n|n.to_string_lossy().into_owned())).as_deref()==Some(&rev.revision);
                let blob = blobs.get(&format!("{}_{}", rev.name, rev.revision)).copied();
                let installed_at = blob.and_then(|(_, at)| at);
                // Revision is part of the id: a superseded revision is a distinct thing
                // the user can act on, separately from the version they actually run.
                let id = format!("snap:{}:{}", rev.name, rev.revision);
                let meta = desktop_meta.get(&rev.name);
                let display = if current_off {Some(format!("{} (disabled)",rev.name))} else if disabled {
                    Some(format!("{} (revision {}, superseded)", rev.name, rev.revision))
                } else {
                    meta.and_then(|m| m.display_name.clone())
                };

                Item {
                    id,
                    backend: BackendId::Snap,
                    name: rev.name.clone(),
                    display_name: display,
                    version: Some(rev.version.clone()),
                    summary: if disabled {
                        Some(format!("Revision {} (superseded)", rev.revision))
                    } else {
                        meta.and_then(|m| m.summary.clone()).or_else(|| {
                            Some(format!("Revision {} from {}", rev.revision, rev.publisher))
                        })
                    },
                    size_bytes: blob.map(|(size, _)| size),
                    install_reason: InstallReason::Manual,
                    safety: if switched_off {
                        Safety::new(if rev.is_runtime() || rev.name=="snapd" {SafetyTier::Protected} else {SafetyTier::Risky},
                            "Disabled snap", "Enable this app to manage it. Disabled revisions may still contain your data.")
                    } else { classify(rev) },
                    // Snaps have a boot-time on/off switch but no separate running state
                    // that we manage — that belongs to the app itself.
                    toggle: if disabled { ToggleKind::None } else { ToggleKind::EnableDisable },
                    is_running: None,
                    is_enabled: Some(!inactive),
                    usage: if disabled {
                        // A superseded revision cannot have been used — it is not the one
                        // that runs. Asking the history about it would attribute the active
                        // revision's usage to the dead one. Its install date is still worth
                        // showing, since it says how long the dead weight has been there.
                        Usage { installed_at, ..Default::default() }
                    } else {
                        usage_index.for_item(
                            meta.map(|m| m.ids.as_slice()).unwrap_or(&[]),
                            NO_BINARIES,
                            installed_at,
                        )
                    },
                    depends_on: Vec::new(),
                    required_by: Vec::new(),
                    is_application: !rev.is_runtime() && (current_off || (!inactive && meta.is_some_and(|m| m.display_name.is_some()))),
                    icon: meta.and_then(|m| m.icon.clone()),
                    category: meta.and_then(|m| m.categories.clone()),
                }
            })
            .collect())
    }

    fn toggle_support(&self) -> ToggleKind {
        ToggleKind::EnableDisable
    }

    fn updates(&self) -> Result<Vec<Update>> {
        let run = cmd::run("snap", &["refresh", "--list"]).context("checking snaps")?;
        run.stdout_or_err("Checking snap updates")?;
        // snapd says "All snaps up to date." on stdout and exits zero when there is
        // nothing to do; there is no table to parse in that case.
        if run.stdout.contains("All snaps up to date") {
            return Ok(Vec::new());
        }
        let installed: HashMap<String, String> = cmd::run("snap", &["list"])
            .map(|r| {
                parse_snap_list(&r.stdout)
                    .into_iter()
                    .map(|s| (s.name, s.version))
                    .collect()
            })
            .unwrap_or_default();

        Ok(parse_refresh_list(&run.stdout)
            .into_iter()
            .map(|(name, version, size)| Update {
                item_id: format!("snap:{name}"),
                backend: BackendId::Snap,
                current_version: installed.get(&name).cloned().unwrap_or_default(),
                new_version: version,
                download_bytes: size,
                // Base snaps carry the desktop session; refreshing one is normal but it
                // is not something to bundle into a blind one-click update.
                needs_attention: RUNTIME_PREFIXES.iter().any(|p| name.starts_with(p)),
                tier: SafetyTier::Risky,
                is_security: false,
                name,
            })
            .collect())
    }

    /// snapd's distinction is a snapshot, not a configuration directory.
    ///
    /// A plain `snap remove` saves the app's data first and keeps it for 31 days, so the removal
    /// is genuinely reversible. `--purge` skips that. A superseded revision has no data of its
    /// own, so no choice is offered for one — inventing a data question there would be noise.
    fn removal_options(&self, item: &Item) -> RemovalOptions {
        if item.is_enabled == Some(false) {
            return RemovalOptions {
                keep: RemovalOption {
                    action: Action::Remove,
                    label: "Remove this revision".into(),
                    detail: "Deletes only this superseded revision. The version you actually \
                             run and all of its data are untouched."
                        .into(),
                },
                purge: None,
                untouched: None,
            };
        }

        RemovalOptions {
            keep: RemovalOption {
                action: Action::Remove,
                label: "Remove, keep a snapshot".into(),
                detail: "snapd saves the app's data first and keeps it for 31 days, so you \
                         can restore it with `snap restore` if you change your mind."
                    .into(),
            },
            purge: Some(RemovalOption {
                action: Action::Purge,
                label: "Remove everything".into(),
                detail: "Deletes the app and its data without saving a snapshot. This cannot \
                         be undone."
                    .into(),
            }),
            untouched: Some(
                "Files you saved elsewhere in your home folder are not affected.".into(),
            ),
        }
    }

    fn plan(&self, action: Action, item: &Item) -> Result<ActionPlan> {
        // snapd has no dry-run mode, so unlike apt there is nothing to simulate. We
        // construct the plan from what we already know, and the honesty about that lives
        // in `raw_output` rather than in a fabricated package list.
        if item.is_enabled == Some(false)
            && ((item.toggle == ToggleKind::None && action != Action::Remove)
                || (item.toggle != ToggleKind::None && action != Action::Enable))
        {
            anyhow::bail!("Only the active revision can be changed.");
        }
        let (command, will_remove) = match action {
            Action::Remove | Action::Purge => {
                let mut c = vec!["snap".to_string(), "remove".to_string()];
                // Removing a specific superseded revision reclaims space without
                // touching the version in use.
                if item.is_enabled == Some(false) {
                    if let Some(rev) = item.id.rsplit(':').next() {
                        c.push("--revision".into());
                        c.push(rev.to_string());
                    }
                }
                if action == Action::Purge {
                    // Without this snapd keeps a snapshot of the app's data, which is
                    // usually wanted — so it is only skipped on an explicit purge.
                    c.push("--purge".into());
                }
                c.push(item.name.clone());
                (c, vec![item.name.clone()])
            }
            Action::Update => (
                vec!["snap".into(), "refresh".into(), item.name.clone()],
                vec![],
            ),
            Action::Enable => (
                vec!["snap".into(), "enable".into(), item.name.clone()],
                vec![],
            ),
            Action::Disable => (
                vec!["snap".into(), "disable".into(), item.name.clone()],
                vec![],
            ),
            other => anyhow::bail!(
                "{other:?} is not something a snap supports — snaps are enabled or \
                 disabled, not started and stopped."
            ),
        };

        Ok(ActionPlan {
            action,
            backend: BackendId::Snap,
            target: item.name.clone(),
            will_remove,
            will_install: Vec::new(),
            will_upgrade: Vec::new(),
            disk_delta_bytes: item
                .size_bytes
                .filter(|_| action.is_destructive())
                .map(|b| -(b as i64)),
            download_bytes: None,
            protected_casualties: Vec::new(),
            blocked_reason: None,
            command,
            requires_root: true,
            raw_output: "snapd does not provide a dry-run mode, so this plan is built \
                         from the snap's recorded state rather than from a simulation."
                .into(),
        })
    }
}

/// Parse `snap refresh --list` into `(name, new version, download size)`.
///
/// ```text
/// Name       Version  Rev   Size   Publisher   Notes
/// firefox    123.0    3600  256MB  mozilla**   -
/// ```
/// Same shape as `snap list` but with a Size column inserted, and snapd formats that size
/// for humans rather than in bytes.
pub fn parse_refresh_list(output: &str) -> Vec<(String, String, Option<u64>)> {
    output
        .lines()
        .skip(1)
        .filter_map(|line| {
            let f: Vec<&str> = line.split_whitespace().collect();
            if f.len() < 5 {
                return None;
            }
            Some((f[0].to_string(), f[1].to_string(), parse_human_size(f[3])))
        })
        .collect()
}

/// Parse snapd's human-readable sizes, e.g. `256MB`, `1.5GB`, `900kB`.
///
/// snapd uses decimal SI units in this output, so MB is 10^6 and not 2^20.
fn parse_human_size(s: &str) -> Option<u64> {
    let s = s.trim();
    let split = s.find(|c: char| c.is_alphabetic())?;
    let (number, unit) = s.split_at(split);
    let value: f64 = number.parse().ok()?;
    let multiplier = match unit.trim().to_ascii_uppercase().as_str() {
        "B" => 1_f64,
        "KB" => 1e3,
        "MB" => 1e6,
        "GB" => 1e9,
        "TB" => 1e12,
        _ => return None,
    };
    Some((value * multiplier) as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verbatim `snap list --all` from Ubuntu 26.04, including the case that matters:
    /// two revisions of the same snap, one of them superseded.
    const SNAP_LIST: &str = "\
Name                       Version                         Rev    Tracking         Publisher           Notes
antigravity-cli            1.1.12                          17     latest/stable    pfsmorigo*          disabled
antigravity-cli            1.1.13                          18     latest/stable    pfsmorigo*          -
bare                       1.0                             5      latest/stable    canonical**         base
core22                     20260410                        2437   latest/stable    canonical**         base
core22                     20260225                        2411   latest/stable    canonical**         base,disabled
firmware-updater           0+git.9e387e4                   224    1/stable/…       canonical**         disabled
";

    #[test]
    fn parses_every_revision_including_superseded_ones() {
        let revs = parse_snap_list(SNAP_LIST);
        assert_eq!(revs.len(), 6);

        let old = &revs[0];
        assert_eq!(old.name, "antigravity-cli");
        assert_eq!(old.revision, "17");
        assert!(old.is_disabled());

        let current = &revs[1];
        assert_eq!(current.revision, "18");
        assert!(!current.is_disabled());
        // A single dash in the Notes column means no flags at all.
        assert!(current.notes.is_empty());
    }

    #[test]
    fn reads_multiple_note_flags() {
        let revs = parse_snap_list(SNAP_LIST);
        let superseded_base = revs.iter().find(|r| r.revision == "2411").unwrap();
        assert!(superseded_base.is_base());
        assert!(superseded_base.is_disabled());
    }

    #[test]
    fn superseded_revisions_are_safe_even_for_a_base_snap() {
        // This is where the reclaimable gigabytes are: an old core22 image can never run
        // again, so protecting it would be protecting nothing.
        let revs = parse_snap_list(SNAP_LIST);
        let superseded = revs.iter().find(|r| r.revision == "2411").unwrap();
        assert_eq!(classify(superseded).tier, SafetyTier::Safe);
    }

    #[test]
    fn the_active_base_revision_is_protected() {
        let revs = parse_snap_list(SNAP_LIST);
        let active = revs
            .iter()
            .find(|r| r.name == "core22" && r.revision == "2437")
            .unwrap();
        assert_eq!(classify(active).tier, SafetyTier::Protected);
    }

    #[test]
    fn an_ordinary_snap_is_risky_not_safe() {
        let revs = parse_snap_list(SNAP_LIST);
        let app = revs.iter().find(|r| r.revision == "18").unwrap();
        assert_eq!(classify(app).tier, SafetyTier::Risky);
    }

    #[test]
    fn content_snaps_are_runtimes_even_without_the_base_note() {
        // snapd flags `core22` as a base but not `gnome-46-2404` or `mesa-2404`, which are
        // content snaps. Trusting the note alone put a 644 MB GNOME runtime in the user's
        // list of applications and rated it removable.
        let out = "\
Name            Version        Rev   Tracking       Publisher     Notes
gnome-46-2404   0+git.b31ceab  164   latest/stable  canonical**   -
mesa-2404       25.2.8         1839  latest/stable  canonical**   -
firefox         154.0-1        8763  latest/stable  mozilla**     -
";
        let revs = parse_snap_list(out);
        let gnome = &revs[0];
        let mesa = &revs[1];
        let firefox = &revs[2];

        assert!(gnome.is_runtime() && !gnome.is_base());
        assert!(mesa.is_runtime() && !mesa.is_base());
        assert!(!firefox.is_runtime());

        assert_eq!(classify(gnome).tier, SafetyTier::Protected);
        assert_eq!(classify(mesa).tier, SafetyTier::Protected);
        assert_eq!(classify(firefox).tier, SafetyTier::Risky);
    }

    #[test]
    fn the_platform_suffix_rule_does_not_catch_ordinary_names() {
        assert!(has_platform_suffix("mesa-2404"));
        assert!(has_platform_suffix("gnome-46-2404"));
        assert!(has_platform_suffix("ffmpeg-2204"));
        // A month of 99 is not a release stamp.
        assert!(!has_platform_suffix("something-2499"));
        // Nor is a year outside the plausible range, or the wrong number of digits.
        assert!(!has_platform_suffix("thing-1904"));
        assert!(!has_platform_suffix("blender-4"));
        assert!(!has_platform_suffix("code-12345"));
        assert!(!has_platform_suffix("firefox"));
    }

    #[test]
    fn parses_refresh_sizes_in_decimal_units() {
        let out = "\
Name       Version  Rev   Size   Publisher   Notes
firefox    123.0    3600  256MB  mozilla**   -
vlc        3.0.20   3777  1.5GB  videolan**  -
";
        let ups = parse_refresh_list(out);
        assert_eq!(ups.len(), 2);
        assert_eq!(ups[0].0, "firefox");
        assert_eq!(ups[0].2, Some(256_000_000));
        assert_eq!(ups[1].2, Some(1_500_000_000));
    }

    #[test]
    fn unparseable_sizes_are_reported_as_unknown_rather_than_zero() {
        assert_eq!(parse_human_size("wat"), None);
        assert_eq!(parse_human_size("12PB"), None);
        assert_eq!(parse_human_size("900kB"), Some(900_000));
    }
}
