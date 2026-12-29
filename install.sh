#!/usr/bin/env bash
# Builds dinorex and puts it in the app launcher. Run it again to update.
set -euo pipefail
root="$(cd "$(dirname "$0")" && pwd)"
# The app only opens an empty window for now.
workspace="$root"
export CARGO_TARGET_DIR="$HOME/.cache/dinorex-target" CARGO_BUILD_JOBS=4

cd "$workspace"
binary="$(nice -n 19 mise exec -- cargo build --release --message-format=json-render-diagnostics |
  jq -r 'select(.executable != null) | .executable' | tail -1)"
install -Dm755 "$binary" "$HOME/.local/bin/dinorex"

mkdir -p "$HOME/.local/share/applications"
cat > "$HOME/.local/share/applications/dinorex.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=dinorex
Comment=Terminals and sessions of the Rex server
Exec=$HOME/.local/bin/dinorex
Icon=utilities-terminal
Terminal=false
Categories=Development;
StartupWMClass=dinorex
EOF
echo "dinorex is in the launcher."
