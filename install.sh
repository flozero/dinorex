#!/usr/bin/env bash
# Builds dinorex and puts it in the app launcher. Run it again to update.
set -euo pipefail
root="$(cd "$(dirname "$0")" && pwd)"
export CARGO_TARGET_DIR="$HOME/.cache/dinorex-target" CARGO_BUILD_JOBS=4

cd "$root"
binary="$(nice -n 19 mise exec -- cargo build --release --message-format=json-render-diagnostics |
  jq -r 'select(.executable != null) | .executable' | tail -1)"
install -Dm755 "$binary" "$HOME/.local/bin/dinorex"
install -Dm644 assets/logo.svg "$HOME/.local/share/icons/hicolor/scalable/apps/dinorex.svg"

mkdir -p "$HOME/.local/share/applications"
cat > "$HOME/.local/share/applications/dinorex.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=dinorex
Comment=Terminals and sessions of the Rex server
Exec=$HOME/.local/bin/dinorex %u
Icon=dinorex
Terminal=false
Categories=Development;
MimeType=x-scheme-handler/rex;
Actions=new-window;quick-terminal;quit;
StartupWMClass=dinorex

[Desktop Action new-window]
Name=New Window
Exec=$HOME/.local/bin/dinorex --new-window

[Desktop Action quick-terminal]
Name=Quick Terminal
Exec=$HOME/.local/bin/dinorex --quick-terminal

[Desktop Action quit]
Name=Quit
Exec=$HOME/.local/bin/dinorex --quit
EOF
update-desktop-database -q "$HOME/.local/share/applications" || true
echo "dinorex is in the launcher."
