#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
case "${1:-}" in
    --install-desktop|--update) exec bash scripts/install.sh ;;
    --scan) exec cargo run -q -p appsmanager-core --example scan ;;
    --gui|"") [[ -x "$HOME/.local/bin/appsmanager" ]] || bash scripts/install.sh
        exec "$HOME/.local/bin/appsmanager" ;;
    *) echo "Usage: ./run.sh [--gui|--scan|--install-desktop|--update]" >&2; exit 2 ;;
esac
