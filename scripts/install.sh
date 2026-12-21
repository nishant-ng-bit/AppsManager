#!/usr/bin/env bash
# Per-user install. Build completely before replacing the running binary.
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
if [[ ! -x node_modules/.bin/vite ]] || ! cmp -s package-lock.json node_modules/.appsmanager-lock; then
    npm ci --no-audit --no-fund
    cp package-lock.json node_modules/.appsmanager-lock
fi
npm run build
cargo build --locked --release -j 5 -p appsmanager --features custom-protocol
bin="$HOME/.local/bin"
share="$HOME/.local/share"
lib="$share/appsmanager"
mkdir -p "$bin" "$share/applications" "$lib"
install -m755 target/release/appsmanager "$lib/appsmanager.new"
install -m644 src-tauri/icons/128x128.png "$lib/icon.png"
{
    echo '#!/usr/bin/env bash'
    printf 'export PATH="%s:$HOME/.cargo/bin:$HOME/.local/bin:$HOME/.local/share/pnpm:$PATH"\n' "$(dirname "$(command -v node)")"
    echo 'cd "$HOME" || exit 1'
    echo 'exec "$HOME/.local/share/appsmanager/appsmanager" "$@"'
} > "$bin/appsmanager.new"
chmod 755 "$bin/appsmanager.new"
version=$(node -p 'require("./package.json").version')
entry=org.appsmanager.AppsManager.desktop
cat > "$lib/AppsManager.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=AppsManager $version
Comment=Manage apps, developer tools and background services
Exec=/usr/bin/env "$bin/appsmanager"
TryExec=$bin/appsmanager
Icon=$lib/icon.png
Terminal=false
Categories=Utility;
StartupWMClass=appsmanager
EOF
if command -v desktop-file-validate >/dev/null; then desktop-file-validate "$lib/AppsManager.desktop"; fi
mv -f "$lib/appsmanager.new" "$lib/appsmanager"
mv -f "$bin/appsmanager.new" "$bin/appsmanager"
install -m644 "$lib/AppsManager.desktop" "$share/applications/$entry.new"
mv -f "$share/applications/$entry.new" "$share/applications/$entry"
# Mask the old Ubuntu package's menu ID for this account.
cat > "$share/applications/AppsManager.desktop.new" <<EOF
[Desktop Entry]
Type=Application
Name=AppsManager
Hidden=true
EOF
mv -f "$share/applications/AppsManager.desktop.new" "$share/applications/AppsManager.desktop"
if command -v update-desktop-database >/dev/null; then
    update-desktop-database "$share/applications" || true
fi
