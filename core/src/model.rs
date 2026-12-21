//! Shared data model. Everything crossing the IPC boundary is defined here so the
//! TypeScript types in `src/lib/types.ts` have exactly one Rust counterpart.

use serde::{Deserialize, Serialize};

/// Which ecosystem an item came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BackendId {
    Apt,
    Dnf,
    Pacman,
    Flatpak,
    Snap,
    Local,
    Pnpm,
    Npm,
    Pipx,
    Cargo,
    Gem,
    Docker,
    Podman,
    Systemd,
}

impl BackendId {
    /// Label shown in the UI's backend filter.
    pub fn label(self) -> &'static str {
        match self {
            Self::Apt => "APT",
            Self::Dnf => "DNF",
            Self::Pacman => "Pacman",
            Self::Flatpak => "Flatpak",
            Self::Snap => "Snap",
            Self::Local => "Local",
            Self::Pnpm => "pnpm",
            Self::Npm => "npm",
            Self::Pipx => "pipx",
            Self::Cargo => "Cargo",
            Self::Gem => "RubyGems",
            Self::Docker => "Docker",
            Self::Podman => "Podman",
            Self::Systemd => "systemd",
        }
    }

    /// True for backends that manage the operating system itself, where removals
    /// carry the risk of breaking the desktop.
    pub fn is_system(self) -> bool {
        matches!(self, Self::Apt | Self::Dnf | Self::Pacman)
    }
}

/// How dangerous it is to remove an item.
///
/// The ordering matters: `Protected` is the highest tier, and an item that matches
/// signals for several tiers always takes the highest one. `Risky` — not `Safe` — is
/// the default when no signal is available, so a gap in our knowledge can never
/// present itself to the user as permission to delete.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SafetyTier {
    Safe,
    Risky,
    Protected,
}

impl SafetyTier {
    /// Combine two assessments, keeping the more cautious one.
    pub fn escalate(self, other: Self) -> Self {
        self.max(other)
    }
}

impl Default for SafetyTier {
    fn default() -> Self {
        Self::Risky
    }
}

/// A safety tier plus the evidence behind it. The reasons are shown verbatim in the
/// detail panel, so they are written as user-facing sentences rather than debug output.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Safety {
    pub tier: SafetyTier,
    /// Two or three words naming *why*, for table cells and grouping — "Superseded
    /// revision", "Unused dependency", "Needed to boot".
    ///
    /// Separate from `reasons` because the two have irreconcilable length requirements: a
    /// column six words wide truncates a full sentence mid-word, and a detail panel
    /// showing only "Needed to boot" fails to explain the consequence. Writing both
    /// deliberately beats deriving one from the other.
    pub headline: String,
    pub reasons: Vec<String>,
}

impl Safety {
    pub fn new(tier: SafetyTier, headline: impl Into<String>, reason: impl Into<String>) -> Self {
        Self {
            tier,
            headline: headline.into(),
            reasons: vec![reason.into()],
        }
    }

    /// Merge in another assessment, taking the more cautious tier and keeping both
    /// sets of evidence. The headline follows whichever tier won.
    pub fn merge(&mut self, other: Safety) {
        if other.tier > self.tier {
            self.headline = other.headline;
        }
        self.tier = self.tier.escalate(other.tier);
        self.reasons.extend(other.reasons);
    }
}

impl Default for Safety {
    fn default() -> Self {
        Self {
            tier: SafetyTier::Risky,
            headline: "Not assessed".into(),
            reasons: Vec::new(),
        }
    }
}

/// What kind of on/off control an item supports.
///
/// This is the distinction between a Docker container and an npm package: a container
/// can be running or stopped *and* set to come back at boot, while an npm package has
/// no such notion at all. Reporting it per-item means the UI renders toggles from
/// capability rather than from a hardcoded list of types.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToggleKind {
    /// No on/off concept. Install, update and remove are the only verbs.
    None,
    /// Can be running or stopped right now, but has no boot-time setting.
    StartStop,
    /// Has a boot-time setting, but no separate notion of running right now.
    EnableDisable,
    /// Both, tracked independently — a systemd unit can be running but disabled.
    Both,
}

impl ToggleKind {
    pub fn has_runtime_state(self) -> bool {
        matches!(self, Self::StartStop | Self::Both)
    }

    pub fn has_boot_state(self) -> bool {
        matches!(self, Self::EnableDisable | Self::Both)
    }

    /// Why no toggle is shown, for the one-line explanation in the detail panel.
    /// `None` when the item does have a toggle and no explanation is needed.
    pub fn absence_reason(self, backend: BackendId) -> Option<&'static str> {
        if self != Self::None {
            return None;
        }
        Some(match backend {
            BackendId::Pnpm
            | BackendId::Local
            | BackendId::Npm
            | BackendId::Pipx
            | BackendId::Cargo
            | BackendId::Gem => {
                "Language packages are libraries and command-line tools, not services — \
                 there is nothing to switch on or off. Update or remove them instead."
            }
            _ => "This package has no runtime state to toggle. Update or remove it instead.",
        })
    }
}

/// Whether a backend can actually be used right now.
///
/// A backend being *installed* and being *usable* are different things: Docker's CLI
/// can be on PATH while its daemon is down. Modelling that explicitly is what lets the
/// UI say "Docker daemon is stopped — start it" instead of rendering an empty list and
/// leaving the user to guess.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum BackendHealth {
    /// Present and working.
    Ready,
    /// Not installed on this system; the UI hides the backend entirely.
    Absent,
    /// Installed, but its daemon or socket is not running. Carries the systemd unit
    /// to offer as a one-click fix, when we know it.
    DaemonStopped {
        detail: String,
        fix_unit: Option<String>,
    },
    /// Installed and running, but the current user lacks permission — typically not
    /// being in the `docker` group.
    NeedsPermission { detail: String },
    /// Present but failing for some other reason; `detail` is shown to the user.
    Error { detail: String },
}

impl BackendHealth {
    pub fn is_ready(&self) -> bool {
        matches!(self, Self::Ready)
    }

    /// Whether the backend should appear in the UI at all. Broken-but-installed
    /// backends stay visible, because hiding them is what made the old Docker section
    /// silently disappear.
    pub fn is_visible(&self) -> bool {
        !matches!(self, Self::Absent)
    }
}

/// How an item came to be installed. Drives the applications-vs-dependencies split in
/// the Installed view, and feeds the safety engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum InstallReason {
    /// The user asked for this.
    Manual,
    /// Pulled in to satisfy some other package's dependency.
    Auto,
    /// Removed, but its configuration files are still on disk (dpkg `^rc`).
    Residual,
    Unknown,
}

/// What we can tell about whether something is actually being used.
///
/// Every field is optional because the available signals differ per item and per
/// desktop; the UI states what it knows and stays quiet about the rest rather than
/// inventing a number.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Usage {
    /// Unix seconds. From GNOME's `application_state`, or the executable's atime.
    pub last_used: Option<i64>,
    /// Unix seconds, from the package database's own timestamps.
    pub installed_at: Option<i64>,
    /// GNOME's own relevance score for the app. Comparable only against other apps.
    pub score: Option<f64>,
    /// Documents opened with this app, from `recently-used.xbel`.
    pub documents_opened: Option<u32>,
    /// For services and containers: seconds in the active state.
    pub uptime_secs: Option<u64>,
    /// For services: restart count, which surfaces a unit that is crash-looping.
    pub restarts: Option<u32>,
    /// The user pinned this to their dock or favourites. Suppresses removal hints
    /// regardless of what the other signals say.
    pub is_favourite: bool,
    /// Where `last_used` came from, so the UI can be honest about confidence.
    pub source: Option<String>,
}

impl Usage {
    /// True when we have enough evidence to claim it was never run: we know when it
    /// was installed, we had a way to detect use, and that way found nothing.
    pub fn never_used(&self) -> bool {
        self.installed_at.is_some()
            && self.last_used.is_none()
            && self.source.is_some()
            && !self.is_favourite
    }
}

/// One managed thing: a package, a container, a service, or a global CLI tool.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Item {
    /// Stable, globally unique: `"apt:firefox"`, `"docker:container:9f2a"`.
    pub id: String,
    pub backend: BackendId,
    pub name: String,
    /// Human-facing name when it differs from `name` (Flatpak and .desktop apps).
    pub display_name: Option<String>,
    pub version: Option<String>,
    pub summary: Option<String>,
    /// Disk footprint in bytes, where the backend can tell us.
    pub size_bytes: Option<u64>,
    pub install_reason: InstallReason,
    pub safety: Safety,
    pub toggle: ToggleKind,
    /// Running right now. `None` when the item has no runtime state.
    pub is_running: Option<bool>,
    /// Starts at boot. `None` when the item has no boot state.
    pub is_enabled: Option<bool>,
    pub usage: Usage,
    /// Packages this one needs.
    pub depends_on: Vec<String>,
    /// Packages that need this one. The length is the key safety signal.
    pub required_by: Vec<String>,
    /// True for things a person would recognise as an application, as opposed to a
    /// library or a dependency. Drives the grouping in the Installed view.
    pub is_application: bool,
    /// Desktop icon name or path if available.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// Categories from desktop entry (e.g., Network, Development, AudioVideo).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
}

/// An available upgrade for an installed item.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Update {
    pub item_id: String,
    pub backend: BackendId,
    pub name: String,
    pub current_version: String,
    pub new_version: String,
    /// Download size in bytes, where the backend reports it.
    pub download_bytes: Option<u64>,
    /// The item's safety tier, carried along so the Updates view can separate
    /// "update everything safe" from kernel and driver updates that deserve a decision.
    pub tier: SafetyTier,
    /// True for kernels, bootloaders and graphics drivers — updates that are usually
    /// wanted but that need a reboot or can affect booting.
    pub needs_attention: bool,
    pub is_security: bool,
}

/// A mutation the user has asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Remove,
    /// Remove including configuration files.
    Purge,
    Update,
    Start,
    Stop,
    Restart,
    Enable,
    Disable,
}

impl Action {
    /// Whether this action can destroy data or break the system, and therefore has to
    /// pass through the dry-run gate before it may run.
    pub fn is_destructive(self) -> bool {
        matches!(self, Self::Remove | Self::Purge)
    }

    pub fn needs_root(self, backend: BackendId) -> bool {
        match backend {
            // Per-user ecosystems never need root.
            BackendId::Pnpm
            | BackendId::Local
            | BackendId::Npm
            | BackendId::Pipx
            | BackendId::Cargo
            | BackendId::Gem => false,
            // Talking to the Docker socket needs group membership, not root.
            BackendId::Docker | BackendId::Podman => false,
            _ => true,
        }
    }
}

/// The parsed result of asking the package manager what an action *would* do, before
/// letting it happen. This is the object the confirmation sheet renders, and the
/// object the gate inspects.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActionPlan {
    pub action: Action,
    pub backend: BackendId,
    /// What the user asked to act on.
    pub target: String,
    /// Everything the package manager says it would remove, including collateral.
    pub will_remove: Vec<String>,
    /// Everything it would install or upgrade to satisfy the request.
    pub will_install: Vec<String>,
    pub will_upgrade: Vec<String>,
    /// Disk space freed (negative) or consumed (positive).
    pub disk_delta_bytes: Option<i64>,
    pub download_bytes: Option<u64>,
    /// Any name in `will_remove` that is `Protected`. Non-empty means blocked.
    pub protected_casualties: Vec<String>,
    /// Set when the gate refuses to let this run, with the reason to display.
    pub blocked_reason: Option<String>,
    /// The exact argv that would be executed, shown in the sheet so nothing is hidden.
    pub command: Vec<String>,
    pub requires_root: bool,
    /// The verbatim simulation output, available behind a disclosure triangle.
    pub raw_output: String,
}

impl ActionPlan {
    pub fn is_blocked(&self) -> bool {
        self.blocked_reason.is_some()
    }
}

/// A line of output from a running action, streamed to the UI as it arrives.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OutputLine {
    pub stream: OutputStream,
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OutputStream {
    Stdout,
    Stderr,
    /// Our own annotations, e.g. the command being run or its exit status.
    Meta,
}

/// One way of removing something, described in the terms its own ecosystem uses.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemovalOption {
    pub action: Action,
    /// Short label for the choice, e.g. "Remove, keep settings".
    pub label: String,
    /// One sentence on what happens to data if this is chosen.
    pub detail: String,
}

/// The removal choices available for one item.
///
/// Offered per backend rather than as a generic "also delete data?" checkbox, because the
/// question is genuinely different in each ecosystem and a generic toggle would have to lie
/// about at least one of them. apt distinguishes configuration from the package; snapd takes a
/// data snapshot unless told not to; Docker keeps named volumes unless told not to. Presenting
/// each in its own terms is the only way the answer is true.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemovalOptions {
    /// The conservative choice, always present.
    pub keep: RemovalOption,
    /// The thorough choice. `None` when the backend draws no distinction, in which case the UI
    /// must not invent one.
    pub purge: Option<RemovalOption>,
    /// What neither choice touches. Stated explicitly because users reasonably assume
    /// "remove everything" means everything, and for most package managers it does not extend
    /// into the home directory.
    pub untouched: Option<String>,
}

/// Helper to convert a desktop icon name or path to a data URI for clean webview rendering.
pub fn resolve_icon_data_uri(name_or_path: &str) -> Option<String> {
    if name_or_path.is_empty() {
        return None;
    }
    let p = std::path::Path::new(name_or_path);
    let resolved_path = if p.is_absolute() && p.exists() {
        Some(p.to_path_buf())
    } else {
        let home = std::env::var("HOME").unwrap_or_default();
        let candidates = [
            format!("{home}/.local/share/icons/hicolor/128x128/apps/{name_or_path}.png"),
            format!("{home}/.local/share/icons/hicolor/256x256/apps/{name_or_path}.png"),
            format!("{home}/.local/share/icons/hicolor/512x512/apps/{name_or_path}.png"),
            format!("{home}/.local/share/icons/hicolor/scalable/apps/{name_or_path}.svg"),
            format!("/usr/share/icons/Adwaita/scalable/apps/{name_or_path}.svg"),
            format!("/usr/share/icons/hicolor/64x64/apps/{name_or_path}.png"),
            format!("/usr/share/icons/hicolor/48x48/apps/{name_or_path}.png"),
            format!("/usr/share/icons/hicolor/128x128/apps/{name_or_path}.png"),
            format!("/usr/share/icons/hicolor/256x256/apps/{name_or_path}.png"),
            format!("/usr/share/icons/hicolor/scalable/apps/{name_or_path}.svg"),
            format!("/usr/share/pixmaps/{name_or_path}.png"),
            format!("/usr/share/pixmaps/{name_or_path}.svg"),
            format!("/usr/share/icons/Yaru/48x48/apps/{name_or_path}.png"),
            format!("/usr/share/icons/Yaru/scalable/apps/{name_or_path}.svg"),
            format!("/usr/share/icons/Yaru/256x256/apps/{name_or_path}.png"),
        ];
        candidates
            .into_iter()
            .map(std::path::PathBuf::from)
            .find(|c| c.exists())
    };

    let Some(path) = resolved_path else {
        return Some(name_or_path.to_string());
    };

    let meta = std::fs::metadata(&path).ok()?;
    // Don't encode icons over 512KB
    if !meta.is_file() || meta.len() > 512 * 1024 {
        return Some(name_or_path.to_string());
    }

    let bytes = std::fs::read(&path).ok()?;
    let ext = path.extension().and_then(|s| s.to_str()).unwrap_or("");
    let mime = match ext {
        "png" => "image/png",
        "svg" => "image/svg+xml",
        "jpg" | "jpeg" => "image/jpeg",
        _ => "image/png",
    };

    let b64 = base64_encode(&bytes);
    Some(format!("data:{mime};base64,{b64}"))
}

fn base64_encode(data: &[u8]) -> String {
    const CHARSET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity((data.len() + 2) / 3 * 4);
    for chunk in data.chunks(3) {
        let b0 = chunk[0];
        let b1 = chunk.get(1).copied().unwrap_or(0);
        let b2 = chunk.get(2).copied().unwrap_or(0);
        out.push(CHARSET[(b0 >> 2) as usize] as char);
        out.push(CHARSET[(((b0 & 3) << 4) | (b1 >> 4)) as usize] as char);
        if chunk.len() > 1 {
            out.push(CHARSET[(((b1 & 0x0f) << 2) | (b2 >> 6)) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(CHARSET[(b2 & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}
