<img src="assets/icon.svg" width="72" align="right" alt="">

# AppsManager

See where your Ubuntu apps came from, how much space they report using and what depends on them. Review a change before you approve it.

[**Try the live demo**](https://nishant-ng-bit.github.io/AppsManager/) · [**Download for Ubuntu**](https://github.com/nishant-ng-bit/AppsManager/releases/latest) · [User guide](docs/guide.md) · [Report a problem](https://github.com/nishant-ng-bit/AppsManager/issues/new/choose)

[![Build, interface and Ubuntu package checks](https://github.com/nishant-ng-bit/AppsManager/actions/workflows/checks.yml/badge.svg?branch=main)](https://github.com/nishant-ng-bit/AppsManager/actions/workflows/checks.yml)
[![License](https://img.shields.io/badge/license-GPL--3.0--or--later-4856bd)](LICENSE)

![AppsManager showing the sizes, sources, versions and activity of fictional apps on a dark desktop](docs/preview.png)

## Try it in a minute

The [browser demo](https://nishant-ng-bit.github.io/AppsManager/) uses fictional data. It cannot scan your computer or change packages.

- [Compare the two copies of Notes](https://nishant-ng-bit.github.io/AppsManager/?try=compare). Which one is the AppImage?
- Select **All apps**, then **Flatpak** under the size bar. Open **Canvas** to check the installation scope and runtime.
- [Explore a shared library](https://nishant-ng-bit.github.io/AppsManager/?try=library). Select a package under **Needed by** to see its details.

[Share one thing you found useful or confusing](https://github.com/nishant-ng-bit/AppsManager/issues/new?template=feedback.yml). Please use the sample data when describing what you tried.

## Install on Ubuntu

The release package targets **Ubuntu 24.04 on 64-bit Intel or AMD computers**. Download the `.deb` and `SHA256SUMS` from the [same release](https://github.com/nishant-ng-bit/AppsManager/releases/latest) into an empty directory. Open a terminal there.

```sh
sha256sum --check SHA256SUMS && sudo apt install ./appsmanager_*_amd64.deb
```

Launch **AppsManager** from the application menu. Use `/usr/bin/appsmanager --version` to check the installed package. For upgrades, repeat these steps with the latest release. A previous [per-user source install](CONTRIBUTING.md#per-user-install) can take precedence over the package in the menu.

## What you can do

| Section | Try this |
| --- | --- |
| My apps | Search with **Ctrl+F**, sort by size or activity, compare sources and inspect broken shortcuts. Install a trusted local `.deb` or AppImage. |
| Packages | Trace direct Ubuntu dependencies in either direction, including packages without launchers. |
| Updates | Review Ubuntu and Snap updates individually. Choose a local file for an AppImage update. |
| Free up space | Review downloaded packages, thumbnails and development caches before clearing them. |
| Services & Docker | Inspect service state, startup settings and Docker or Podman containers. |
| Developer tools | Inspect language runtimes and global npm, pnpm, pipx and Cargo tools. |

![Following an Ubuntu dependency to the three example apps that use it](docs/dependencies.png)

## Before changing your system

AppsManager checks an APT simulation before removing a package and blocks plans that would remove additional packages. Protected items and Flatpak installations are read-only. Other actions can affect services, settings or rollback options. Review the proposed operation and use installers from publishers you trust.

Reported sizes can include shared files. Activity is an estimate, and a missing timestamp gives no evidence that an app is unused. The [user guide](docs/guide.md) explains these signals, update sources and confirmation prompts.

## Contribute

[Build from source and run the checks](CONTRIBUTING.md) or [report a compatibility issue](https://github.com/nishant-ng-bit/AppsManager/issues/new/choose). Please keep real inventories and personal paths out of reports. Use the [private reporting channel](SECURITY.md) for vulnerabilities.

Released under [GPL-3.0-or-later](LICENSE).
