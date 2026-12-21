//! systemd backend: services and daemons, in both the system and per-user scopes.
//!
//! This is where the enable/disable requirement earns its design. A systemd unit has two
//! independent pieces of state — whether it is running right now, and whether it comes back
//! at boot — and they genuinely disagree in practice: a service can be running but disabled
//! (started by hand this session) or stopped but enabled (crashed, or waiting on a socket).
//! Collapsing them into one switch would misreport the system, so [`ToggleKind::Both`]
//! carries them separately all the way to the interface.
//!
//! A third case matters too. A `static` unit has no `[Install]` section, so it cannot be
//! enabled or disabled at all — only started and stopped. Reporting that per unit rather than
//! per backend is what lets the interface show the right controls without special-casing.

use anyhow::{Context, Result};

use crate::cmd;
use crate::model::*;

/// Which systemd instance a unit belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    /// The machine's own systemd. Changing these needs root.
    System,
    /// The logged-in user's systemd. No privilege escalation required, which is worth
    /// distinguishing — most of a desktop session's units live here.
    User,
}

impl Scope {
    fn flag(self) -> &'static str {
        match self {
            Self::System => "--system",
            Self::User => "--user",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::User => "user",
        }
    }
}

pub struct Systemd {
    available: bool,
}

impl Systemd {
    pub fn new() -> Self {
        Self {
            available: cmd::have("systemctl"),
        }
    }
}

/// One unit, as reported by `systemctl show`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Unit {
    pub id: String,
    pub description: String,
    pub service_type: String,
    pub load_state: String,
    /// `active`, `inactive`, `failed`, `activating`, …
    pub active_state: String,
    /// `running`, `exited`, `dead`, `failed`, …
    pub sub_state: String,
    /// `enabled`, `disabled`, `static`, `masked`, `indirect`, or empty when unknown.
    pub unit_file_state: String,
    /// Microseconds since boot at which the unit last became active. Zero when never.
    pub active_enter_monotonic: u64,
    pub restarts: u32,
}

impl Unit {
    pub fn is_running(&self) -> bool {
        // `activating` counts as running: the unit is up and doing something, and reporting
        // "stopped" while it starts would flicker on every refresh.
        //
        // `active` with a sub-state of `exited` does not. That is a oneshot unit which ran to
        // completion — `alsa-restore.service` finishes in milliseconds at boot and then sits
        // there marked active forever. systemd is right to call it active, but a person asking
        // "what is running on this machine" does not mean that, and listing 60 completed
        // oneshots as running buries the services that really are.
        match self.active_state.as_str() {
            "activating" | "reloading" => true,
            "active" => self.sub_state != "exited",
            _ => false,
        }
    }

    pub fn has_failed(&self) -> bool {
        self.active_state == "failed" || self.sub_state == "failed"
    }

    /// Whether the unit starts automatically at boot.
    ///
    /// `static` and `indirect` units have no `[Install]` section, so the question does not
    /// apply and the answer is `None` rather than `false` — they are pulled in by other units
    /// and cannot be enabled or disabled directly.
    pub fn is_enabled(&self) -> Option<bool> {
        match self.unit_file_state.as_str() {
            "enabled" | "enabled-runtime" | "alias" => Some(true),
            "disabled" | "masked" | "masked-runtime" => Some(false),
            _ => None,
        }
    }

    /// A unit an administrator can turn on and off, as opposed to one systemd manages itself.
    pub fn toggle_kind(&self) -> ToggleKind {
        match self.unit_file_state.as_str() {
            "enabled" | "enabled-runtime" | "disabled" | "masked" | "masked-runtime" => {
                ToggleKind::Both
            }
            // Static and indirect units can be started and stopped but not enabled.
            _ => ToggleKind::StartStop,
        }
    }

    /// Deliberately blocked from ever starting. Worth surfacing, because a masked unit looks
    /// simply "disabled" in most tools and the distinction confuses people debugging why a
    /// service will not start.
    pub fn is_masked(&self) -> bool {
        self.unit_file_state.starts_with("masked")
    }
}

/// The properties we ask `systemctl show` for, in one request.
const SHOW_PROPERTIES: &str = "Id,Description,Type,LoadState,ActiveState,SubState,UnitFileState,\
                              ActiveEnterTimestampMonotonic,NRestarts";

/// Parse `systemctl show`'s output: `Key=Value` lines, one blank-line-separated block per unit.
///
/// Values may be empty and may contain `=`, so each line is split only on the first one. A
/// block without an `Id` is discarded rather than guessed at.
///
/// Blocks are de-duplicated by the `Id` systemd reports, which is not the same as the name we
/// asked about. Several units carry D-Bus aliases — `dbus-org.bluez.service` resolves to
/// `bluetooth.service`, `dbus-org.freedesktop.Avahi.service` to `avahi-daemon.service` — and
/// asking about both names returns the same unit twice. De-duplicating by the requested name
/// does not catch it, which showed up as 23 duplicate rows in the services list.
pub fn parse_show(output: &str) -> Vec<Unit> {
    let mut units = Vec::new();
    let mut seen = std::collections::HashSet::new();

    for block in output.split("\n\n") {
        let mut unit = Unit::default();
        for line in block.lines() {
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            match key {
                "Id" => unit.id = value.to_string(),
                "Description" => unit.description = value.to_string(),
                "Type" => unit.service_type = value.to_string(),
                "LoadState" => unit.load_state = value.to_string(),
                "ActiveState" => unit.active_state = value.to_string(),
                "SubState" => unit.sub_state = value.to_string(),
                "UnitFileState" => unit.unit_file_state = value.to_string(),
                "ActiveEnterTimestampMonotonic" => {
                    unit.active_enter_monotonic = value.parse().unwrap_or(0);
                }
                "NRestarts" => unit.restarts = value.parse().unwrap_or(0),
                _ => {}
            }
        }
        if !unit.id.is_empty() && unit.load_state != "not-found" && seen.insert(unit.id.clone()) {
            units.push(unit);
        }
    }
    units
}

/// Every unit name systemd knows about in this scope, whether loaded or merely installed.
///
/// Two listings are needed and neither is a superset of the other: `list-units` reports what is
/// currently loaded, including transient units with no file on disk, while `list-unit-files`
/// reports what is installed, including units that have never been loaded. A service the user
/// has disabled and never started appears only in the second.
fn unit_names(scope: Scope) -> Vec<String> {
    let mut names = Vec::new();

    for subcommand in ["list-units", "list-unit-files"] {
        let Ok(run) = cmd::run(
            "systemctl",
            &[
                scope.flag(),
                subcommand,
                "--type=service",
                "--all",
                "--no-legend",
                "--no-pager",
                "--plain",
            ],
        ) else {
            continue;
        };
        names.extend(
            run.lines()
                .filter_map(|l| l.split_whitespace().next())
                // Template units such as `getty@.service` are patterns, not runnable units.
                .filter(|n| {
                    n.ends_with(".service") && !n.ends_with("@.service") && !n.starts_with('-')
                })
                .map(str::to_string),
        );
    }

    names.sort();
    names.dedup();
    names
}

/// Seconds since the epoch at which this machine booted, from `/proc/stat`.
///
/// systemd reports activation times as microseconds on the monotonic clock, so this is what
/// turns them into an uptime the interface can show.
fn boot_time() -> Option<u64> {
    let stat = std::fs::read_to_string("/proc/stat").ok()?;
    stat.lines()
        .find_map(|l| l.strip_prefix("btime "))
        .and_then(|v| v.trim().parse().ok())
}

/// Units whose loss breaks logging in, networking, or the graphical session.
///
/// Names rather than metadata, because systemd exposes nothing equivalent to dpkg's `Priority`
/// — a unit file carries no statement of how important it is. As with the boot-critical package
/// rule, this list only ever escalates to `Protected`, so a unit missing from it is treated
/// cautiously rather than waved through.
const CRITICAL_SYSTEM_UNITS: &[&str] = &[
    "debug-shell.service",
    "rescue.service",
    "emergency.service",
    "friendly-recovery.service",
    "console-getty.service",
    "thermald.service",
    "secureboot-db.service",
    "rsyslog.service",
    "packagekit.service",
    "dbus.service",
    "apparmor.service",
    "ufw.service",
    "snapd.service",
    "unattended-upgrades.service",
    "ssh.service",
    "sshd.service",
    "networking.service",
    "nftables.service",
    "firewalld.service",
    "cron.service",
    "udisks2.service",
    "upower.service",
    "user@.service",
    "dbus-broker.service",
    "polkit.service",
    "accounts-daemon.service",
    "display-manager.service",
    "gdm.service",
    "gdm3.service",
    "lightdm.service",
    "sddm.service",
    "NetworkManager.service",
    "systemd-logind.service",
    "systemd-journald.service",
    "systemd-udevd.service",
    "systemd-resolved.service",
    "systemd-user-sessions.service",
    "systemd-oomd.service",
    "wpa_supplicant.service",
];

/// Session units whose loss leaves the desktop without sound, portals, or a session at all.
const CRITICAL_USER_UNITS: &[&str] = &[
    "at-spi-dbus-bus.service",
    "gnome-keyring-daemon.service",
    "dconf.service",
    "xdg-document-portal.service",
    "xdg-permission-store.service",
    "pulseaudio.service",
    "dbus.service",
    "gnome-session-manager.service",
    "pipewire.service",
    "pipewire-pulse.service",
    "wireplumber.service",
    "xdg-desktop-portal.service",
    "xdg-desktop-portal-gnome.service",
    "gvfs-daemon.service",
];

fn is_critical(unit: &str, scope: Scope) -> bool {
    let list = match scope {
        Scope::System => CRITICAL_SYSTEM_UNITS,
        Scope::User => CRITICAL_USER_UNITS,
    };
    if list.contains(&unit)
        || unit.starts_with("user@")
        || unit.starts_with("user-runtime-dir@")
        || unit.starts_with("getty@")
        || unit.starts_with("session-")
        || unit.starts_with("dbus-")
        || unit.starts_with("org.gnome.")
        || unit.starts_with("gnome-session-")
        || unit.starts_with("xdg-desktop-portal")
        || unit.starts_with("systemd-")
        || unit.starts_with("snapd.")
    {
        return true;
    }
    scope == Scope::System
        && [
            "initrd-",
            "plymouth-",
            "grub-",
            "sssd",
            "clamav-",
            "serial-getty@",
            "modprobe@",
            "apt-",
            "netplan-",
        ]
        .iter()
        .any(|prefix| unit.starts_with(prefix))
}

/// Classify a unit by what turning it off would cost.
fn classify(unit: &Unit, scope: Scope) -> Safety {
    if unit.is_masked() || unit.load_state == "masked" {
        return Safety::new(
            SafetyTier::Protected,
            "Masked",
            "This service has been blocked from starting.",
        );
    }
    if !unit.load_state.is_empty() && unit.load_state != "loaded" {
        return Safety::new(
            SafetyTier::Protected,
            "Unavailable",
            "The service configuration could not be loaded.",
        );
    }
    if unit.service_type == "oneshot" {
        return Safety::new(
            SafetyTier::Protected,
            if unit.has_failed() {
                "Task failed"
            } else if unit.sub_state == "exited" {
                "Completed"
            } else {
                "One-time task"
            },
            "This task runs when needed and then exits. Its normal idle state requires no action.",
        );
    }
    if is_critical(&unit.id, scope) {
        return Safety::new(
            SafetyTier::Protected,
            "Core system service",
            match scope {
                Scope::System => {
                    "A service the operating system depends on. Stopping or disabling it can \
                     cost you networking, logging, or the ability to log in."
                }
                Scope::User => {
                    "A service your desktop session depends on. Stopping it breaks sound, \
                     file dialogs, or the session itself."
                }
            },
        );
    }

    if unit.has_failed() {
        return Safety::new(
            SafetyTier::Risky,
            "Failed",
            "This service has failed. Disabling it stops the repeated attempts, but \
             whatever it provides will stay unavailable.",
        );
    }

    Safety::new(
        SafetyTier::Risky,
        "Background service",
        "Stopping this service may interrupt apps that rely on it.",
    )
}

/// Read every unit in one scope.
fn list_scope(scope: Scope, now: u64, boot: Option<u64>) -> Result<Vec<Item>> {
    let names = unit_names(scope);
    if names.is_empty() {
        return Ok(Vec::new());
    }

    // One `systemctl show` for every unit rather than one per unit: 300 process spawns would
    // dominate the whole scan, and systemd accepts them all in a single call.
    let mut args = vec![
        scope.flag().to_string(),
        "show".to_string(),
        format!("--property={SHOW_PROPERTIES}"),
        "--no-pager".to_string(),
    ];
    args.extend(names);

    let run = cmd::run("systemctl", &args).context("reading systemd unit state")?;

    Ok(parse_show(&run.stdout)
        .into_iter()
        .map(|unit| {
            let uptime_secs = match (boot, unit.active_enter_monotonic) {
                (Some(boot), monotonic) if monotonic > 0 && unit.is_running() => {
                    let started = boot + monotonic / 1_000_000;
                    now.checked_sub(started)
                }
                _ => None,
            };

            Item {
                id: format!("systemd:{}:{}", scope.label(), unit.id),
                backend: BackendId::Systemd,
                name: unit.id.clone(),
                display_name: (scope == Scope::User).then(|| format!("{} (your session)", unit.id)),
                version: None,
                summary: (!unit.description.is_empty()).then(|| unit.description.clone()),
                // A unit is a configuration file; its disk footprint is not a useful figure
                // and reporting a few kilobytes would invite pointless sorting.
                size_bytes: None,
                install_reason: InstallReason::Unknown,
                safety: classify(&unit, scope),
                toggle: if unit.is_masked() {
                    ToggleKind::None
                } else {
                    unit.toggle_kind()
                },
                is_running: Some(unit.is_running()),
                is_enabled: unit.is_enabled(),
                usage: Usage {
                    uptime_secs,
                    restarts: Some(unit.restarts),
                    // A service is not something a person launches, so the desktop's
                    // application history has nothing to say about it. Leaving the source
                    // unset keeps it out of the "never opened" panel.
                    ..Default::default()
                },
                depends_on: Vec::new(),
                required_by: Vec::new(),
                is_application: false,
                icon: None,
                category: None,
            }
        })
        .collect())
}

impl crate::backend::PackageBackend for Systemd {
    fn id(&self) -> BackendId {
        BackendId::Systemd
    }

    fn is_available(&self) -> bool {
        self.available
    }

    fn health(&self) -> BackendHealth {
        if !self.available {
            return BackendHealth::Absent;
        }
        // `systemctl` exists in containers and chroots where there is no running systemd, and
        // `is-system-running` is the cheapest way to tell. Any answer other than a failure to
        // talk to it counts as usable — "degraded" means some unit failed, which is exactly
        // the sort of thing the user opened this app to find.
        match cmd::run("systemctl", &["is-system-running"]) {
            Ok(r) if r.stdout.contains("offline") || r.stderr.contains("Failed to connect") => {
                BackendHealth::DaemonStopped {
                    detail: "systemd is not running in this environment, so services cannot \
                             be listed or changed."
                        .into(),
                    fix_unit: None,
                }
            }
            Ok(_) => BackendHealth::Ready,
            Err(e) => BackendHealth::Error {
                detail: e.to_string(),
            },
        }
    }

    fn list(&self) -> Result<Vec<Item>> {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let boot = boot_time();

        let mut items = list_scope(Scope::System, now, boot)?;
        // A missing user instance is normal — a headless login over SSH has none — so its
        // absence must not fail the whole scan.
        if let Ok(user) = list_scope(Scope::User, now, boot) {
            items.extend(user);
        }
        Ok(items)
    }

    fn toggle_support(&self) -> ToggleKind {
        ToggleKind::Both
    }

    fn updates(&self) -> Result<Vec<Update>> {
        // Units are shipped by packages; whatever provides them is what gets updated, and
        // reporting the same update twice would be worse than not reporting it here.
        Ok(Vec::new())
    }

    fn plan(&self, action: Action, item: &Item) -> Result<ActionPlan> {
        let (scope, unit) = split_id(&item.id)
            .ok_or_else(|| anyhow::anyhow!("`{}` is not a systemd item id", item.id))?;

        let verb = match action {
            Action::Start => "start",
            Action::Stop => "stop",
            Action::Restart => "restart",
            Action::Enable => "enable",
            Action::Disable => "disable",
            other => anyhow::bail!(
                "{other:?} is not something a service supports — a unit is provided by a \
                 package, so remove that instead."
            ),
        };

        // systemd has no dry-run, so the protection has to be applied here rather than by
        // parsing a simulation. Turning off a core service is refused for the same reason a
        // protected package cannot be removed: the user would lose the session they are using
        // to undo it.
        let blocked_reason = (item.safety.tier == SafetyTier::Protected
            || is_critical(unit, scope))
        .then(|| format!("Changes to {unit} are blocked to protect your system."));

        Ok(ActionPlan {
            action,
            backend: BackendId::Systemd,
            target: unit.to_string(),
            will_remove: Vec::new(),
            will_install: Vec::new(),
            will_upgrade: Vec::new(),
            disk_delta_bytes: None,
            download_bytes: None,
            protected_casualties: blocked_reason
                .is_some()
                .then(|| vec![unit.to_string()])
                .unwrap_or_default(),
            blocked_reason,
            command: vec![
                "systemctl".into(),
                scope.flag().into(),
                verb.into(),
                unit.to_string(),
            ],
            // The user's own systemd instance belongs to them; only the system one needs root.
            requires_root: scope == Scope::System,
            raw_output: "systemd has no dry-run mode. This plan is built from the unit's \
                         current state as reported by `systemctl show`."
                .into(),
        })
    }
}

/// Split `systemd:system:cron.service` back into its scope and unit name.
fn split_id(id: &str) -> Option<(Scope, &str)> {
    let rest = id.strip_prefix("systemd:")?;
    let (scope, unit) = rest.split_once(':')?;
    let scope = match scope {
        "system" => Scope::System,
        "user" => Scope::User,
        _ => return None,
    };
    Some((scope, unit))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verbatim `systemctl show` output for three units from Ubuntu 26.04.
    const SHOW: &str = "\
Id=accounts-daemon.service
Description=Accounts Service
ActiveState=active
SubState=running
UnitFileState=enabled
ActiveEnterTimestampMonotonic=3545817
NRestarts=0

Id=alsa-restore.service
Description=Save/Restore Sound Card State
ActiveState=active
SubState=exited
UnitFileState=static
ActiveEnterTimestampMonotonic=3403438
NRestarts=0

Id=brltty.service
Description=Braille Device Support
ActiveState=inactive
SubState=dead
UnitFileState=disabled
ActiveEnterTimestampMonotonic=0
NRestarts=2
";

    fn units() -> Vec<Unit> {
        parse_show(SHOW)
    }

    #[test]
    fn parses_a_block_per_unit() {
        let u = units();
        assert_eq!(u.len(), 3);
        assert_eq!(u[0].id, "accounts-daemon.service");
        assert_eq!(u[0].description, "Accounts Service");
        assert_eq!(u[0].active_enter_monotonic, 3_545_817);
        assert_eq!(u[2].restarts, 2);
    }

    #[test]
    fn running_and_enabled_are_tracked_independently() {
        // The distinction that motivated ToggleKind::Both. `brltty` is installed and disabled
        // and not running; a unit can equally be running while disabled.
        let u = units();
        assert!(u[0].is_running() && u[0].is_enabled() == Some(true));
        assert!(!u[2].is_running() && u[2].is_enabled() == Some(false));
    }

    #[test]
    fn a_static_unit_cannot_be_enabled_so_reports_no_boot_state() {
        // `alsa-restore` has no [Install] section. Reporting it as "disabled" would be wrong —
        // it runs, it just cannot be enabled or disabled by hand.
        let u = units();
        let static_unit = &u[1];
        assert_eq!(static_unit.unit_file_state, "static");
        assert_eq!(static_unit.is_enabled(), None);
        assert_eq!(static_unit.toggle_kind(), ToggleKind::StartStop);
        // It is a completed oneshot, so it is not "running" — see
        // `a_completed_oneshot_is_not_reported_as_running`. Being static and being finished are
        // independent facts and this test is only about the former.
        assert!(!static_unit.is_running());
    }

    #[test]
    fn an_ordinary_unit_offers_both_controls() {
        assert_eq!(units()[0].toggle_kind(), ToggleKind::Both);
        assert_eq!(units()[2].toggle_kind(), ToggleKind::Both);
    }

    #[test]
    fn activating_counts_as_running() {
        // Otherwise a unit flickers to "stopped" on any refresh that lands mid-start.
        let u = parse_show("Id=x.service\nActiveState=activating\nSubState=start\n");
        assert!(u[0].is_running());
    }

    #[test]
    fn a_completed_oneshot_is_not_reported_as_running() {
        // `alsa-restore.service` runs for milliseconds at boot and stays `active (exited)`
        // forever. systemd is right to call it active, but listing it among what is running
        // buries the services that really are — there are around sixty of these.
        let u = units();
        let oneshot = &u[1];
        assert_eq!(oneshot.active_state, "active");
        assert_eq!(oneshot.sub_state, "exited");
        assert!(!oneshot.is_running());

        // A genuinely running service is unaffected.
        assert!(u[0].is_running());
    }

    #[test]
    fn alias_units_are_not_listed_twice() {
        // Asking about `dbus-org.bluez.service` returns `Id=bluetooth.service`, so requesting
        // both names yields the same unit twice. De-duplicating by the requested name misses
        // this; it has to be done on the Id systemd reports back.
        let out = "\
Id=bluetooth.service
Description=Bluetooth service
ActiveState=active
SubState=running
UnitFileState=enabled

Id=bluetooth.service
Description=Bluetooth service
ActiveState=active
SubState=running
UnitFileState=alias
";
        let u = parse_show(out);
        assert_eq!(u.len(), 1, "expected the alias to collapse into one unit");
        // The canonical block arrives first and wins, so the real unit-file state is kept.
        assert_eq!(u[0].unit_file_state, "enabled");
    }

    #[test]
    fn a_value_containing_an_equals_sign_survives() {
        // Descriptions really do contain them, and splitting on every `=` would truncate.
        let u = parse_show("Id=x.service\nDescription=Run foo --bar=baz\nActiveState=active\n");
        assert_eq!(u[0].description, "Run foo --bar=baz");
    }

    #[test]
    fn blocks_stopping_a_core_system_service() {
        use crate::backend::PackageBackend;

        let backend = Systemd::new();
        let item = Item {
            id: "systemd:system:systemd-logind.service".into(),
            backend: BackendId::Systemd,
            name: "systemd-logind.service".into(),
            display_name: None,
            version: None,
            summary: None,
            size_bytes: None,
            install_reason: InstallReason::Unknown,
            safety: classify(
                &Unit {
                    id: "systemd-logind.service".into(),
                    active_state: "active".into(),
                    unit_file_state: "static".into(),
                    ..Default::default()
                },
                Scope::System,
            ),
            toggle: ToggleKind::Both,
            is_running: Some(true),
            is_enabled: Some(true),
            usage: Usage::default(),
            depends_on: vec![],
            required_by: vec![],
            is_application: false,
            icon: None,
            category: None,
        };

        assert_eq!(item.safety.tier, SafetyTier::Protected);

        let plan = backend.plan(Action::Stop, &item).unwrap();
        assert!(plan.is_blocked());
        assert!(plan
            .blocked_reason
            .unwrap()
            .contains("systemd-logind.service"));

        assert!(backend.plan(Action::Restart, &item).unwrap().is_blocked());
        assert!(backend.plan(Action::Start, &item).unwrap().is_blocked());
    }

    #[test]
    fn a_masked_unit_stays_protected() {
        let unit = Unit {
            id: "alsa-utils.service".into(),
            unit_file_state: "masked".into(),
            active_state: "inactive".into(),
            ..Default::default()
        };
        assert!(unit.is_masked());
        assert_eq!(classify(&unit, Scope::System).tier, SafetyTier::Protected);
        assert_eq!(unit.is_enabled(), Some(false));
    }

    #[test]
    fn separates_finished_tasks_and_missing_units_from_ordinary_services() {
        let units = parse_show("Id=backup.service\nLoadState=loaded\nType=oneshot\nActiveState=active\nSubState=exited\n\nId=missing.service\nLoadState=not-found\n");
        assert_eq!(units.len(), 1);
        let safety = classify(&units[0], Scope::System);
        assert_eq!(safety.headline, "Completed");
        assert_eq!(safety.tier, SafetyTier::Protected);
        assert!(is_critical(
            "gnome-session-manager@ubuntu.service",
            Scope::User
        ));
        assert!(is_critical("systemd-exit.service", Scope::User));
        assert!(is_critical("debug-shell.service", Scope::System));
        assert!(!is_critical("docker.service", Scope::System));
    }

    #[test]
    fn a_failed_unit_is_reported_as_such() {
        let unit = Unit {
            id: "something.service".into(),
            active_state: "failed".into(),
            sub_state: "failed".into(),
            unit_file_state: "enabled".into(),
            restarts: 7,
            ..Default::default()
        };
        let safety = classify(&unit, Scope::System);
        assert_eq!(safety.tier, SafetyTier::Risky);
        assert_eq!(safety.headline, "Failed");
    }

    #[test]
    fn user_scope_needs_no_root_but_system_scope_does() {
        use crate::backend::PackageBackend;

        let backend = Systemd::new();
        let mut item = Item {
            id: "systemd:user:pipewire.service".into(),
            backend: BackendId::Systemd,
            name: "pipewire.service".into(),
            display_name: None,
            version: None,
            summary: None,
            size_bytes: None,
            install_reason: InstallReason::Unknown,
            safety: Safety::new(SafetyTier::Risky, "Optional service", "…"),
            toggle: ToggleKind::Both,
            is_running: Some(true),
            is_enabled: Some(true),
            usage: Usage::default(),
            depends_on: vec![],
            required_by: vec![],
            is_application: false,
            icon: None,
            category: None,
        };

        let user_plan = backend.plan(Action::Restart, &item).unwrap();
        assert!(!user_plan.requires_root);
        assert!(user_plan.command.contains(&"--user".to_string()));

        item.id = "systemd:system:cron.service".into();
        let system_plan = backend.plan(Action::Restart, &item).unwrap();
        assert!(system_plan.requires_root);
        assert!(system_plan.command.contains(&"--system".to_string()));
    }

    #[test]
    fn removal_is_refused_with_an_explanation() {
        use crate::backend::PackageBackend;

        let backend = Systemd::new();
        let item = Item {
            id: "systemd:system:cron.service".into(),
            backend: BackendId::Systemd,
            name: "cron.service".into(),
            display_name: None,
            version: None,
            summary: None,
            size_bytes: None,
            install_reason: InstallReason::Unknown,
            safety: Safety::default(),
            toggle: ToggleKind::Both,
            is_running: Some(true),
            is_enabled: Some(true),
            usage: Usage::default(),
            depends_on: vec![],
            required_by: vec![],
            is_application: false,
            icon: None,
            category: None,
        };
        let err = backend.plan(Action::Remove, &item).unwrap_err().to_string();
        assert!(err.contains("provided by a package"), "{err}");
    }

    #[test]
    fn splits_an_item_id_back_into_scope_and_unit() {
        assert_eq!(
            split_id("systemd:user:pipewire.service"),
            Some((Scope::User, "pipewire.service"))
        );
        assert_eq!(
            split_id("systemd:system:cron.service"),
            Some((Scope::System, "cron.service"))
        );
        assert_eq!(split_id("apt:firefox"), None);
        assert_eq!(split_id("systemd:nonsense:x.service"), None);
    }
}
