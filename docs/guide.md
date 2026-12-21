# Using AppsManager

[Back to the project](../README.md)

## Everyday use

Open **AppsManager** from the Ubuntu app menu. In **My apps**, select an app for its version, size, activity and available actions. **More details** contains technical information. Use **Ctrl+F** to search. Select **Can uninstall** to hide shortcuts and protected apps. The trash button opens a preview before anything changes.

The app scans at startup and every five minutes while visible. Choose **Off**, 1, 5, 15 or 30 minutes to change the interval. **Scan now** and **Ctrl+R** refresh the inventory. A partial scan lists sources that could not be reached.

| Section | What you can do |
| --- | --- |
| My apps | Manage Ubuntu packages, Snaps and AppImages. Remove local menu shortcuts separately. The **Broken shortcuts** filter shows missing targets. Review Flatpak installations by scope and runtime. Use Flatpak to update or remove them. |
| Updates | Review individual updates from Ubuntu’s saved package list and Snap. **Check online** asks for administrator approval to refresh the Ubuntu list. Use Software Updater for protected components. |
| Free up space | Preview and confirm clearing downloaded packages, thumbnails or development caches. New builds may need to download them again. |
| Services & Docker | Start with **Common**, choose **Docker & Podman** for containers or **All** for every detected service. Search by friendly name or unit name. Start and stop work separately from automatic startup. Enabling a container sets its restart policy to `unless-stopped`. Disabling sets it to `no`. |
| Developer tools | Inspect runtimes and JDKs, review matching Ubuntu packages, update or remove global npm, pnpm and pipx tools, and remove Cargo tools. Project dependencies and externally managed runtimes are outside this scope. |
| Packages | Search all detected packages, including libraries, old Snap versions and system components. |

## Investigate a large app

Choose a source under the size bar. Sort by **Largest first** and open an app to check the package name, version and source. Choose **All sources** to clear the source filter. The total above the bar is for the full app inventory. Individual packages may share files. Unknown sizes are excluded. The total cannot predict how much disk space an uninstall would free.

Choose **Same name** to compare entries that have matching display names. Two versions can contain different settings or belong to unrelated projects. Check each entry separately. Shortcuts are excluded from this filter.

## Follow a dependency

For an Ubuntu package, open **Uses** to see direct dependencies or **Needed by** to see packages that depend on it. Select a name to open its details, then the back arrow to return. The search field appears for lists longer than six entries. Dependencies can include alternatives, and not every package will be present in the scan.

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
| Executable access time | Weak fallback for command-line tools. Background jobs may read the same files. |
| `~/.local/share/recently-used.xbel` | Documents opened per application |
| `org.gnome.shell favorite-apps` | Pinned applications, used only to *suppress* removal hints |
