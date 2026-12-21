//! The backend abstraction.
//!
//! Adding a distro means adding one file here that implements [`PackageBackend`]. The
//! rest of the application — IPC, safety engine, every view — is written against this
//! trait and never against a specific package manager.

use anyhow::Result;

use crate::model::{
    Action, ActionPlan, BackendHealth, BackendId, Item, RemovalOption, RemovalOptions, ToggleKind,
    Update,
};

pub mod apt;
pub mod dev;
pub mod flatpak;
pub mod installer;
pub mod local;
pub mod snap;

/// One package ecosystem, container runtime, or service manager.
///
/// Implementations must be cheap to construct: they are all instantiated during the
/// startup probe, before we know which ones are usable. Do the real work in
/// [`PackageBackend::health`] and later.
pub trait PackageBackend: Send + Sync {
    fn id(&self) -> BackendId;

    /// Whether this backend's tooling is installed at all. Kept separate from
    /// [`health`](PackageBackend::health) because it must be fast — it is only a PATH
    /// lookup, while `health` may talk to a daemon.
    fn is_available(&self) -> bool;

    /// Whether the backend can be used right now, and if not, why. Only called when
    /// [`is_available`](PackageBackend::is_available) returned true.
    fn health(&self) -> BackendHealth;

    /// Everything this backend manages. Expected to be the slow call; the registry runs
    /// these in parallel across backends.
    fn list(&self) -> Result<Vec<Item>>;

    /// Available upgrades. Must not modify system state — no `apt-get update`, no
    /// `pacman -Sy` against the live database.
    fn updates(&self) -> Result<Vec<Update>>;

    /// The kind of on/off control this backend's items support. Uniform per backend
    /// for every current implementation, so it lives here rather than on each item.
    fn toggle_support(&self) -> ToggleKind {
        ToggleKind::None
    }

    /// Ask the underlying tool what `action` on `item` would actually do, without doing
    /// it. Destructive actions must never reach [`execute`](PackageBackend::execute)
    /// without passing through here first.
    fn plan(&self, action: Action, item: &Item) -> Result<ActionPlan>;

    /// How this item can be removed, and what happens to its data either way.
    ///
    /// The default is the honest one for anything without a data concept: a single choice and no
    /// claims. Backends that genuinely distinguish "keep settings" from "remove everything"
    /// override it and say so in their own terms.
    fn removal_options(&self, _item: &Item) -> RemovalOptions {
        RemovalOptions {
            keep: RemovalOption {
                action: Action::Remove,
                label: "Remove".into(),
                detail: "Removes the item.".into(),
            },
            purge: None,
            untouched: None,
        }
    }

    /// The argv to run for a plan that has been approved. Returned rather than spawned
    /// so that privilege escalation and output streaming stay in one place.
    fn command_for(&self, plan: &ActionPlan) -> Vec<String> {
        plan.command.clone()
    }
}

/// A backend paired with the health verdict from the last probe. Serialised to the UI
/// so it can render an installed-but-broken backend with an explanation instead of
/// hiding it.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct BackendStatus {
    pub id: BackendId,
    pub label: String,
    pub health: BackendHealth,
    /// How many items it reported on the last scan.
    pub item_count: usize,
}

/// Every backend compiled into the app, with the ones present on this machine probed.
pub struct Registry {
    backends: Vec<Box<dyn PackageBackend>>,
}

impl Registry {
    /// Construct the full set. No I/O beyond PATH lookups happens here.
    pub fn new() -> Self {
        use crate::runtime::{container, systemd};
        let all: Vec<Box<dyn PackageBackend>> = vec![
            Box::new(apt::Apt::new()),
            Box::new(local::Local),
            Box::new(flatpak::Flatpak),
            Box::new(snap::Snap::new()),
            Box::new(dev::DevPackages::new()),
            Box::new(systemd::Systemd::new()),
            Box::new(container::Containers::new(container::Engine::Docker)),
            Box::new(container::Containers::new(container::Engine::Podman)),
        ];
        Self {
            backends: all.into_iter().filter(|b| b.is_available()).collect(),
        }
    }

    pub fn get(&self, id: BackendId) -> Option<&dyn PackageBackend> {
        self.backends
            .iter()
            .find(|b| {
                b.id() == id
                    || ((matches!(
                        id,
                        BackendId::Npm | BackendId::Pnpm | BackendId::Pipx | BackendId::Cargo
                    )) && b.id() == BackendId::Npm)
            })
            .map(|b| b.as_ref())
    }

    /// Probe every present backend's health, in parallel — a stopped Docker daemon can
    /// take a second to time out and should not hold up the others.
    pub fn statuses(&self) -> Vec<BackendStatus> {
        use rayon::prelude::*;
        self.backends
            .par_iter()
            .map(|b| BackendStatus {
                id: b.id(),
                label: b.id().label().to_string(),
                health: b.health(),
                item_count: 0,
            })
            .collect()
    }
}

impl Default for Registry {
    fn default() -> Self {
        Self::new()
    }
}
