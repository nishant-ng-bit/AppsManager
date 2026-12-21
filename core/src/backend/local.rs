//! Local launchers and user-owned portable applications. Never execute a launcher to identify it.
use super::*;
use crate::model::{InstallReason, Safety, SafetyTier, Usage};
use anyhow::{ensure, Context};
use std::{
    collections::{BTreeMap, HashSet},
    fs,
    io::Read,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
};

pub struct Local;
pub(super) fn regular(path: &Path) -> bool {
    path.symlink_metadata().is_ok_and(|m| m.is_file())
}

pub(super) fn is_image(path: &Path) -> bool {
    let mut h = [0u8; 64];
    regular(path)
        && fs::File::open(path)
            .and_then(|mut f| f.read_exact(&mut h))
            .is_ok()
        && h.starts_with(b"\x7fELF")
        && &h[8..10] == b"AI"
        && matches!(h[10], 1 | 2)
}
pub(super) fn image_file(path: &Path) -> bool {
    path.extension()
        .and_then(|s| s.to_str())
        .is_some_and(|s| s.eq_ignore_ascii_case("appimage") || s.eq_ignore_ascii_case("appimg"))
}

pub(super) fn home() -> Result<PathBuf> {
    let home = PathBuf::from(std::env::var("HOME")?);
    ensure!(home.is_absolute(), "Home folder unavailable.");
    Ok(home)
}

fn command_path(input: &str) -> Option<&str> {
    let first = input.trim_start();
    if let Some(rest) = first.strip_prefix('"') {
        return rest.split_once('"').map(|s| s.0);
    }
    first.split_whitespace().next()
}

fn executable(desktop: &Path) -> Option<PathBuf> {
    let contents = fs::read_to_string(desktop).ok()?;
    let line = contents
        .split("[Desktop Entry]")
        .nth(1)?
        .lines()
        .map(str::trim)
        .take_while(|s| !s.starts_with('['))
        .find_map(|s| s.strip_prefix("Exec="))?;
    Some(PathBuf::from(command_path(line)?))
}

// Accept only exact paths in ~/Applications. For local wrapper scripts, recognise a
// single literal exec line. We never expand arbitrary shell variables or delete the wrapper.
fn image_target(home: &Path, desktop: &Path) -> Option<PathBuf> {
    let mut path = executable(desktop)?;
    if path.parent() == Some(home.join(".local/bin").as_path())
        && regular(&path)
        && path.metadata().ok()?.len() < 32_768
    {
        let script = fs::read_to_string(path).ok()?;
        let mut calls = script.lines().filter_map(|s| s.strip_prefix("exec "));
        let command = command_path(calls.next()?)?;
        if calls.next().is_some() {
            return None;
        }
        path = match command.strip_prefix("$HOME/") {
            Some(relative) => home.join(relative),
            None => PathBuf::from(command),
        };
    }
    let dir = home.join("Applications");
    if path.parent() != Some(&dir) || dir.is_symlink() {
        return None;
    }
    if path.is_symlink() {
        let resolved = path.canonicalize().ok()?;
        if resolved.parent() != Some(dir.canonicalize().ok()?.as_path()) {
            return None;
        }
        path = dir.join(resolved.file_name()?);
    }
    (image_file(&path) && is_image(&path)).then_some(path)
}

pub(super) fn launchers(home: &Path, image: &Path) -> Vec<PathBuf> {
    let dir = home.join(".local/share/applications");
    if dir.is_symlink() {
        return vec![];
    }
    let mut paths: Vec<_> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            regular(p)
                && p.extension().is_some_and(|e| e == "desktop")
                && p.file_name().is_some_and(|n| n != "AppsManager.desktop")
                && image_target(home, p).as_deref() == Some(image)
        })
        .collect();
    paths.sort();
    paths
}

pub(super) fn app_path(home: &Path, item: &Item) -> Result<PathBuf> {
    ensure!(
        item.backend == BackendId::Local && item.id.starts_with("appimage:"),
        "Choose a portable app."
    );
    let file = Path::new(&item.name);
    ensure!(
        file.file_name() == Some(file.as_os_str()) && image_file(file),
        "Invalid app name."
    );
    let dir = home.join("Applications");
    let path = dir.join(file);
    ensure!(
        !dir.is_symlink() && is_image(&path),
        "The app file changed. Scan again."
    );
    Ok(path)
}

fn shortcut_path(home: &Path, item: &Item) -> Result<PathBuf> {
    let path = Path::new(&item.name);
    let dir = home.join(".local/share/applications");
    ensure!(
        item.backend == BackendId::Local
            && item.id == format!("shortcut:{}", item.name)
            && path.file_name() == Some(path.as_os_str())
            && item.name.ends_with(".desktop")
            && item.name != "AppsManager.desktop"
            && item.name != "org.appsmanager.AppsManager.desktop"
            && !dir.is_symlink()
            && regular(&dir.join(path)),
        "This launcher is managed elsewhere."
    );
    Ok(dir.join(path))
}

pub(super) fn removal_files(home: &Path, item: &Item) -> Result<Vec<PathBuf>> {
    if item.id.starts_with("shortcut:") {
        return Ok(vec![shortcut_path(home, item)?]);
    }
    let app = app_path(home, item)?;
    let mut files = launchers(home, &app);
    files.push(app);
    Ok(files)
}

pub(super) fn list_in(home: &Path) -> Result<Vec<Item>> {
    let usage = crate::usage::UsageIndex::load();
    let mut seen = HashSet::new();
    let mut images = BTreeMap::new();
    let mut items = vec![];
    let user = home.join(".local/share/applications");
    let mut directories = vec![
        user.clone(),
        PathBuf::from("/usr/local/share/applications"),
    ];
    // Flatpak lists both scopes with distinct refs. Keep the launcher fallback
    // for machines without the CLI, and avoid adding the same app twice.
    if !crate::cmd::have("flatpak") {
        directories.push(home.join(".local/share/flatpak/exports/share/applications"));
        directories.push(PathBuf::from("/var/lib/flatpak/exports/share/applications"));
    }
    for dir in directories {
        let Ok(files) = fs::read_dir(&dir) else {
            continue;
        };
        for file in files.flatten() {
            let path = file.path();
            let Ok(id) = file.file_name().into_string() else {
                continue;
            };
            if id == "AppsManager.desktop"
                || id == "org.appsmanager.AppsManager.desktop"
                || !id.ends_with(".desktop")
                || !seen.insert(id.clone())
                || !path.is_file()
            {
                continue;
            }
            let Some((name, summary, icon, category)) =
                apt::parse_desktop_entry(&path.to_string_lossy())
            else {
                continue;
            };
            let editable = dir == user && !dir.is_symlink() && regular(&path);
            let prefix = if editable { "shortcut" } else { "local" };
            let mut item = Item {
                id: format!("{prefix}:{id}"),
                name: id.clone(),
                display_name: Some(name),
                summary,
                category,
                icon: icon.and_then(|i| crate::model::resolve_icon_data_uri(&i)),
                backend: BackendId::Local,
                is_application: true,
                version: None,
                size_bytes: None,
                install_reason: InstallReason::Unknown,
                safety: Safety::new(
                    SafetyTier::Risky,
                    "Shortcut",
                    "Removing the shortcut keeps the program and its data.",
                ),
                toggle: ToggleKind::None,
                is_enabled: None,
                is_running: None,
                depends_on: vec![],
                required_by: vec![],
                usage: usage.for_item(&[id], &[], None),
            };
            if editable {
                if let Some(target) = image_target(home, &path) {
                    images.entry(target).or_insert(item);
                    continue;
                }
                if executable(&path).is_some_and(|exe| exe.is_absolute() && !exe.exists()) {
                    item.safety.headline = "Broken shortcut".into();
                }
            } else {
                item.safety = Safety::new(
                    SafetyTier::Risky,
                    "External installer",
                    "Open the original software manager to update or uninstall this app.",
                );
            }
            items.push(item);
        }
    }
    let dir = home.join("Applications");
    if !dir.is_symlink() {
        for file in fs::read_dir(&dir).into_iter().flatten().flatten() {
            let path = file.path();
            let Ok(name) = file.file_name().into_string() else {
                continue;
            };
            if name.starts_with('.') || !image_file(&path) || !is_image(&path) {
                continue;
            }
            let Ok(meta) = file.metadata() else { continue };
            if meta.permissions().mode() & 0o111 == 0 && !images.contains_key(&path) {
                continue;
            }
            let mut item = images.remove(&path).unwrap_or_else(|| Item {
                id: String::new(),
                name: name.clone(),
                display_name: path.file_stem().map(|s| s.to_string_lossy().into_owned()),
                summary: None,
                icon: None,
                category: None,
                backend: BackendId::Local,
                is_application: true,
                version: None,
                size_bytes: None,
                install_reason: InstallReason::Manual,
                safety: Safety::default(),
                toggle: ToggleKind::None,
                is_running: None,
                is_enabled: None,
                depends_on: vec![],
                required_by: vec![],
                usage: Usage::default(),
            });
            item.id = format!("appimage:{name}");
            item.name = name;
            item.size_bytes = Some(meta.len());
            item.install_reason = InstallReason::Manual;
            item.safety = Safety::new(
                SafetyTier::Risky,
                "AppImage",
                "Uninstall moves the app and its menu shortcuts to Trash. Settings stay on disk.",
            );
            items.push(item);
        }
    }
    Ok(items)
}

impl PackageBackend for Local {
    fn id(&self) -> BackendId {
        BackendId::Local
    }
    fn is_available(&self) -> bool {
        true
    }
    fn health(&self) -> BackendHealth {
        BackendHealth::Ready
    }
    fn updates(&self) -> Result<Vec<Update>> {
        Ok(vec![])
    }
    fn list(&self) -> Result<Vec<Item>> {
        list_in(&home()?)
    }
    fn plan(&self, action: Action, item: &Item) -> Result<ActionPlan> {
        ensure!(action == Action::Remove, "Only removal is available here.");
        let files = removal_files(&home()?, item)?;
        let names: Vec<_> = files
            .iter()
            .map(|p| p.to_str().map(String::from).context("Invalid file name."))
            .collect::<Result<_>>()?;
        let mut command = vec!["/usr/bin/gio".into(), "trash".into(), "--".into()];
        command.extend(names.clone());
        Ok(ActionPlan {
            action,
            backend: self.id(),
            target: item.name.clone(),
            will_remove: names,
            will_install: vec![],
            will_upgrade: vec![],
            disk_delta_bytes: None,
            download_bytes: None,
            protected_casualties: vec![],
            blocked_reason: None,
            requires_root: false,
            command,
            raw_output: String::new(),
        })
    }
}
