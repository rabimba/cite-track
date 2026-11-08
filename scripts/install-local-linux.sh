#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

echo "==> Building release binaries for CiteTrack..."
npm run ui:build
cargo build --release -p cite-track-cli -p cite-track-linux-widget
cargo build --release -p cite-track-desktop --features custom-protocol

mkdir -p "$HOME/.local/bin"
install -m 0755 target/release/citetrack "$HOME/.local/bin/citetrack"
install -m 0755 target/release/cite-track-linux-widget "$HOME/.local/bin/cite-track-linux-widget"
install -m 0755 target/release/cite-track "$HOME/.local/bin/cite-track"

ICON_DEST="$HOME/.local/share/icons/hicolor/256x256/apps/org.citetrack.App.png"
mkdir -p "$(dirname "$ICON_DEST")"
install -m 0644 "$ROOT_DIR/src-tauri/icons/icon.png" "$ICON_DEST"

APP_DESKTOP="$HOME/.local/share/applications/org.citetrack.App.desktop"
mkdir -p "$(dirname "$APP_DESKTOP")"
cat > "$APP_DESKTOP" <<EOF
[Desktop Entry]
Type=Application
Name=CiteTrack
Comment=Native Academic Citation Tracker, Desktop Widget & Analytics Studio
Exec=$HOME/.local/bin/cite-track --studio
Icon=$ICON_DEST
Terminal=false
Categories=Science;Education;Utility;
StartupWMClass=cite-track
EOF

EXT_DEST="$HOME/.local/share/gnome-shell/extensions/citetrack@citetrack.org"
mkdir -p "$(dirname "$EXT_DEST")"
ln -sfn "$ROOT_DIR/platforms/linux/gnome-extension/citetrack@citetrack.org" "$EXT_DEST"

PLASMOID_DEST="$HOME/.local/share/plasma/plasmoids/org.citetrack.plasmoid"
mkdir -p "$(dirname "$PLASMOID_DEST")"
ln -sfn "$ROOT_DIR/platforms/linux/kde-plasmoid/org.citetrack.plasmoid" "$PLASMOID_DEST"

echo "✅ Installed binaries to ~/.local/bin/{cite-track,cite-track-linux-widget,citetrack}"
echo "✅ Linked GNOME 45-48 extension to $EXT_DEST (enable via: gnome-extensions enable citetrack@citetrack.org)"
echo "✅ Linked KDE Plasma 6 Plasmoid to $PLASMOID_DEST"
