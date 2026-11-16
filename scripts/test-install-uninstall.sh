#!/usr/bin/env bash
# Verifies the install -> reinstall -> uninstall lifecycle of the generated
# redistributable bundles, including clean replacement of an existing install.
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

TARBALL="${CITETRACK_TARBALL:-}"
if [[ -z "$TARBALL" ]]; then
  TARBALL="$(ls dist/releases/citetrack-*-linux-*.tar.gz 2>/dev/null | head -n1 || true)"
fi
if [[ -z "$TARBALL" || ! -f "$TARBALL" ]]; then
  echo "No Linux tarball found; run ./scripts/package-release.sh first" >&2
  exit 1
fi

WORK="$(mktemp -d -t citetrack-install-test-XXXXXX)"
trap 'rm -rf "$WORK"' EXIT

tar -xzf "$TARBALL" -C "$WORK"
BUNDLE="$(find "$WORK" -mindepth 1 -maxdepth 1 -type d -name 'citetrack-*' | head -n1)"
PREFIX="$WORK/prefix"
export PREFIX

fail() { echo "  FAIL: $1" >&2; exit 1; }
ok() { echo "  ok: $1"; }

echo "==> [1/4] Fresh install creates all integrations"
bash "$BUNDLE/install.sh" >/dev/null
for f in \
  bin/cite-track bin/citetrack bin/cite-track-linux-widget \
  share/applications/org.citetrack.App.desktop \
  share/applications/org.citetrack.Widget.desktop \
  share/icons/hicolor/256x256/apps/org.citetrack.App.png \
  share/gnome-shell/extensions/citetrack@citetrack.org/extension.js \
  share/gnome-shell/extensions/citetrack@citetrack.org/metadata.json \
  share/gnome-shell/extensions/citetrack@citetrack.org/stylesheet.css \
  share/plasma/plasmoids/org.citetrack.plasmoid/metadata.json \
  share/plasma/plasmoids/org.citetrack.plasmoid/contents/ui/main.qml; do
  [[ -f "$PREFIX/$f" ]] || fail "missing installed file: $f"
done
ok "all files installed"

echo "==> [2/4] Reinstall replaces (does not merge with) an existing installation"
STALE_EXT="$PREFIX/share/gnome-shell/extensions/citetrack@citetrack.org/STALE-OLD-FILE.js"
STALE_PLAS="$PREFIX/share/plasma/plasmoids/org.citetrack.plasmoid/STALE-OLD-FILE.qml"
echo "stale" > "$STALE_EXT"
echo "stale" > "$STALE_PLAS"
echo "old binary" > "$PREFIX/bin/cite-track"

bash "$BUNDLE/install.sh" >/dev/null

[[ ! -e "$STALE_EXT" ]] || fail "stale GNOME extension file survived reinstall"
[[ ! -e "$STALE_PLAS" ]] || fail "stale KDE plasmoid file survived reinstall"
! grep -q "old binary" "$PREFIX/bin/cite-track" || fail "stale binary survived reinstall"
ok "stale files from a previous version are removed on reinstall"

echo "==> [3/4] Uninstall removes everything the installer created"
bash "$BUNDLE/uninstall.sh" >/dev/null
for f in \
  bin/cite-track bin/citetrack bin/cite-track-linux-widget \
  share/applications/org.citetrack.App.desktop \
  share/applications/org.citetrack.Widget.desktop \
  share/icons/hicolor/256x256/apps/org.citetrack.App.png \
  share/gnome-shell/extensions/citetrack@citetrack.org \
  share/plasma/plasmoids/org.citetrack.plasmoid; do
  [[ ! -e "$PREFIX/$f" ]] || fail "file survived uninstall: $f"
done
ok "uninstall removed all installed files"

echo "==> [4/4] macOS & Windows bundles have an uninstaller"
grep -q '"$STAGE_ROOT/$mac_pkg_name/uninstall.sh"' scripts/package-release.sh || fail "macOS uninstaller not generated"
grep -q 'write_windows_uninstall_ps1' scripts/package-release.sh || fail "Windows uninstaller not generated"
ok "uninstallers are generated for macOS and Windows"

echo "✅ install/uninstall lifecycle tests passed"
