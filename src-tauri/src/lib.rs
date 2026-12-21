//! Tauri shell: window setup, IPC commands, and the scan cache.
//!
//! Deliberately thin. All system knowledge lives in `appsmanager-core`; this crate's job
//! is to expose it over IPC, hold the result of the last scan, and keep the safety gate on
//! the path of every destructive action.

use appsmanager_core::backend::{installer, BackendStatus, Registry};
use appsmanager_core::model::*;
use appsmanager_core::safety::gate;
use parking_lot::{Mutex, RwLock};
use rayon::prelude::*;
use std::collections::HashMap;

/// Result of a full scan, held so that views can be rendered and re-filtered without
/// re-reading the package database each time.
#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct Scan {
    pub items: Vec<Item>,
    pub backends: Vec<BackendStatus>,
    /// Unix seconds, so the UI can say "checked 4 minutes ago" rather than implying the
    /// data is live.
    pub scanned_at: i64,
}

/// Application state shared across IPC calls.
pub struct App {
    registry: Registry,
    operation: Mutex<()>,
    install: Mutex<Option<(String, installer::Install)>>,
    scan: RwLock<Scan>,
    /// Package name to safety tier, rebuilt on every scan. The gate needs this to judge
    /// a simulated removal's collateral.
    tiers: RwLock<gate::TierMap>,
    /// Plans that have been simulated, gated, and are therefore eligible to run.
    ///
    /// This is the security boundary of the whole IPC surface. [`execute`] takes an id from
    /// this map and nothing else — the frontend cannot hand over a command line, so there is
    /// no path from the web layer to an arbitrary privileged process. A plan is removed as
    /// soon as it runs, so an id cannot be replayed.
    pending: RwLock<HashMap<String, (Item, ActionPlan)>>,
}

impl App {
    fn new() -> Self {
        Self {
            registry: Registry::new(),
            operation: Mutex::new(()),
            install: Mutex::new(None),
            scan: RwLock::new(Scan::default()),
            tiers: RwLock::new(HashMap::new()),
            pending: RwLock::new(HashMap::new()),
        }
    }

    // Call under the operation lock whenever the underlying inventory can change.
    fn invalidate_previews(&self) {
        self.pending.write().clear();
        self.install.lock().take();
    }

    /// Re-read everything and refresh the cached tier map.
    fn rescan(&self) -> Scan {
        let _guard = self.operation.lock();
        let mut backends = self.registry.statuses();
        let mut items: Vec<Item> = backends
            .par_iter_mut()
            .flat_map_iter(|status| {
                if !status.health.is_ready() {
                    return vec![];
                }
                let Some(backend) = self.registry.get(status.id) else {
                    return vec![];
                };
                match backend.list() {
                    Ok(found) => {
                        status.item_count = found.len();
                        found
                    }
                    Err(e) => {
                        status.health = BackendHealth::Error {
                            detail: e.to_string(),
                        };
                        vec![]
                    }
                }
            })
            .collect();
        items.retain(|i| i.name != "apps-manager" && i.name != "AppsManager.desktop");
        let mut seen = std::collections::HashSet::new();
        items.retain(|i| seen.insert(i.id.clone()));
        self.invalidate_previews();
        let tiers: gate::TierMap = items
            .iter()
            .filter(|i| i.backend == BackendId::Apt)
            .map(|i| (i.name.clone(), i.safety.tier))
            .collect();

        let scan = Scan {
            items,
            backends,
            scanned_at: now_secs(),
        };
        *self.tiers.write() = tiers;
        *self.scan.write() = scan.clone();
        scan
    }
}

fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// IPC errors are strings because they all end up rendered to the user as one; there is no
/// case where the frontend branches on an error variant.
type IpcResult<T> = Result<T, String>;

#[tauri::command(async)]
fn scan(app: tauri::State<'_, App>) -> Scan {
    app.rescan()
}

/// The cached scan, or a fresh one if nothing has been scanned yet.
#[tauri::command(async)]
fn cached_scan(app: tauri::State<'_, App>) -> Scan {
    let cached = app.scan.read().clone();
    if cached.scanned_at == 0 {
        app.rescan()
    } else {
        cached
    }
}

#[tauri::command(async)]
fn updates(app: tauri::State<'_, App>) -> (Vec<Update>, Vec<String>) {
    let mut errors = vec![];
    let mut all = vec![];
    let sources = app.scan.read().backends.clone();
    for status in sources
        .iter()
        .filter(|s| s.health.is_ready() && matches!(s.id, BackendId::Apt | BackendId::Snap))
    {
        let Some(backend) = app.registry.get(status.id) else {
            continue;
        };
        let Ok(found) = backend.updates() else {
            errors.push(status.label.clone());
            continue;
        };
        let scan = app.scan.read();
        for mut update in found {
            if let Some(item) = scan.items.iter().find(|i| {
                i.backend == update.backend && i.name == update.name && i.is_enabled != Some(false)
            }) {
                update.item_id = item.id.clone();
                update.tier = item.safety.tier;
                all.push(update);
            }
        }
    }
    (all, errors)
}

/// Simulate an action and return the plan, with the gate already applied.
///
/// The only route to a destructive command. `execute` refuses anything that did not come
/// from here, so there is no path that skips the gate.
#[tauri::command(async)]
fn plan_action(
    app: tauri::State<'_, App>,
    item_id: String,
    action: Action,
) -> IpcResult<PreparedPlan> {
    let _guard = app.operation.lock();
    let (target, plan, options) = {
        let scan = app.scan.read();
        let item = scan
            .items
            .iter()
            .find(|i| i.id == item_id)
            .ok_or_else(|| format!("no item with id `{item_id}` in the last scan"))?;

        let backend = app
            .registry
            .get(item.backend)
            .ok_or_else(|| format!("{} is not available", item.backend.label()))?;

        if item.safety.tier == SafetyTier::Protected {
            return Err("This item is protected or has no verified installer.".into());
        }
        if item.install_reason == InstallReason::Residual && action != Action::Purge {
            return Err("Only leftover settings can be cleared.".into());
        }
        if action.is_destructive() && item.is_running == Some(true) {
            return Err("Stop this item before removing it.".into());
        }
        if matches!(action, Action::Enable | Action::Disable) && item.is_enabled.is_none()
            || matches!(action, Action::Start | Action::Stop | Action::Restart)
                && item.is_running.is_none()
        {
            return Err("This switch is unavailable.".into());
        }
        let mut plan = backend.plan(action, item).map_err(|e| e.to_string())?;
        gate::apply(&mut plan, &app.tiers.read());
        if item.backend == BackendId::Apt
            && plan.will_remove.iter().any(|name| name != &item.name)
            && !plan.is_blocked()
        {
            plan.blocked_reason = Some(
                "This would also remove other software. AppsManager has blocked the change.".into(),
            );
        }
        (item.clone(), plan, backend.removal_options(item))
    };

    // A blocked plan is never registered, so there is nothing for the UI to call `execute`
    // with even if it tried.
    let id = if plan.is_blocked() {
        None
    } else {
        let id = next_plan_id();
        app.pending
            .write()
            .insert(id.clone(), (target, plan.clone()));
        Some(id)
    };

    Ok(PreparedPlan { id, plan, options })
}

/// A simulated plan, its execution token, and the data choices available for the item.
#[derive(Debug, Clone, serde::Serialize)]
pub struct PreparedPlan {
    /// Token to pass to [`execute`]. `None` when the gate blocked the plan.
    pub id: Option<String>,
    pub plan: ActionPlan,
    pub options: RemovalOptions,
}

/// Identifiers for pending plans.
///
/// A counter combined with the process start time. It does not need to be cryptographically
/// unguessable — the frontend is a bundled asset, not a remote page, and the real protection is
/// that only a plan this process registered can run at all. What it does need is to never
/// repeat, so that a stale id from a cancelled sheet cannot collide with a live one.
fn next_plan_id() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("{}-{n}", std::process::id())
}

/// The removal choices for an item, without simulating anything.
///
/// Exposed separately so the confirmation sheet can offer "keep settings" or "remove
/// everything" before it decides which action to simulate.
#[tauri::command(async)]
fn removal_options(app: tauri::State<'_, App>, item_id: String) -> IpcResult<RemovalOptions> {
    let scan = app.scan.read();
    let item = scan
        .items
        .iter()
        .find(|i| i.id == item_id)
        .ok_or_else(|| format!("no item with id `{item_id}` in the last scan"))?;
    let backend = app
        .registry
        .get(item.backend)
        .ok_or_else(|| format!("{} is not available", item.backend.label()))?;
    Ok(backend.removal_options(item))
}

/// Which backends exist on this machine and whether each is usable.
///
/// Exposed separately from [`scan`] so the UI can show a stopped Docker daemon
/// immediately, without waiting for a full package scan to finish.
#[tauri::command(async)]
fn backend_status(app: tauri::State<'_, App>) -> Vec<BackendStatus> {
    app.registry.statuses()
}

/// Run a plan that [`plan_action`] registered.
///
/// Takes only an id. The command it runs is the one this process computed and the gate
/// approved; there is deliberately no parameter through which a command could be supplied.
///
/// Output is streamed to the window as `action-output` events rather than returned, because a
/// package manager can spend a minute unpacking and a silent wait is indistinguishable from a
/// hang. The final result arrives as `action-finished`.
#[tauri::command(async)]
fn execute(
    app_handle: tauri::AppHandle,
    app: tauri::State<'_, App>,
    plan_id: String,
) -> IpcResult<ActionOutcome> {
    let _guard = app.operation.lock();
    let (item, plan) = app
        .pending
        .write()
        .remove(&plan_id)
        .ok_or("This preview expired. Please check again.")?;
    app.invalidate_previews();
    let backend = app.registry.get(item.backend).ok_or("Source unavailable")?;
    let current = backend
        .plan(plan.action, &item)
        .map_err(|e| e.to_string())?;
    if current.is_blocked()
        || current.command != plan.command
        || current.will_remove != plan.will_remove
        || current.will_install != plan.will_install
        || current.will_upgrade != plan.will_upgrade
    {
        return Err("The changes differ from the preview. Scan again.".into());
    }
    let outcome = appsmanager_core::exec::run_plan(&plan, move |line| {
        use tauri::Emitter;
        let _ = app_handle.emit("action-output", &line);
    })
    .map_err(|e| e.to_string())?;
    Ok(ActionOutcome {
        exit_code: outcome.exit_code,
        succeeded: outcome.succeeded,
    })
}

/// Result of a completed action.
#[derive(Debug, Clone, serde::Serialize)]
pub struct ActionOutcome {
    pub exit_code: i32,
    pub succeeded: bool,
}

/// Discard a registered plan the user cancelled, so it cannot be run later.
#[tauri::command(async)]
fn cancel_plan(app: tauri::State<'_, App>, plan_id: String) {
    app.pending.write().remove(&plan_id);
    take_matching(&mut app.install.lock(), &plan_id);
}

/// Developer tools and runtimes (Node, Python, Java/JDKs, Rust, Docker, etc.)
#[tauri::command(async)]
fn get_dev_runtimes() -> Vec<appsmanager_core::dev_tools::DevRuntimeInfo> {
    appsmanager_core::dev_tools::scan_dev_runtimes()
}

/// Safe storage clean categories and sizes.
#[tauri::command(async)]
fn get_cleaner_summary() -> appsmanager_core::dev_tools::CleanerSummary {
    appsmanager_core::dev_tools::scan_storage_cleaner()
}

/// Run a safe quick clean category.
#[tauri::command(async)]
fn execute_quick_clean(
    app_handle: tauri::AppHandle,
    app: tauri::State<'_, App>,
    category_id: String,
) -> IpcResult<ActionOutcome> {
    let _guard = app.operation.lock();
    let summary = appsmanager_core::dev_tools::scan_storage_cleaner();
    let cat = summary
        .categories
        .into_iter()
        .find(|c| c.id == category_id)
        .ok_or_else(|| format!("Unknown clean category: {category_id}"))?;

    if !cat.safe_to_clean {
        return Err("This category cannot be cleaned automatically.".into());
    }
    app.invalidate_previews();
    let emitter = app_handle.clone();
    let result = {
        let plan = ActionPlan {
            action: Action::Remove,
            backend: BackendId::Apt,
            target: cat.title.clone(),
            will_remove: vec![cat.title.clone()],
            will_install: Vec::new(),
            will_upgrade: Vec::new(),
            disk_delta_bytes: Some(-(cat.size_bytes as i64)),
            download_bytes: None,
            protected_casualties: Vec::new(),
            blocked_reason: None,
            command: cat.command,
            requires_root: cat.requires_root,
            raw_output: String::new(),
        };

        appsmanager_core::exec::run_plan(&plan, move |line| {
            use tauri::Emitter;
            let _ = emitter.emit("action-output", &line);
        })
    };

    let outcome = result.map_err(|e| e.to_string())?;

    Ok(ActionOutcome {
        exit_code: outcome.exit_code,
        succeeded: outcome.succeeded,
    })
}

#[tauri::command(async)]
fn choose_installer(
    window: tauri::Window,
    app: tauri::State<'_, App>,
    item_id: Option<String>,
) -> IpcResult<Option<(String, installer::Preview)>> {
    let (tx, rx) = std::sync::mpsc::channel();
    let parent = window.clone();
    window
        .run_on_main_thread(move || {
            use gtk::prelude::*;
            let Ok(gtk_window) = parent.gtk_window() else {
                return;
            };
            let picker = gtk::FileChooserNative::new(
                Some("Choose an app installer"),
                Some(&gtk_window),
                gtk::FileChooserAction::Open,
                Some("Review"),
                Some("Cancel"),
            );
            let formats = gtk::FileFilter::new();
            formats.set_name(Some("Linux apps (.deb, .AppImage)"));
            for pattern in [
                "*.deb",
                "*.DEB",
                "*.AppImage",
                "*.appimage",
                "*.APPIMAGE",
                "*.appimg",
                "*.AppImg",
            ] {
                formats.add_pattern(pattern);
            }
            picker.add_filter(formats);
            let all = gtk::FileFilter::new();
            all.set_name(Some("All files"));
            all.add_pattern("*");
            picker.add_filter(all);
            picker.set_modal(true);
            let file = if picker.run() == gtk::ResponseType::Accept {
                picker.filename()
            } else {
                None
            };
            let _ = tx.send(file);
        })
        .map_err(|e| e.to_string())?;
    let Some(path) = rx.recv().map_err(|_| "Could not open the file picker.")? else {
        return Ok(None);
    };
    let _guard = app.operation.lock();
    let scan = app.scan.read();
    let target = match item_id {
        Some(id) => Some(
            scan.items
                .iter()
                .find(|i| i.id == id)
                .ok_or("Scan again to find this app.")?,
        ),
        None => None,
    };
    let install =
        installer::Install::prepare(&path, target, &scan.items).map_err(|e| e.to_string())?;
    let id = next_plan_id();
    let preview = install.preview.clone();
    *app.install.lock() = Some((id.clone(), install));
    Ok(Some((id, preview)))
}

// A late callback for an older dialog must leave the current preview intact.
fn take_matching<T>(slot: &mut Option<(String, T)>, token: &str) -> Option<T> {
    if slot.as_ref().is_some_and(|(id, _)| id == token) {
        slot.take().map(|(_, value)| value)
    } else {
        None
    }
}

#[tauri::command(async)]
fn install_file(app: tauri::State<'_, App>, plan_id: String) -> IpcResult<()> {
    let _guard = app.operation.lock();
    let install = take_matching(&mut app.install.lock(), &plan_id)
        .ok_or("This preview expired. Choose the installer again.")?;
    app.invalidate_previews();
    install
        .apply(&app.scan.read().items)
        .map_err(|e| e.to_string())
}

/// Manual refresh only. Local inventory scans never trigger an administrator prompt.
#[tauri::command(async)]
fn refresh_sources(app: tauri::State<'_, App>) -> IpcResult<()> {
    let _guard = app.operation.lock();
    app.invalidate_previews();
    let out = std::process::Command::new("/usr/bin/pkexec")
        .args([
            "/usr/bin/apt-get",
            "-o",
            "Acquire::Retries=1",
            "-o",
            "Acquire::http::Timeout=15",
            "--error-on=any",
            "update",
        ])
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|e| e.to_string())?;
    match out.status.code(){
        Some(0)=>Ok(()),
        Some(126)=>Err("Refresh cancelled.".into()),
        _=>Err("Couldn’t refresh Ubuntu’s package list. Check the connection and administrator approval.".into())
    }
}

/// Only rebuild the source tree this binary was built from. No paths or commands from IPC.
#[tauri::command(async)]
fn rebuild(app_handle: tauri::AppHandle, app: tauri::State<'_, App>) -> IpcResult<()> {
    let _guard = app
        .operation
        .try_lock()
        .ok_or("Wait for the current operation to finish.")?;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap();
    let out = std::process::Command::new("/bin/bash")
        .current_dir(root)
        .arg("scripts/install.sh")
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        let log = format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        return Err(log
            .lines()
            .rev()
            .take(8)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect::<Vec<_>>()
            .join("\n"));
    }
    let home = std::env::var("HOME").map_err(|e| e.to_string())?;
    std::process::Command::new(format!("{home}/.local/bin/appsmanager"))
        .spawn()
        .map_err(|e| e.to_string())?;
    app_handle.exit(0);
    Ok(())
}

/// Start the application.
pub fn run() {
    tauri::Builder::default()
        .manage(App::new())
        .setup(|_| {
            use gtk::prelude::*;
            if let Some(settings) = gtk::Settings::default() {
                settings.set_gtk_decoration_layout(Some(":minimize,maximize,close"));
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            scan,
            rebuild,
            choose_installer,
            refresh_sources,
            install_file,
            cached_scan,
            updates,
            plan_action,
            removal_options,
            execute,
            cancel_plan,
            backend_status,
            get_dev_runtimes,
            get_cleaner_summary,
            execute_quick_clean,
        ])
        .run(tauri::generate_context!())
        .expect("failed to start AppsManager");
}

#[cfg(test)]
mod tests {
    use super::take_matching;

    #[test]
    fn stale_callback_preserves_newer_install_and_tokens_are_single_use() {
        let mut staged = Some(("current".to_owned(), 42));
        assert_eq!(take_matching(&mut staged, "old"), None);
        assert_eq!(take_matching(&mut staged, "current"), Some(42));
        assert_eq!(take_matching(&mut staged, "current"), None);
    }
}
