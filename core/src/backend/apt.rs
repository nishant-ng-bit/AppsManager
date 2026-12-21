//! Debian / Ubuntu backend, built on `dpkg-query`, `apt-mark` and `apt-get -s`.
//!
//! The whole package set is read in a handful of process invocations rather than one per
//! package: a single `dpkg-query` dump gives every field we need, the reverse-dependency
//! graph is inverted in memory from that same dump, and `apt-cache depends --recurse`
//! is called once for the desktop closure. On a 2,000-package system this is the
//! difference between under a second and several minutes.

use anyhow::{Context, Result};
use std::collections::{HashMap, HashSet};

use crate::cmd;
use crate::model::*;
use crate::safety;

/// Field separator for our `dpkg-query` format string. Tab is safe here: none of the
/// fields we request (names, versions, sections, dependency lists, one-line summaries)
/// may contain a literal tab.
const SEP: char = '\t';

/// Requested in this exact order; [`DpkgRecord::parse`] depends on it.
const DPKG_FORMAT: &str = concat!(
    "${Package}\t",
    "${Version}\t",
    "${Priority}\t",
    "${Essential}\t",
    "${Section}\t",
    "${Installed-Size}\t",
    "${db:Status-Abbrev}\t",
    "${Depends}\t",
    "${Pre-Depends}\t",
    "${binary:Summary}\n"
);

pub struct Apt {
    available: bool,
}

impl Apt {
    pub fn new() -> Self {
        // dpkg-query alone is enough to read state; apt is only needed to act. A system
        // with dpkg but no apt still gets a useful read-only listing.
        Self {
            available: cmd::have("dpkg-query"),
        }
    }
}

/// One line of the `dpkg-query` dump, still in string form.
#[derive(Debug, Clone)]
pub struct DpkgRecord {
    pub name: String,
    pub version: String,
    pub priority: String,
    pub essential: bool,
    pub section: String,
    /// dpkg reports kibibytes; we convert on the way out.
    pub installed_size_kib: Option<u64>,
    /// Two- or three-letter code such as `ii` (installed) or `rc` (removed, config
    /// files left behind).
    pub status: String,
    pub depends: Vec<String>,
    pub summary: String,
}

impl DpkgRecord {
    /// Parse one dump line. Returns `None` for lines that don't have every field, which
    /// is how we skip the blank trailing line without special-casing it.
    pub fn parse(line: &str) -> Option<Self> {
        let f: Vec<&str> = line.splitn(10, SEP).collect();
        if f.len() < 10 {
            return None;
        }
        let name = f[0].trim();
        if name.is_empty() {
            return None;
        }
        // Depends and Pre-Depends are the same shape and are treated identically.
        let mut depends = parse_depends(f[7]);
        depends.extend(parse_depends(f[8]));
        depends.sort();
        depends.dedup();

        Some(Self {
            name: name.to_string(),
            version: f[1].trim().to_string(),
            priority: f[2].trim().to_string(),
            essential: f[3].trim() == "yes",
            section: f[4].trim().to_string(),
            installed_size_kib: f[5].trim().parse().ok(),
            status: f[6].trim().to_string(),
            depends,
            summary: f[9].trim().to_string(),
        })
    }

    /// Fully installed, as opposed to removed-but-configured or half-configured.
    pub fn is_installed(&self) -> bool {
        self.status.starts_with("ii") || self.status.starts_with("hi")
    }

    /// Removed, but its configuration files are still on disk. Always safe to purge and
    /// usually the easiest space to reclaim.
    pub fn is_residual(&self) -> bool {
        self.status.starts_with("rc")
    }
}

/// Parse a Debian dependency field into bare package names.
///
/// The field looks like `libc6 (>= 2.39), foo | bar, baz:amd64`. Version constraints are
/// dropped, alternatives are all kept (any of them satisfies the dependency, so all of
/// them are load-bearing for reverse-dependency purposes), and architecture qualifiers
/// are stripped so names match the ones dpkg reports.
fn parse_depends(field: &str) -> Vec<String> {
    let mut out = Vec::new();
    for clause in field.split(',') {
        for alt in clause.split('|') {
            let name = alt
                .trim()
                .split(['(', '[', '<'])
                .next()
                .unwrap_or("")
                .trim()
                .split(':')
                .next()
                .unwrap_or("")
                .trim();
            if !name.is_empty() {
                out.push(name.to_string());
            }
        }
    }
    out
}

/// Read the whole package database in one call.
fn read_dpkg() -> Result<Vec<DpkgRecord>> {
    let run = cmd::run("dpkg-query", &["-W", &format!("-f={DPKG_FORMAT}")])
        .context("reading the dpkg database")?;
    // dpkg-query exits non-zero when *some* named package is missing; with -W and no
    // names that shouldn't happen, but tolerate it as long as we got output.
    if !run.ok() && run.stdout.trim().is_empty() {
        run.stdout_or_err("dpkg-query")?;
    }
    Ok(run.stdout.lines().filter_map(DpkgRecord::parse).collect())
}

/// Packages apt installed automatically to satisfy something else. Anything not in this
/// set was asked for explicitly, which is the strongest available signal for telling an
/// application apart from a dependency.
fn read_auto_installed() -> HashSet<String> {
    cmd::run("apt-mark", &["showauto"])
        .map(|r| r.lines().map(|l| l.trim().to_string()).collect())
        .unwrap_or_default()
}

/// Meta-packages that stand for "a working graphical desktop". The first one that is
/// actually installed is used as the root of the protected closure. Ordered from most
/// to least specific so Pop!_OS and Kubuntu resolve to their own metapackage rather
/// than a generic one.
const DESKTOP_METAPACKAGES: &[&str] = &[
    "pop-desktop",
    "ubuntu-desktop",
    "ubuntu-desktop-minimal",
    "kubuntu-desktop",
    "xubuntu-desktop",
    "lubuntu-desktop",
    "ubuntu-mate-desktop",
    "linuxmint-meta-cinnamon",
    "gnome-core",
    "kde-plasma-desktop",
    "task-gnome-desktop",
];

/// Every installed package reachable from the desktop metapackage through hard
/// dependencies.
///
/// This is the set whose removal breaks the graphical session, and it catches what a
/// hand-written pattern list cannot: `accountsservice` is not obviously critical by name,
/// but it is in this closure, and removing it costs you the ability to log in.
///
/// Recommends and Suggests are excluded deliberately — they are genuinely optional, and
/// including them would drag in most of the archive and make everything "protected".
fn read_desktop_closure(installed: &HashSet<String>) -> HashSet<String> {
    let Some(root) = DESKTOP_METAPACKAGES
        .iter()
        .find(|m| installed.contains(**m))
    else {
        return HashSet::new();
    };
    let run = cmd::run(
        "apt-cache",
        &[
            "depends",
            "--recurse",
            "--installed",
            "--no-recommends",
            "--no-suggests",
            "--no-conflicts",
            "--no-breaks",
            "--no-replaces",
            "--no-enhances",
            root,
        ],
    );
    let Ok(run) = run else {
        return HashSet::new();
    };
    // Package names sit at column zero; dependency lines are indented. Virtual packages
    // are wrapped in angle brackets and have nothing to protect.
    run.stdout
        .lines()
        .filter(|l| !l.starts_with(char::is_whitespace))
        .map(|l| l.trim().trim_start_matches('<').trim_end_matches('>'))
        .filter(|n| !n.is_empty() && installed.contains(*n))
        .map(str::to_string)
        .collect()
}

/// Where dpkg records the file list, and the install timestamp, for each package.
const DPKG_INFO_DIR: &str = "/var/lib/dpkg/info";

/// What a package's own file list tells us: whether it ships a launcher, and when it was
/// last installed or upgraded.
#[derive(Debug, Clone, Default)]
pub struct FileListFacts {
    /// Ships a `.desktop` entry, so it appears in the user's app menu. The most reliable
    /// available definition of "this is an application, not a library".
    pub has_launcher: bool,
    /// Unix seconds, from the file list's mtime. dpkg rewrites this file on install and
    /// on upgrade, which makes it a good proxy for "when did this arrive".
    pub installed_at: Option<i64>,
    /// `.desktop` file names, for matching against the desktop's usage history.
    pub desktop_ids: Vec<String>,
    /// Executables in the user's path, for the access-time fallback.
    pub binaries: Vec<String>,
    /// Human-facing display name extracted from .desktop file (e.g. "Google Chrome").
    pub display_name: Option<String>,
    pub desktop_summary: Option<String>,
    pub desktop_icon: Option<String>,
    pub desktop_categories: Option<String>,
}

/// Parse basic properties from a .desktop file.
pub(super) fn parse_desktop_entry(
    path: &str,
) -> Option<(String, Option<String>, Option<String>, Option<String>)> {
    let content = std::fs::read_to_string(path).ok()?;
    let mut in_main = false;
    let mut name = None;
    let mut comment = None;
    let mut icon = None;
    let mut categories = None;

    for line in content.lines() {
        let line = line.trim();
        if line == "[Desktop Entry]" {
            in_main = true;
            continue;
        } else if line.starts_with('[') && line.ends_with(']') {
            in_main = false;
        }

        if in_main && line.contains('=') {
            if let Some((k, v)) = line.split_once('=') {
                match k.trim() {
                    "Name" if name.is_none() => name = Some(v.trim().to_string()),
                    "Comment" if comment.is_none() => comment = Some(v.trim().to_string()),
                    "Icon" if icon.is_none() => icon = Some(v.trim().to_string()),
                    "Categories" if categories.is_none() => categories = Some(v.trim().to_string()),
                    _ => {}
                }
            }
        }
    }

    let main = content
        .split("[Desktop Entry]")
        .nth(1)?
        .lines()
        .map(str::trim)
        .take_while(|l| !l.starts_with('['))
        .collect::<Vec<_>>();
    if !main.contains(&"Type=Application")
        || main
            .iter()
            .any(|l| matches!(*l, "Hidden=true" | "NoDisplay=true"))
        || !main
            .iter()
            .any(|l| l.starts_with("Exec=") || *l == "DBusActivatable=true")
    {
        return None;
    }
    name.filter(|n| !n.is_empty())
        .map(|n| (n, comment, icon, categories))
}

/// Scan every package's file list once, in parallel.
///
/// Reading ~2,000 small files sounds expensive but they are all in page cache after the
/// dpkg dump and this completes in tens of milliseconds. The alternative — `dpkg -S` per
/// candidate — is thousands of process spawns.
fn read_file_list_facts() -> HashMap<String, FileListFacts> {
    use rayon::prelude::*;
    use std::time::UNIX_EPOCH;

    let Ok(dir) = std::fs::read_dir(DPKG_INFO_DIR) else {
        return HashMap::new();
    };
    let lists: Vec<_> = dir
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "list"))
        .collect();

    lists
        .par_iter()
        .filter_map(|entry| {
            let path = entry.path();
            // `foo.list` and `foo:amd64.list` both describe package `foo`.
            let stem = path.file_stem()?.to_str()?;
            let name = stem.split(':').next()?.to_string();

            let installed_at = entry
                .metadata()
                .ok()
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_secs() as i64);

            let contents = std::fs::read_to_string(&path).unwrap_or_default();
            let mut facts = FileListFacts {
                installed_at,
                ..Default::default()
            };

            for line in contents.lines() {
                if line.ends_with(".desktop") && line.contains("/share/applications/") {
                    if let Some(id) = line.rsplit('/').next() {
                        facts.desktop_ids.push(id.to_string());
                    }
                    if facts.display_name.is_none() {
                        if let Some((n, c, ico, cat)) = parse_desktop_entry(line) {
                            facts.has_launcher = true;
                            facts.display_name = Some(n);
                            facts.desktop_summary = c;
                            facts.desktop_icon =
                                ico.and_then(|i| crate::model::resolve_icon_data_uri(&i));
                            facts.desktop_categories = cat;
                        }
                    }
                } else if is_user_executable_path(line) {
                    facts.binaries.push(line.to_string());
                }
            }

            Some((name, facts))
        })
        .collect()
}

/// Whether a path is a command a person would run.
///
/// `sbin` is included — an administrator running `fdisk` is still using the package — but
/// `libexec` and the various helper directories are not, because a helper being read tells
/// us the *parent* was used and attributing it here would double-count.
fn is_user_executable_path(path: &str) -> bool {
    matches!(
        path.rsplit_once('/').map(|(dir, _)| dir),
        Some("/usr/bin" | "/usr/sbin" | "/bin" | "/sbin" | "/usr/local/bin")
    )
}

/// Invert the dependency graph: for each package, who needs it.
///
/// Built from the dump we already have rather than by calling `apt-cache rdepends` per
/// package. The length of each entry is the single most useful safety signal we have.
fn build_reverse_deps(records: &[DpkgRecord]) -> HashMap<String, Vec<String>> {
    let installed: HashSet<&str> = records
        .iter()
        .filter(|r| r.is_installed())
        .map(|r| r.name.as_str())
        .collect();

    let mut rev: HashMap<String, Vec<String>> = HashMap::new();
    for r in records.iter().filter(|r| r.is_installed()) {
        for dep in &r.depends {
            // Only record edges between things actually installed; unmet and virtual
            // dependency names would otherwise inflate the counts.
            if installed.contains(dep.as_str()) && dep != &r.name {
                rev.entry(dep.clone()).or_default().push(r.name.clone());
            }
        }
    }
    for v in rev.values_mut() {
        v.sort();
        v.dedup();
    }
    rev
}

/// What `apt-get -s` says it would do.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Simulation {
    pub remove: Vec<String>,
    pub install: Vec<String>,
    pub upgrade: Vec<String>,
}

/// Parse the action lines out of an `apt-get -s` transcript.
///
/// apt prints a human-readable summary *and* one machine-readable line per package, and
/// we read the latter. The prose block wraps at the terminal width and would need
/// reflowing; the action lines are one package each and unambiguous:
///
/// ```text
/// Remv 3cpio [0.14.0-1ubuntu1] [linux-image-generic:amd64 ]
/// Purg docker-desktop [4.28.0]
/// Inst libfoo1 (1.2-1 Ubuntu:26.04/resolute [amd64])
/// Inst libbar1 [1.1-1] (1.2-1 Ubuntu:26.04/resolute [amd64])
/// Conf libfoo1 (1.2-1 ...)
/// ```
///
/// The trailing bracket on a `Remv` line names what caused the removal, which is why the
/// package name has to be taken as the second whitespace-separated token rather than by
/// stripping brackets from the end.
///
/// New installs and upgrades share the `Inst` verb and are told apart by the bracketed
/// current version: `Inst libbar1 [1.1-1] (...)` is replacing 1.1-1, while
/// `Inst libfoo1 (...)` has nothing to replace.
pub fn parse_simulation(output: &str) -> Simulation {
    let mut sim = Simulation::default();
    for line in output.lines() {
        let line = line.trim();
        let mut parts = line.split_whitespace();
        let (Some(verb), Some(name)) = (parts.next(), parts.next()) else {
            continue;
        };
        match verb {
            "Remv" | "Purg" => sim.remove.push(name.to_string()),
            "Inst" => {
                let replaces_existing = parts.next().is_some_and(|t| t.starts_with('['));
                if replaces_existing {
                    sim.upgrade.push(name.to_string());
                } else {
                    sim.install.push(name.to_string());
                }
            }
            // `Conf` is the configure step for something already counted by `Inst`.
            _ => {}
        }
    }
    for v in [&mut sim.remove, &mut sim.install, &mut sim.upgrade] {
        v.sort();
        v.dedup();
    }
    sim
}

impl super::PackageBackend for Apt {
    fn id(&self) -> BackendId {
        BackendId::Apt
    }

    fn is_available(&self) -> bool {
        self.available
    }

    fn health(&self) -> BackendHealth {
        if !self.available {
            return BackendHealth::Absent;
        }
        // Reading is possible with dpkg alone, but without apt we cannot simulate an
        // action, and without simulation the gate cannot run — so we would have to refuse
        // every removal. Say so up front rather than at the point of failure.
        if !cmd::have("apt-get") {
            return BackendHealth::Error {
                detail: "dpkg is present but apt-get is not, so packages can be listed \
                         but not changed."
                    .into(),
            };
        }
        BackendHealth::Ready
    }

    fn list(&self) -> Result<Vec<Item>> {
        let records = read_dpkg()?;

        let installed_names: HashSet<String> = records
            .iter()
            .filter(|r| r.is_installed())
            .map(|r| r.name.clone())
            .collect();

        // These three are independent and each spawns a process or walks the filesystem,
        // so run them concurrently.
        let ((auto, orphans), (closure, file_facts)) = rayon::join(
            || {
                rayon::join(read_auto_installed, || {
                    cmd::run("apt-get", &["-s", "autoremove"])
                        .ok()
                        .filter(|r| r.ok())
                        .map(|r| {
                            parse_simulation(&r.stdout)
                                .remove
                                .into_iter()
                                .collect::<HashSet<_>>()
                        })
                        .unwrap_or_default()
                })
            },
            || {
                rayon::join(
                    || read_desktop_closure(&installed_names),
                    read_file_list_facts,
                )
            },
        );
        let reverse = build_reverse_deps(&records);
        let usage_index = crate::usage::UsageIndex::load();

        Ok(records
            .iter()
            .filter(|r| r.is_installed() || r.is_residual())
            .map(|r| {
                let facts = file_facts.get(&r.name).cloned().unwrap_or_default();
                let required_by = reverse.get(&r.name).cloned().unwrap_or_default();

                let install_reason = if r.is_residual() {
                    InstallReason::Residual
                } else if auto.contains(&r.name) {
                    InstallReason::Auto
                } else {
                    InstallReason::Manual
                };

                let mut safety = safety::classify_apt(&safety::AptFacts {
                    name: &r.name,
                    priority: &r.priority,
                    essential: r.essential,
                    section: &r.section,
                    install_reason,
                    reverse_dep_count: required_by.len(),
                    in_desktop_closure: closure.contains(&r.name),
                    is_residual: r.is_residual(),
                });

                if safety.tier==SafetyTier::Safe && !r.is_residual() && !orphans.contains(&r.name) {
                    safety=Safety::new(SafetyTier::Risky,"Review first","Ubuntu has not confirmed this is an unused dependency. Check whether you still need it.");
                }
                if matches!(r.name.as_str(),"python3"|"python3-minimal"|"apt"|"dpkg"|"sudo"|"network-manager"|"ubuntu-minimal"|"ubuntu-standard"|"gnome-shell"|"gdm3"|"ubuntu-session"|"polkitd") {
                    safety=Safety::new(SafetyTier::Protected,"Ubuntu component","This supports Ubuntu or the desktop session. Removing it can disrupt your system.");
                }
                Item {
                    id: format!("apt:{}", r.name),
                    backend: BackendId::Apt,
                    name: r.name.clone(),
                    display_name: facts.display_name.clone(),
                    version: (!r.version.is_empty()).then(|| r.version.clone()),
                    summary: facts
                        .desktop_summary
                        .clone()
                        .or_else(|| (!r.summary.is_empty()).then(|| r.summary.clone())),
                    size_bytes: r.installed_size_kib.map(|k| k * 1024),
                    install_reason,
                    safety,
                    // A .deb is either installed or not; there is nothing to switch off.
                    toggle: ToggleKind::None,
                    is_running: None,
                    is_enabled: None,
                    usage: usage_index.for_item(
                        &facts.desktop_ids,
                        &facts.binaries,
                        facts.installed_at,
                    ),
                    depends_on: r.depends.clone(),
                    required_by,
                    is_application: facts.has_launcher && r.is_installed(),
                    icon: facts.desktop_icon.clone(),
                    category: facts.desktop_categories.clone(),
                }
            })
            .collect())
    }

    fn updates(&self) -> Result<Vec<Update>> {
        // `dist-upgrade` rather than `upgrade`, because plain `upgrade` silently holds
        // back anything that would need to install or remove a package — which is most
        // kernel updates. Simulated, so it touches nothing.
        let run = cmd::run("apt-get", &["-s", "dist-upgrade"])
            .context("simulating a distribution upgrade")?;
        run.stdout_or_err("Checking available updates")?;
        let sim = parse_simulation(&run.stdout);
        if sim.upgrade.is_empty() {
            return Ok(Vec::new());
        }

        let versions = read_upgradable_versions();
        let sizes = read_download_sizes();

        Ok(sim
            .upgrade
            .iter()
            .map(|name| {
                let (current, new) = versions.get(name).cloned().unwrap_or_default();
                Update {
                    item_id: format!("apt:{name}"),
                    backend: BackendId::Apt,
                    name: name.clone(),
                    current_version: current,
                    new_version: new,
                    download_bytes: sizes.get(name).copied(),
                    // Filled in by the caller, which holds the tier map from the scan.
                    tier: SafetyTier::Risky,
                    // Boot-critical updates are wanted, but they need a reboot and can
                    // affect whether the machine comes back, so they are never bundled
                    // into a one-click "update everything safe".
                    needs_attention: safety::is_boot_critical(name, ""),
                    is_security: false,
                }
            })
            .collect())
    }

    /// apt draws a real distinction: `remove` deletes the package's files but leaves its
    /// configuration in `/etc`, while `purge` deletes both. Neither touches anything in the home
    /// directory, which is the part users most often assume is included.
    fn removal_options(&self, _item: &Item) -> RemovalOptions {
        RemovalOptions {
            keep: RemovalOption {
                action: Action::Remove,
                label: "Remove, keep settings".into(),
                detail: "Deletes the program but leaves its configuration in /etc, so \
                         reinstalling it later restores your settings."
                    .into(),
            },
            purge: Some(RemovalOption {
                action: Action::Purge,
                label: "Remove everything".into(),
                detail: "Deletes the program and its system-wide configuration. A later \
                         reinstall starts from defaults."
                    .into(),
            }),
            untouched: Some(
                "Neither option touches your personal files. Anything the program saved in \
                 your home folder stays where it is."
                    .into(),
            ),
        }
    }

    fn plan(&self, action: Action, item: &Item) -> Result<ActionPlan> {
        let verb = match action {
            Action::Remove => "remove",
            Action::Purge => "purge",
            Action::Update => "install",
            // apt packages have no runtime state; the trait allows these actions in
            // general, so refuse them here rather than silently doing nothing.
            other => anyhow::bail!(
                "{other:?} is not something an apt package supports — \
                 it has no on/off state."
            ),
        };

        let mut args = vec!["-s"];
        if action == Action::Update {
            args.extend(["--no-remove", "--only-upgrade"]);
        }
        args.extend([verb, &item.name]);
        let run = cmd::run("/usr/bin/apt-get", &args)
            .with_context(|| format!("simulating `apt-get {verb} {}`", item.name))?;

        // A failed simulation means the real command would fail too. Surface it as a
        // blocked plan rather than an error, so the UI can show apt's own explanation.
        let sim = parse_simulation(&run.stdout);
        let failed = !run.ok()
            || (action.is_destructive()
                && (!sim.remove.contains(&item.name)
                    || !sim.upgrade.is_empty()
                    || !sim.install.is_empty()))
            || (action == Action::Update
                && (!sim.remove.is_empty()
                    || !sim.upgrade.contains(&item.name)
                    || sim.upgrade.iter().any(|n| safety::is_boot_critical(n, ""))));

        Ok(ActionPlan {
            action,
            backend: BackendId::Apt,
            target: item.name.clone(),
            will_remove: sim.remove,
            will_install: sim.install,
            will_upgrade: sim.upgrade,
            disk_delta_bytes: None,
            download_bytes: None,
            protected_casualties: Vec::new(),
            blocked_reason: failed.then(|| {
                if action==Action::Update{
                    "Ubuntu couldn't verify a safe upgrade. Refresh the package list or use Software Updater.".into()
                }else{
                    "Ubuntu couldn't confirm that this package can be removed on its own.".into()
                }
            }),
            command: if action == Action::Update {
                vec![
                    "apt-get".into(),
                    "-y".into(),
                    "--no-remove".into(),
                    "--only-upgrade".into(),
                    verb.into(),
                    item.name.clone(),
                ]
            } else {
                vec![
                    "apt-get".into(),
                    "-y".into(),
                    verb.into(),
                    item.name.clone(),
                ]
            },
            requires_root: true,
            raw_output: if run.stdout.trim().is_empty() {
                run.stderr
            } else {
                run.stdout
            },
        })
    }
}

/// Current and new version per upgradable package, from `apt list --upgradable`.
///
/// Lines look like:
/// ```text
/// acl/resolute 2.3.2-2 amd64 [upgradable from: 2.3.2-1]
/// ```
fn read_upgradable_versions() -> HashMap<String, (String, String)> {
    let Ok(run) = cmd::run("apt", &["list", "--upgradable"]) else {
        return HashMap::new();
    };
    run.lines()
        .filter_map(|line| {
            let (name_suite, rest) = line.split_once(' ')?;
            let name = name_suite.split('/').next()?.trim();
            let new_version = rest.split_whitespace().next()?.to_string();
            let current = rest
                .split_once("upgradable from:")
                .map(|(_, v)| v.trim().trim_end_matches(']').trim().to_string())
                .unwrap_or_default();
            Some((name.to_string(), (current, new_version)))
        })
        .collect()
}

/// Download size per package for the pending upgrade.
///
/// `--print-uris` lists exactly what would be fetched, one line per file, with the size
/// as the third field:
/// ```text
/// 'http://archive/pool/main/a/acl/acl_2.3.2-2_amd64.deb' acl_2.3.2-2_amd64.deb 38104 SHA256:...
/// ```
/// The filename's leading component is the package name. Better than `apt-cache show`,
/// which would be one process per package.
fn read_download_sizes() -> HashMap<String, u64> {
    let Ok(run) = cmd::run("apt-get", &["-y", "--print-uris", "dist-upgrade"]) else {
        return HashMap::new();
    };
    let mut out = HashMap::new();
    for line in run.lines() {
        let mut fields = line.split_whitespace();
        // Skip the quoted URI, which never contains a space in practice.
        let Some(_uri) = fields.next() else { continue };
        let Some(filename) = fields.next() else {
            continue;
        };
        let Some(size) = fields.next().and_then(|s| s.parse::<u64>().ok()) else {
            continue;
        };
        if let Some(name) = filename.split('_').next() {
            if !name.is_empty() {
                *out.entry(name.to_string()).or_insert(0) += size;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verbatim `apt-get -s remove 3cpio` from Ubuntu 26.04.
    ///
    /// This is the case that justifies the whole dry-run gate. `3cpio` looks utterly
    /// harmless — priority optional, section utils, a 713 KB archive utility — and the
    /// previous engine classified it as safe to delete. Removing it takes the running
    /// kernel, the initramfs tooling and every kernel metapackage with it.
    const REMOVE_3CPIO: &str = "\
The following packages will be REMOVED:
  3cpio amd64-microcode initramfs-tools initramfs-tools-core linux-generic
  linux-generic-hwe-24.04 linux-generic-hwe-26.04 linux-image-generic
  linux-image-generic-hwe-26.04
0 upgraded, 0 newly installed, 9 to remove and 0 not upgraded.
Remv initramfs-tools [0.151ubuntu1]
Remv initramfs-tools-core [0.151ubuntu1]
Remv linux-generic-hwe-24.04 [7.0.0-30.30]
Remv linux-generic-hwe-26.04 [7.0.0-30.30]
Remv linux-image-generic-hwe-26.04 [7.0.0-30.30]
Remv amd64-microcode [3.20251202.1ubuntu2] [linux-image-generic:amd64 ]
Remv 3cpio [0.14.0-1ubuntu1] [linux-image-generic:amd64 ]
Remv linux-generic [7.0.0-30.30] [linux-image-generic:amd64 ]
Remv linux-image-generic [7.0.0-30.30]
";

    #[test]
    fn parses_a_removal_that_takes_the_kernel_with_it() {
        let sim = parse_simulation(REMOVE_3CPIO);

        assert_eq!(sim.remove.len(), 9, "{:?}", sim.remove);
        assert!(sim.remove.contains(&"linux-image-generic".to_string()));
        assert!(sim.remove.contains(&"initramfs-tools".to_string()));
        assert!(sim.remove.contains(&"3cpio".to_string()));
        assert!(sim.install.is_empty());
        assert!(sim.upgrade.is_empty());
    }

    #[test]
    fn the_gate_blocks_the_3cpio_removal() {
        // End to end: parse apt's real output, tier the packages the way the classifier
        // would, and confirm the gate refuses.
        use crate::safety::gate;

        let sim = parse_simulation(REMOVE_3CPIO);
        let mut plan = ActionPlan {
            action: Action::Remove,
            backend: BackendId::Apt,
            target: "3cpio".into(),
            will_remove: sim.remove,
            will_install: sim.install,
            will_upgrade: sim.upgrade,
            disk_delta_bytes: None,
            download_bytes: None,
            protected_casualties: Vec::new(),
            blocked_reason: None,
            command: vec![],
            requires_root: true,
            raw_output: REMOVE_3CPIO.into(),
        };

        let tiers: gate::TierMap = plan
            .will_remove
            .iter()
            .map(|n| {
                let section = if n.starts_with("linux-") {
                    "kernel"
                } else {
                    "utils"
                };
                let facts = crate::safety::AptFacts {
                    name: n,
                    priority: "optional",
                    essential: false,
                    section,
                    install_reason: InstallReason::Auto,
                    reverse_dep_count: 0,
                    in_desktop_closure: false,
                    is_residual: false,
                };
                (n.clone(), crate::safety::classify_apt(&facts).tier)
            })
            .collect();

        gate::apply(&mut plan, &tiers);

        assert!(plan.is_blocked(), "removing 3cpio must be blocked");
        assert!(!gate::is_executable(&plan));
        assert!(plan
            .protected_casualties
            .contains(&"linux-image-generic".to_string()));
        // The target itself is excluded from the casualty list by design.
        assert!(!plan.protected_casualties.contains(&"3cpio".to_string()));
    }

    #[test]
    fn parses_purge_of_a_residual_package() {
        let out = "\
The following packages will be REMOVED:
  docker-desktop*
0 upgraded, 0 newly installed, 1 to remove and 0 not upgraded.
Purg docker-desktop
";
        let sim = parse_simulation(out);
        assert_eq!(sim.remove, vec!["docker-desktop"]);
    }

    #[test]
    fn distinguishes_a_new_install_from_an_upgrade() {
        // Verified new-install line from this machine, plus an upgrade line, which apt
        // marks by naming the version being replaced before the parenthesis.
        let out = "\
Inst cowsay (3.03+dfsg2-8build1 Ubuntu:26.04/resolute [all])
Inst libbar1 [1.1-1] (1.2-1 Ubuntu:26.04/resolute [amd64])
Conf cowsay (3.03+dfsg2-8build1 Ubuntu:26.04/resolute [all])
";
        let sim = parse_simulation(out);
        assert_eq!(sim.install, vec!["cowsay"]);
        assert_eq!(sim.upgrade, vec!["libbar1"]);
        assert!(sim.remove.is_empty());
    }

    #[test]
    fn ignores_prose_and_blank_lines() {
        let sim = parse_simulation(
            "Reading package lists...\nBuilding dependency tree...\n\nNOTE: something\n",
        );
        assert_eq!(sim, Simulation::default());
    }
}

#[test]
fn only_visible_application_launchers_count_as_apps() {
    let path = std::env::temp_dir().join(format!("appsmanager-{}.desktop", std::process::id()));
    let file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .unwrap();
    drop(file);
    let path = path.to_str().unwrap();
    for (entry, visible) in [
        ("Exec=demo", true),
        ("DBusActivatable=true", true),
        ("Exec=demo\nHidden=true", false),
        ("Exec=demo\nNoDisplay=true", false),
        ("[Desktop Action New]\nExec=demo", false),
    ] {
        std::fs::write(
            path,
            format!("[Desktop Entry]\nType=Application\nName=Demo\n{entry}\n"),
        )
        .unwrap();
        assert_eq!(parse_desktop_entry(path).is_some(), visible);
    }
    std::fs::remove_file(path).unwrap();
}
