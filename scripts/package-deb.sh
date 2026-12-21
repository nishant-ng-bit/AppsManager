#!/usr/bin/env bash
# Run from the checkout after building the native release with custom-protocol.
set -euo pipefail
cd "$(dirname "$0")/.."
root=$PWD
bin=$root/target/release/appsmanager
version=$(node -p 'require("./package.json").version')
arch=$(dpkg --print-architecture)
[[ "$("$bin" --version)" == "AppsManager $version" ]]
[[ "$(node -p 'require("./src-tauri/tauri.conf.json").version')" == "$version" ]]
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
pkg=$work/pkg
id=org.appsmanager.AppsManager
mkdir -p "$pkg/DEBIAN" "$pkg/usr/share/applications" "$work/debian" "$root/package"
install -Dm755 "$bin" "$pkg/usr/bin/appsmanager"
install -Dm644 LICENSE "$pkg/usr/share/doc/appsmanager/copyright"
for side in 32 128 256 512; do
    case "$side" in
        256) icon=128x128@2x ;;
        512) icon=icon ;;
        *) icon=${side}x${side} ;;
    esac
    install -Dm644 "src-tauri/icons/$icon.png" "$pkg/usr/share/icons/hicolor/${side}x${side}/apps/$id.png"
done
desktop="$pkg/usr/share/applications/$id.desktop"
cat > "$desktop" <<ENTRY
[Desktop Entry]
Type=Application
Name=AppsManager
Comment=Review applications, packages, developer tools and services
Exec=/usr/bin/appsmanager
Icon=$id
Terminal=false
Categories=Utility;
StartupWMClass=appsmanager
ENTRY
desktop-file-validate "$desktop"
cd "$work"
touch debian/control
deps=$(dpkg-shlibdeps -O -e"$pkg/usr/bin/appsmanager")
[[ "$deps" == shlibs:Depends=?* ]]
cat > "$pkg/DEBIAN/control" <<CONTROL
Package: appsmanager
Version: $version
Section: utils
Priority: optional
Architecture: $arch
Maintainer: Nishant Gupta <250688982+nishant-ng-bit@users.noreply.github.com>
Installed-Size: $(du -sk "$pkg/usr" | cut -f1)
Depends: ${deps#shlibs:Depends=}, pkexec, apt, desktop-file-utils, librsvg2-common
Homepage: https://github.com/nishant-ng-bit/AppsManager
Description: Inspect and manage installed apps on Ubuntu
 Compare app sizes across package sources, inspect direct dependencies,
 and review proposed changes to apps, developer tools and services.
CONTROL
file=appsmanager_${version}_${arch}.deb
cd "$root/package"
dpkg-deb --root-owner-group --build "$pkg" "$file"
dpkg-deb --info "$file"
dpkg-deb --extract "$file" "$work/check"
[[ "$("$work/check/usr/bin/appsmanager" --version)" == "AppsManager $version" ]]
sha256sum "$file" > SHA256SUMS
sha256sum --check SHA256SUMS
