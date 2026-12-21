<img src="assets/icon.svg" width="76" align="right" alt="">

# AppsManager

Review installed apps, background services and developer tools on Ubuntu. See what a package removal would change before deciding whether to proceed.

![AppsManager showing the read-only sample inventory](docs/preview.png)

## Try the interface without changing your system

Install Node.js 22 and npm. From the repository root, run the following commands and open the local address printed by Vite.

```sh
npm ci
npm run demo
npm run dev
```

The demo creates eight fictional entries. Search for **Files** to see how a protected app looks. System actions require the native application. If you previously generated a real scan, the demo preserves it. Move that file out of `public/` before sharing your screen. Production builds exclude the preview data.

## Run the native app

This is a source release for Ubuntu. Use a test machine for installation, removal and service changes. The native app can request administrator privileges through the desktop.

With Node.js 22, npm and a current stable Rust toolchain installed, install the build dependencies and start the development window.

```sh
sudo apt install build-essential pkg-config libgtk-3-dev libwebkit2gtk-4.1-dev librsvg2-dev desktop-file-utils pkexec
npm ci
npm run app
```

## Everyday use

Open **AppsManager** from the Ubuntu app menu. In **My apps**, select an app for its version, size, activity and available actions. **More details** contains technical information. Use **Ctrl+F** to search. Select **Can uninstall** to hide shortcuts and protected apps. The trash button opens a preview before anything changes.

The app scans at startup and every five minutes while visible. Choose **Off**, 1, 5, 15 or 30 minutes to change the interval. **Scan now** and **Ctrl+R** refresh the inventory. A partial scan lists sources that could not be reached.

| Section | What you can do |
| --- | --- |
| My apps | Manage Ubuntu packages, Snaps and AppImages. Remove local menu shortcuts separately. The **Broken shortcuts** filter shows missing targets. Shared launchers and Flatpak exports stay with their original software manager. |
| Updates | Review individual updates from Ubuntu’s saved package list and Snap. **Check online** asks for administrator approval to refresh the Ubuntu list. Use Software Updater for protected components. |
| Free up space | Preview and confirm clearing downloaded packages, thumbnails or development caches. New builds may need to download them again. |
| Services & Docker | Start with **Common**, choose **Docker & Podman** for containers or **All** for every detected service. Search by friendly name or unit name. Start and stop work separately from automatic startup. Enabling a container sets its restart policy to `unless-stopped`. Disabling sets it to `no`. |
| Developer tools | Inspect runtimes and JDKs, review matching Ubuntu packages, update or remove global npm, pnpm and pipx tools, and remove Cargo tools. Project dependencies and externally managed runtimes are outside this scope. |
| Packages | Search all detected packages, including libraries, old Snap versions and system components. |

## Installing from a file

Choose **My apps → Install file**, select a downloaded installer and review the change. To update a specific app, open its details and choose **Update from .deb** or **Update from AppImage**. Only use files from publishers you trust. The format and checksum checks cannot establish who published a file.

- Ubuntu previews a `.deb` with APT. The app blocks downgrades, package removals, unrelated upgrades and protected targets. Installation requires administrator approval. A package can run system-wide installation scripts.
- A Linux AppImage is copied into `~/Applications` and added to your app menu. Replacement uses the existing path so shortcuts keep working. Close the app first and check the filename and version yourself. AppImage updates require choosing a file manually.
- Uninstalling a recognized AppImage moves the file and matching local menu entries to Trash. Settings, wrapper scripts and aliases stay on disk. **Remove shortcut** moves just the selected menu entry to Trash.

## Reviewing changes

**Protected** blocks changes. **Review first** means other apps, scripts or personal data may be affected. **Lower risk** indicates evidence such as an old Snap revision or an automatic dependency listed by Ubuntu for removal. Removing a rollback version gives up that recovery option. No rating guarantees that you no longer need an item.

The desktop app checks an APT simulation before removal and refuses plans that remove additional packages. For other sources it previews the intended change. Approved plans are single-use, checked again before execution and invalidated by a rescan. Administrator actions use the desktop polkit prompt. Cache cleanup has a separate confirmation and a fixed list of categories.

## Usage signals

Activity is an estimate. Missing history never proves an app is unused. File access times may reflect indexing or backups. Installation dates may reflect the most recent upgrade.

| Source | Gives |
| --- | --- |
| `~/.local/share/gnome-shell/application_state` | Per-application relevance score and last-seen time. GNOME may clear this history. |
| `/var/lib/dpkg/info/<pkg>.list` mtime | When a package arrived or was last upgraded |
| `/var/lib/snapd/snaps/<snap>_<rev>.snap` mtime | When a snap revision was downloaded |
| `/var/lib/snapd/desktop/applications/` | Maps a snap to its launchers, so snaps can be looked up in the history |
| Executable access time | Weak fallback for command-line tools — see the caveat below |
| `~/.local/share/recently-used.xbel` | Documents opened per application |
| `org.gnome.shell favorite-apps` | Pinned applications, used only to *suppress* removal hints |

## Architecture

```
Cargo.toml            workspace
core/                 pure Rust: no Tauri, no UI, tests run headless
  src/model.rs        Item, Safety, ToggleKind, BackendHealth, ActionPlan
  src/cmd.rs          subprocess layer — LC_ALL=C, stdin closed
  src/backend/mod.rs  trait PackageBackend + Registry
  src/backend/apt.rs  dpkg dump, reverse-dep inversion, desktop closure, dry-run parsing
  src/backend/snap.rs per-revision model, superseded-revision detection
  src/backend/local.rs user menu entries and portable app discovery
  src/backend/installer.rs file validation, previews and installation
  src/runtime/systemd.rs   units in both scopes, two-axis state, alias de-duplication
  src/runtime/container.rs Docker + Podman, daemon health, dangling images
  src/safety/         tiering, and the gate
  src/usage/          usage signals, and the access-time caveat
  examples/scan.rs    live harness — run the engine against this machine
  examples/dump.rs    export a real scan as JSON for frontend development
src-tauri/            window, IPC, scan cache; deliberately thin
src/                  React interface
  styles/tokens.css   the entire visual language, in one file
```

## Install or rebuild

The source build needs Node.js, npm, Rust, Cargo, GTK 3 and WebKitGTK 4.1 development libraries. For the first per-user install run `./run.sh --install-desktop`. Launch it from the app menu or use `./run.sh`.

After saving code in this checkout, click **Update AppsManager**. This runs `scripts/install.sh` from the source directory embedded at build time. It builds the frontend and Rust binary, replaces the local copy after a successful build and restarts the window. Only use this feature with a trusted checkout. Keep the project directory and build tools available. If you move the project, run `./run.sh --update` in the new location.

The per-user launcher is `~/.local/bin/appsmanager`, with the binary and icon in `~/.local/share/appsmanager`. The versioned menu entry is `~/.local/share/applications/org.appsmanager.AppsManager.desktop`. A hidden `AppsManager.desktop` masks the older system launcher for this account. Any existing system package stays installed.

## Development checks

```sh
cargo test --workspace
npm run build
./run.sh --scan
npm run app
```

Use a disposable environment for end-to-end destructive tests. The optional scan dump contains local application and service names. Keep it out of distributable builds.

For layout checks, build the frontend and make `playwright-core` and Chromium available. Set `CHROMIUM` to the browser executable if needed. The check renders a local scan in light and dark modes with requests intercepted locally. It prints the private temporary directory containing its screenshots.

```sh
fixture=$(mktemp)
cargo run --quiet -p appsmanager-core --example dump > "$fixture"
node scripts/screenshots.mjs "$fixture"
rm -f "$fixture"
```

## Contributing

For a bug report, include your Ubuntu version, package source, expected result and the smallest steps that reproduce the problem. Redact paths, user names and package inventories. For changes to package handling, include a test with synthetic metadata and run the workspace tests. Keep privileged operations in Rust.

## Licence

GPL-3.0-or-later.
