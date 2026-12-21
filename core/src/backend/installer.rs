//! File installations are bound to the native picker selection. No caller-supplied
//! command or destination is accepted on confirmation.
use super::{apt, local};
use crate::{
    cmd,
    model::{BackendId, Item, SafetyTier},
    safety,
};
use anyhow::{bail, ensure, Context, Result};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{self, Read, Write},
    os::unix::fs::{DirBuilderExt, PermissionsExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Preview {
    pub name: String,
    pub filename: String,
    pub kind: String,
    pub size: u64,
    pub sha256: String,
    pub destination: String,
    pub replacing: bool,
    pub current: Option<String>,
    pub version: Option<String>,
    pub dependencies: Vec<String>,
}

pub struct Install {
    pub preview: Preview,
    source: PathBuf,
    target: Option<Item>,
    previous: Option<String>,
    stage: Option<Stage>,
}

fn digest(path: &Path) -> Result<String> {
    ensure!(local::regular(path), "Select a regular file.");
    let mut hash = Sha256::new();
    io::copy(&mut fs::File::open(path)?, &mut hash)?;
    Ok(format!("{:x}", hash.finalize()))
}

// A private directory keeps the filename and package bytes stable while the user reviews them.
struct Stage(PathBuf);
impl Stage {
    fn new(parent: &Path) -> Result<Self> {
        let mut random = [0u8; 16];
        fs::File::open("/dev/urandom")?.read_exact(&mut random)?;
        let path = parent.join(format!(".appsmanager-{:032x}", u128::from_ne_bytes(random)));
        fs::DirBuilder::new().mode(0o700).create(&path)?;
        Ok(Self(path))
    }
    fn copy(&self, from: &Path, name: &str) -> Result<PathBuf> {
        let path = self.0.join(name);
        let mut f = fs::File::create_new(&path)?;
        io::copy(&mut fs::File::open(from)?, &mut f)?;
        f.sync_all()?;
        Ok(path)
    }
}
impl Drop for Stage {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn deb_field(file: &str, key: &str) -> Result<String> {
    let run = cmd::run("/usr/bin/dpkg-deb", &["-f", file, key])?;
    let value = run.stdout_or_err("Reading the installer")?.trim();
    ensure!(
        !value.is_empty() && !value.contains(char::is_whitespace),
        "Missing or invalid package information."
    );
    Ok(value.into())
}
fn deb_preview(
    file: &Path,
    items: &[Item],
    target: Option<&Item>,
    preview: &mut Preview,
) -> Result<()> {
    let path = file.to_str().context("Unsupported file name.")?;
    let name = deb_field(path, "Package")?;
    let version = deb_field(path, "Version")?;
    ensure!(
        name.len() >= 2
            && name.as_bytes()[0].is_ascii_alphanumeric()
            && name
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"+.-".contains(&b)),
        "Invalid package name."
    );
    if let Some(item) = target {
        ensure!(
            item.backend == BackendId::Apt && name == item.name,
            "This file is for a different app. Select a package for {}.",
            item.name
        );
    }
    let installed = items
        .iter()
        .find(|i| i.backend == BackendId::Apt && i.name == name);
    ensure!(
        !matches!(name.as_str(), "apps-manager" | "appsmanager")
            && !safety::is_boot_critical(&name, "")
            && !installed.is_some_and(|i| i.safety.tier == SafetyTier::Protected),
        "Use Ubuntu’s Software Updater for this protected package."
    );
    let status = cmd::run(
        "/usr/bin/dpkg-query",
        &["-W", "-f=${db:Status-Abbrev}\t${Version}", &name],
    )?;
    if status.ok() && status.stdout.starts_with("ii") {
        let current = status
            .stdout
            .split_once('\t')
            .context("Cannot verify the installed version.")?
            .1;
        ensure!(
            installed.is_some(),
            "Scan again before updating this package."
        );
        ensure!(
            cmd::run(
                "/usr/bin/dpkg",
                &["--compare-versions", &version, "gt", current]
            )?
            .ok(),
            "Version {current} is already installed. Choose a newer version."
        );
        preview.current = Some(current.into());
        preview.replacing = true;
    } else {
        ensure!((status.status==1 || status.stdout.starts_with("rc")) && target.is_none(),"Ubuntu has put this package on hold or its status changed. Check it in Software Updater.");
    }
    let run = cmd::run(
        "/usr/bin/apt-get",
        &[
            "-s",
            "--no-remove",
            "--no-install-recommends",
            "install",
            path,
        ],
    )?;
    ensure!(
        run.ok(),
        "Ubuntu couldn’t install this package without conflicts. {}",
        run.stderr
            .lines()
            .last()
            .unwrap_or("Check the Ubuntu version and architecture.")
    );
    let sim = apt::parse_simulation(&run.stdout);
    ensure!(sim.remove.is_empty() && sim.upgrade.iter().all(|n|n==&name)
        && run.lines().any(|l| l.split_whitespace().take(2).eq(["Inst",name.as_str()])
            && l.split_once('(').and_then(|s|s.1.split_whitespace().next())==Some(&version)),
        "This installer would change other installed packages or install a different version. Use Ubuntu’s software manager.");
    preview.dependencies = sim.install.into_iter().filter(|n| n != &name).collect();
    preview.name = installed
        .and_then(|i| i.display_name.clone())
        .unwrap_or_else(|| name.clone());
    preview.destination = name;
    preview.version = Some(version);
    Ok(())
}

fn image_label(path: &Path) -> Result<String> {
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .context("Invalid file name.")?;
    let mut parts = vec![];
    for part in stem.split(['-', '_', ' ']).filter(|s| !s.is_empty()) {
        if !parts.is_empty()
            && (part
                .trim_start_matches('v')
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_digit())
                || matches!(
                    part.to_ascii_lowercase().as_str(),
                    "x86" | "linux" | "amd64" | "arm64" | "aarch64" | "x64"
                ))
        {
            break;
        }
        parts.push(part);
    }
    let name = parts.join(" ");
    ensure!(
        name.chars().any(|c| c.is_alphanumeric())
            && name
                .chars()
                .all(|c| c.is_alphanumeric() || " .+()".contains(c)),
        "Rename the file using letters, numbers, spaces or dashes."
    );
    Ok(name)
}

fn desktop_path(home: &Path, dest: &Path) -> PathBuf {
    let hash = Sha256::digest(dest.as_os_str().as_encoded_bytes());
    home.join(".local/share/applications")
        .join(format!("appsmanager-{:x}.desktop", hash))
}

fn image_preview(
    home: &Path,
    source: &Path,
    target: Option<&Item>,
    preview: &mut Preview,
) -> Result<Option<String>> {
    ensure!(
        local::is_image(source),
        "This file has no AppImage header. Download a Linux AppImage from the publisher."
    );
    let mut header = [0u8; 20];
    fs::File::open(source)?.read_exact(&mut header)?;
    let machine = u16::from_le_bytes([header[18], header[19]]);
    ensure!(
        matches!(
            (std::env::consts::ARCH, machine),
            ("x86_64", 62) | ("aarch64", 183) | ("x86", 3) | ("arm", 40)
        ),
        "This build is for another processor. Choose a {} AppImage.",
        std::env::consts::ARCH
    );
    let dir = home.join("Applications");
    ensure!(
        !dir.is_symlink(),
        "The Applications folder links elsewhere. Choose a regular local folder."
    );
    let label = image_label(source)?;
    let dest = if let Some(item) = target {
        let path = local::app_path(home, item)?;
        ensure!(
            image_label(&path)?.eq_ignore_ascii_case(&label),
            "The filenames suggest different apps. Use Install file to add this one separately."
        );
        path
    } else {
        let candidates: Vec<_> = fs::read_dir(&dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                local::image_file(p)
                    && local::is_image(p)
                    && image_label(p).is_ok_and(|n| n.eq_ignore_ascii_case(&label))
            })
            .collect();
        ensure!(
            candidates.len() <= 1,
            "Several copies exist. Select an app and choose Update from file."
        );
        candidates
            .into_iter()
            .next()
            .unwrap_or_else(|| dir.join(format!("{label}.AppImage")))
    };
    ensure!(!dest.is_symlink(), "A link already uses this app name.");
    preview.destination = dest.to_str().context("Unsupported destination.")?.into();
    preview.name = target.and_then(|i| i.display_name.clone()).unwrap_or(label);
    if dest.try_exists()? {
        ensure!(
            local::is_image(&dest),
            "Another file already uses this name."
        );
        let old = digest(&dest)?;
        if old == preview.sha256
            && dest.metadata()?.permissions().mode() & 0o111 != 0
            && !local::launchers(home, &dest).is_empty()
        {
            bail!("This AppImage is already installed.");
        }
        preview.replacing = true;
        return Ok(Some(old));
    }
    Ok(None)
}

fn install_image(
    home: &Path,
    source: &Path,
    preview: &Preview,
    previous: &Option<String>,
) -> Result<()> {
    let dest = Path::new(&preview.destination);
    let dir = home.join("Applications");
    let menu = home.join(".local/share/applications");
    ensure!(
        dest.parent() == Some(dir.as_path()) && !dir.is_symlink() && !menu.is_symlink(),
        "Application folders changed. Choose the file again."
    );
    fs::create_dir_all(&dir)?;
    fs::create_dir_all(&menu)?;
    let stage = Stage::new(&dir)?;
    let staged = stage.copy(source, "app")?;
    ensure!(
        digest(&staged)? == preview.sha256,
        "File changed. Choose the installer again."
    );
    fs::set_permissions(&staged, fs::Permissions::from_mode(0o755))?;
    let launcher = desktop_path(home, dest);
    let add_launcher = local::launchers(home, dest).is_empty();
    if add_launcher {
        ensure!(
            !preview
                .destination
                .contains(['\n', '\r', '"', '%', '`', '$', '\\'])
                && !preview.name.contains(['\n', '\r', '\\']),
            "Unsupported launcher path."
        );
        let mut desktop = fs::File::create_new(&launcher)
            .context("A menu shortcut already exists for this path.")?;
        if let Err(e)=writeln!(desktop,"[Desktop Entry]\nType=Application\nName={}\nExec=\"{}\"\nIcon=application-x-executable\nTerminal=false\nCategories=Utility;",preview.name,preview.destination){
            let _=fs::remove_file(&launcher);return Err(e.into())
        }
    }
    let result = (|| -> Result<()> {
        if let Some(old) = previous {
            ensure!(
                digest(dest)? == *old,
                "The existing app changed. Choose the file again."
            );
            fs::rename(&staged, dest)?;
        } else {
            fs::hard_link(&staged, dest)
                .context("Could not create the app file. Another file may already exist.")?;
        }
        Ok(())
    })();
    if result.is_err() && add_launcher {
        let _ = fs::remove_file(&launcher);
    }
    result
}

impl Install {
    pub fn prepare(path: &Path, target: Option<&Item>, items: &[Item]) -> Result<Self> {
        Self::prepare_in(&local::home()?, path, target, items)
    }
    fn prepare_in(home: &Path, path: &Path, target: Option<&Item>, items: &[Item]) -> Result<Self> {
        ensure!(local::regular(path), "Choose a regular installer file.");
        let filename = path
            .file_name()
            .and_then(|s| s.to_str())
            .context("Invalid filename.")?;
        let deb = filename.to_lowercase().ends_with(".deb");
        ensure!(
            deb || local::image_file(path),
            "Choose a .deb or .AppImage file."
        );
        let mut stage = None;
        let mut source = path.to_owned();
        if deb {
            let temp = Stage::new(Path::new("/tmp"))?;
            source = temp.copy(path, "installer.deb")?;
            stage = Some(temp);
        }
        let mut preview = Preview {
            name: String::new(),
            filename: filename.into(),
            kind: if deb { "deb" } else { "AppImage" }.into(),
            size: source.metadata()?.len(),
            sha256: digest(&source)?,
            destination: String::new(),
            replacing: false,
            current: None,
            version: None,
            dependencies: vec![],
        };
        let previous = if deb {
            deb_preview(&source, items, target, &mut preview)?;
            None
        } else {
            image_preview(home, &source, target, &mut preview)?
        };
        Ok(Self {
            preview,
            source,
            stage,
            target: target.cloned(),
            previous,
        })
    }
    pub fn apply(self, items: &[Item]) -> Result<()> {
        if self.stage.is_some() {
            ensure!(
                digest(&self.source)? == self.preview.sha256,
                "Installer changed. Choose the file again."
            );
            let mut fresh = self.preview.clone();
            fresh.current = None;
            fresh.replacing = false;
            deb_preview(&self.source, items, self.target.as_ref(), &mut fresh)?;
            ensure!(
                fresh == self.preview,
                "The proposed changes have changed. Review the installer again."
            );
            let out = Command::new("/usr/bin/pkexec")
                .args([
                    "/usr/bin/apt-get",
                    "-y",
                    "--no-remove",
                    "--no-install-recommends",
                    "install",
                ])
                .arg(&self.source)
                .stdin(Stdio::null())
                .output()?;
            ensure!(
                out.status.success(),
                "Ubuntu did not complete the installation. {}",
                String::from_utf8_lossy(&out.stderr)
                    .lines()
                    .last()
                    .unwrap_or("Check administrator approval.")
            );
            Ok(())
        } else {
            install_image(&local::home()?, &self.source, &self.preview, &self.previous)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn image(path: &Path, byte: u8) {
        let mut elf = [0; 128];
        elf[..11].copy_from_slice(b"\x7fELF\x02\x01\x01\x00AI\x02");
        elf[18] = if cfg!(target_arch = "aarch64") {
            183
        } else {
            62
        };
        elf[127] = byte;
        fs::write(path, elf).unwrap();
    }
    #[test]
    fn portable_install_replace_and_removal_scope() -> Result<()> {
        let root = Stage::new(Path::new("/tmp"))?;
        let home = &root.0;
        let file = home.join("My Notes-1.2-linux-x64.AppImage");
        image(&file, 1);
        let first = Install::prepare_in(home, &file, None, &[])?;
        assert!(!first.preview.replacing);
        let dest = PathBuf::from(&first.preview.destination);
        assert!(!dest.exists());
        install_image(home, &file, &first.preview, &first.previous)?;
        let launch = desktop_path(home, &dest);
        assert_eq!(local::launchers(home, &dest), vec![launch.clone()]);
        assert!(Command::new("desktop-file-validate")
            .arg(&launch)
            .status()?
            .success());
        assert!(file.exists());
        assert!(Install::prepare_in(home, &file, None, &[]).is_err());
        let items = local::list_in(home)?;
        let item = items
            .iter()
            .find(|item| item.id.starts_with("appimage:"))
            .unwrap();
        assert_eq!(item.display_name.as_deref(), Some("My Notes"));
        assert_eq!(local::removal_files(home, item)?, [launch, dest.clone()]);
        let update = home.join("My Notes-2.0.AppImage");
        image(&update, 2);
        let p = Install::prepare_in(home, &update, Some(item), &items)?;
        assert!(p.preview.replacing);
        image(&update, 3);
        assert!(install_image(home, &update, &p.preview, &p.previous).is_err());
        assert_eq!(digest(&dest)?, first.preview.sha256);
        image(&update, 2);
        install_image(home, &update, &p.preview, &p.previous)?;
        assert_eq!(digest(&dest)?, p.preview.sha256);
        assert_eq!(local::launchers(home, &dest).len(), 1);
        let other = home.join("Other.AppImage");
        image(&other, 4);
        assert!(Install::prepare_in(home, &other, Some(item), &items).is_err());
        Ok(())
    }
    #[test]
    fn portable_wrappers_and_shortcuts_have_distinct_removal_scopes() -> Result<()> {
        let root = Stage::new(Path::new("/tmp"))?;
        let home = &root.0;
        let menu = home.join(".local/share/applications");
        let bin = home.join(".local/bin");
        let apps = home.join("Applications");
        fs::create_dir_all(&menu)?;
        fs::create_dir_all(&bin)?;
        fs::create_dir(&apps)?;
        let real = apps.join("Sample-1.AppImage");
        let alias = apps.join("Sample.AppImage");
        image(&real, 1);
        std::os::unix::fs::symlink(&real, &alias)?;
        let wrapper = bin.join("open-sample");
        fs::write(
            &wrapper,
            "#!/bin/sh\nexec \"$HOME/Applications/Sample.AppImage\" \"$@\"\n",
        )?;
        let desktop = menu.join("sample.desktop");
        let shortcut = menu.join("other.desktop");
        for (path, exe) in [(&desktop, &wrapper), (&shortcut, &bin.join("absent"))] {
            fs::write(
                path,
                format!(
                    "[Desktop Entry]\nType=Application\nName=Sample\nExec={}\n",
                    exe.display()
                ),
            )?;
        }
        let items = local::list_in(home)?;
        let app = items
            .iter()
            .find(|i| i.id == "appimage:Sample-1.AppImage")
            .unwrap();
        let broken = items
            .iter()
            .find(|i| i.id == "shortcut:other.desktop")
            .unwrap();
        assert_eq!(broken.safety.headline, "Broken shortcut");
        assert_eq!(local::removal_files(home, broken)?, [shortcut.clone()]);
        let files = local::removal_files(home, app)?;
        assert_eq!(files, [desktop.clone(), real.clone()]);
        let trash = home.join(".local/share");
        assert!(Command::new("/usr/bin/gio")
            .args(["trash", "--"])
            .args(files)
            .env("HOME", home)
            .env("XDG_DATA_HOME", &trash)
            .status()?
            .success());
        assert!(trash.join("Trash/files/Sample-1.AppImage").exists());
        assert!(!desktop.exists() && !real.exists());
        assert!(shortcut.exists() && wrapper.exists() && alias.is_symlink());
        Ok(())
    }
    #[test]
    fn installer_rejects_links_and_unrelated_files() -> Result<()> {
        let root = Stage::new(Path::new("/tmp"))?;
        let home = &root.0;
        let file = home.join("Demo.AppImage");
        fs::write(&file, "ordinary text")?;
        assert!(Install::prepare_in(home, &file, None, &[]).is_err());
        image(&file, 1);
        fs::create_dir(home.join("Applications"))?;
        std::os::unix::fs::symlink(&file, home.join("Applications/Demo.AppImage"))?;
        assert!(Install::prepare_in(home, &file, None, &[]).is_err());
        Ok(())
    }
    #[test]
    fn deb_dry_run_never_installs_or_accepts_conflicts() -> Result<()> {
        let root = Stage::new(Path::new("/tmp"))?;
        let file = root.0.join("test app.deb");
        let dir = root.0.join("pkg");
        fs::create_dir_all(dir.join("DEBIAN"))?;
        for (name, extra, allowed) in [
            ("am-test-fixture", "", true),
            ("am-test-fixture", "Conflicts: bash\n", false),
            ("linux-image-fixture", "", false),
        ] {
            fs::write(dir.join("DEBIAN/control"),format!("Package: {name}\nVersion: 1.0\nArchitecture: all\nMaintainer: Demo <demo@example.org>\n{extra}Description: test only\n"))?;
            assert!(Command::new("dpkg-deb")
                .arg("--build")
                .arg(&dir)
                .arg(&file)
                .status()?
                .success());
            let result = Install::prepare_in(&root.0, &file, None, &[]);
            assert_eq!(result.is_ok(), allowed, "{:?}", result.err());
            if let Ok(plan) = result {
                assert_eq!(plan.preview.name, name);
                assert!(!plan.preview.replacing);
                let staged = plan.source.clone();
                drop(plan);
                assert!(!staged.exists());
            }
        }
        Ok(())
    }
}
