#!/usr/bin/env bash
# CiteTrack unified installer for macOS, Linux, and Windows (Git Bash / MSYS2 / WSL).
#
# Usage:
#   curl -fsSL https://raw.githubusercontent.com/rabimba/cite-track/main/install.sh | bash
#   ./install.sh                     # release if available, else build from source
#   ./install.sh --release           # force prebuilt GitHub Release download
#   ./install.sh --from-source       # force local build (requires rustup + node)
#   ./install.sh --uninstall         # remove installed binaries & integrations
#   ./install.sh --version v0.1.0    # pin a release tag (default: latest)
#
# Windows users on native PowerShell should use install.ps1 instead:
#   irm https://raw.githubusercontent.com/rabimba/cite-track/main/install.ps1 | iex
#
# Environment overrides:
#   CITETRACK_REPO   GitHub repo slug (default: rabimba/cite-track)
#   CITETRACK_PREFIX install prefix (Linux/macOS CLI, default: ~/.local)
#   CITETRACK_DATA_DIR where state lives (default: OS-local app data dir)
set -euo pipefail

REPO="${CITETRACK_REPO:-rabimba/cite-track}"
PREFIX="${CITETRACK_PREFIX:-$HOME/.local}"
MODE="auto"          # auto | release | source | uninstall
VERSION=""           # empty = latest release
ASSUME_YES=0

log()  { printf '==> %s\n' "$*"; }
warn() { printf '!!  %s\n' "$*" >&2; }
die()  { warn "$*"; exit 1; }

while [[ $# -gt 0 ]]; do
  case "$1" in
    --release) MODE="release"; shift ;;
    --from-source) MODE="source"; shift ;;
    --uninstall) MODE="uninstall"; shift ;;
    --version) VERSION="${2#v}"; shift 2 ;;
    --prefix) PREFIX="$2"; shift 2 ;;
    -y|--yes) ASSUME_YES=1; shift ;;
    -h|--help)
      sed -n '2,16p' "$0" | sed 's/^# \{0,1\}//'
      exit 0
      ;;
    *) die "Unknown option: $1 (see --help)" ;;
  esac
done

OS="$(uname -s)"
ARCH="$(uname -m)"

# --- Windows via Git Bash / MSYS2 / WSL: delegate to PowerShell installer ----
is_msys() { [[ "${OSTYPE:-}" == msys* || "${OSTYPE:-}" == cygwin* ]]; }
is_wsl() {
  [[ -n "${WSL_DISTRO_NAME:-}" ]] && return 0
  if [[ -r /proc/version ]] && grep -qi microsoft /proc/version 2>/dev/null; then
    return 0
  fi
  return 1
}

if is_msys; then
  log "Windows detected (MSYS/Git Bash) — delegating to install.ps1"
  HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
  if [[ -f "$HERE/install.ps1" ]]; then
    exec powershell.exe -NoProfile -ExecutionPolicy Bypass -File "$HERE/install.ps1" $([ "$MODE" = uninstall ] && echo -Uninstall) $([ -n "$VERSION" ] && echo "-Version v$VERSION")
  fi
  die "Run install.ps1 directly, or re-clone the repo (install.ps1 not found next to install.sh)"
fi

if is_wsl; then
  warn "WSL detected: CiteTrack needs a native desktop environment for widgets."
  warn "Installing the CLI only; run the Windows installer for the full app."
fi

host_arch() {
  case "$ARCH" in
    x86_64|amd64) echo "x86_64" ;;
    aarch64|arm64) echo "aarch64" ;;
    *) echo "$ARCH" ;;
  esac
}

quit_running_app() {
  case "$OS" in
    Darwin)
      osascript -e 'quit app "CiteTrack"' >/dev/null 2>&1 || true ;;
    Linux*)
      pkill -f 'cite-track' >/dev/null 2>&1 || true ;;
  esac
  sleep 1
}

# --- Uninstall --------------------------------------------------------------
do_uninstall() {
  log "Uninstalling CiteTrack…"
  quit_running_app
  if [[ "$OS" == Darwin ]]; then
    rm -rf /Applications/CiteTrack.app
    rm -f "$HOME/.local/bin/citetrack"
  else
    rm -f "$PREFIX/bin/cite-track" "$PREFIX/bin/cite-track-linux-widget" "$PREFIX/bin/citetrack"
    rm -f "$PREFIX/share/applications/org.citetrack.App.desktop" "$PREFIX/share/applications/org.citetrack.Widget.desktop"
    rm -rf "$PREFIX/share/gnome-shell/extensions/citetrack@citetrack.org"
    rm -rf "$PREFIX/share/plasma/plasmoids/org.citetrack.plasmoid"
  fi
  echo "✅ CiteTrack binaries removed. Your citation data (SQLite) was preserved."
}

[[ "$MODE" == "uninstall" ]] && { do_uninstall; exit 0; }

# --- Are we inside a git checkout? ------------------------------------------
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
IN_REPO=0
if [[ -f "$SCRIPT_DIR/Cargo.toml" && -f "$SCRIPT_DIR/package.json" ]]; then
  IN_REPO=1
fi

have() { command -v "$1" >/dev/null 2>&1; }

build_from_source() {
  log "Building CiteTrack from source (this needs rustup + node)…"
  have cargo || die "cargo not found — install Rust via https://rustup.rs"
  have node || die "node not found — install Node.js 20+"
  (cd "$SCRIPT_DIR" && npm run ui:build >/dev/null)
  (cd "$SCRIPT_DIR" && cargo build --release -p cite-track-cli)
  case "$OS" in
    Darwin)
      (cd "$SCRIPT_DIR" && npx tauri build --bundles app -- --features custom-protocol)
      ;;
    Linux*)
      (cd "$SCRIPT_DIR" && cargo build --release -p cite-track-desktop --features custom-protocol || true)
      have pkg-config && pkg-config --exists gtk4 2>/dev/null && \
        (cd "$SCRIPT_DIR" && cargo build --release -p cite-track-linux-widget) || \
        warn "GTK4 dev libs missing — skipping the GTK desktop widget (menu bar + CLI still work)"
      ;;
    *) die "Source build on this OS is handled by install.ps1" ;;
  esac
}

install_release() {
  local ver="$1"
  local base="https://github.com/${REPO}/releases/download/v${ver}"
  local tmp; tmp="$(mktemp -d)"
  trap 'rm -rf "$tmp"' RETURN

  log "Downloading CiteTrack v${ver} for ${OS} ($(host_arch))…"
  case "$OS" in
    Darwin)
      local dmg="$tmp/CiteTrack_${ver}_macos.dmg"
      curl -fL --retry 3 "${base}/CiteTrack_${ver}_macos.dmg" -o "$dmg"
      # Verify against the published SHA256SUMS when available.
      if curl -fsL --retry 2 "${base}/SHA256SUMS.txt" -o "$tmp/SHA256SUMS.txt" 2>/dev/null; then
        (cd "$tmp" && grep "CiteTrack_${ver}_macos.dmg" SHA256SUMS.txt | shasum -a 256 -c - >/dev/null) \
          || die "Checksum mismatch for the macOS download — aborting"
      else
        warn "SHA256SUMS.txt not published for v${ver}; skipping checksum verification"
      fi
      log "Mounting DMG…"
      hdiutil attach "$dmg" -nobrowse -quiet -mountpoint "$tmp/mnt"
      log "Installing CiteTrack.app to /Applications…"
      rm -rf /Applications/CiteTrack.app
      cp -R "$tmp/mnt/CiteTrack.app" /Applications/
      hdiutil detach "$tmp/mnt" -quiet || true
      # Ad-hoc signed local build: clear quarantine so Gatekeeper does not block.
      xattr -r -d com.apple.quarantine /Applications/CiteTrack.app 2>/dev/null || true
      mkdir -p "$HOME/.local/bin"
      local cli_bin="/Applications/CiteTrack.app/Contents/MacOS/citetrack"
      if [[ -f "$cli_bin" ]]; then
        ln -sfn "$cli_bin" "$HOME/.local/bin/citetrack"
      fi
      ;;
    Linux*)
      local tar="citetrack-${ver}-linux-$(host_arch).tar.gz"
      curl -fL --retry 3 "${base}/${tar}" -o "$tmp/$tar"
      if curl -fsL --retry 2 "${base}/SHA256SUMS.txt" -o "$tmp/SHA256SUMS.txt" 2>/dev/null; then
        (cd "$tmp" && grep "$tar" SHA256SUMS.txt | sha256sum -c - >/dev/null) \
          || die "Checksum mismatch for the Linux download — aborting"
      fi
      tar -xzf "$tmp/$tar" -C "$tmp"
      local pkg_dir="$tmp/citetrack-${ver}-linux-$(host_arch)"
      [[ -d "$pkg_dir" ]] || pkg_dir="$(find "$tmp" -maxdepth 1 -type d -name 'citetrack-*' | head -n1)"
      log "Installing to $PREFIX (no sudo required)…"
      PREFIX="$PREFIX" "$pkg_dir/install.sh"
      ;;
    *) die "Native Windows installs use install.ps1 (or run install.sh from Git Bash)" ;;
  esac
}

launch_app() {
  log "Launching CiteTrack…"
  case "$OS" in
    Darwin) open -a /Applications/CiteTrack.app --args --background || true ;;
    Linux*) ("$PREFIX/bin/cite-track" --background >/dev/null 2>&1 &) || true ;;
  esac
}

# Install from a build that `build_from_source` just produced inside the repo.
install_local_build() {
  log "Installing local build…"
  case "$OS" in
    Darwin)
      local app_src
      app_src="$(find "$SCRIPT_DIR/target" -path "*/release/bundle/macos/*.app" -maxdepth 5 | head -n 1 || true)"
      [[ -n "$app_src" ]] || die "Tauri .app bundle not found — did the build succeed?"
      quit_running_app
      if [[ -x "$SCRIPT_DIR/scripts/build-macos-widget.sh" ]]; then
        "$SCRIPT_DIR/scripts/build-macos-widget.sh" "$app_src"
      fi
      rm -rf /Applications/CiteTrack.app
      cp -R "$app_src" /Applications/
      xattr -r -d com.apple.quarantine /Applications/CiteTrack.app 2>/dev/null || true
      mkdir -p "$HOME/.local/bin"
      [[ -f "$SCRIPT_DIR/target/release/citetrack" ]] && \
        install -m 0755 "$SCRIPT_DIR/target/release/citetrack" "$HOME/.local/bin/citetrack"
      ;;
    Linux*)
      quit_running_app
      mkdir -p "$PREFIX/bin"
      local bin
      for bin in cite-track citetrack; do
        [[ -f "$SCRIPT_DIR/target/release/$bin" ]] && \
          install -m 0755 "$SCRIPT_DIR/target/release/$bin" "$PREFIX/bin/$bin"
      done
      [[ -f "$SCRIPT_DIR/target/release/cite-track-linux-widget" ]] && \
        install -m 0755 "$SCRIPT_DIR/target/release/cite-track-linux-widget" "$PREFIX/bin/cite-track-linux-widget"
      # Desktop entry + icon (menu bar / launcher integration).
      if [[ -f "$SCRIPT_DIR/src-tauri/icons/icon.png" ]]; then
        mkdir -p "$PREFIX/share/icons/hicolor/256x256/apps" "$PREFIX/share/applications"
        install -m 0644 "$SCRIPT_DIR/src-tauri/icons/icon.png" \
          "$PREFIX/share/icons/hicolor/256x256/apps/org.citetrack.App.png"
        cat > "$PREFIX/share/applications/org.citetrack.App.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=CiteTrack
Comment=Native Academic Citation Tracker, Desktop Widget & Analytics Studio
Exec=$PREFIX/bin/cite-track --studio
Icon=$PREFIX/share/icons/hicolor/256x256/apps/org.citetrack.App.png
Terminal=false
Categories=Science;Education;Utility;
StartupWMClass=cite-track
EOF
      fi
      [[ -d "$SCRIPT_DIR/platforms/linux/gnome-extension/citetrack@citetrack.org" ]] && \
        ln -sfn "$SCRIPT_DIR/platforms/linux/gnome-extension/citetrack@citetrack.org" \
          "$PREFIX/share/gnome-shell/extensions/citetrack@citetrack.org" 2>/dev/null || true
      [[ -d "$SCRIPT_DIR/platforms/linux/kde-plasmoid/org.citetrack.plasmoid" ]] && \
        ln -sfn "$SCRIPT_DIR/platforms/linux/kde-plasmoid/org.citetrack.plasmoid" \
          "$PREFIX/share/plasma/plasmoids/org.citetrack.plasmoid" 2>/dev/null || true
      ;;
  esac
  echo "✅ Local build installed."
}

case "$MODE" in
  release)
    [[ -z "$VERSION" ]] && die "--release needs --version (or leave it off for auto)"
    install_release "$VERSION"
    ;;
  source)
    [[ "$IN_REPO" == 1 ]] || die "--from-source must run from inside the repository checkout"
    build_from_source
    install_local_build
    ;;
  auto)
    if [[ "$IN_REPO" == 1 ]] && [[ -z "$VERSION" ]]; then
      # Prefer a published release; fall back to a local build (unreleased
      # branch, fork, or offline) when GitHub has none.
      if VERSION="$(curl -fsSL --max-time 10 "https://api.github.com/repos/${REPO}/releases/latest" 2>/dev/null | grep -m1 '"tag_name":' | sed -E 's/.*"v([^"]+)".*/\1/')" && [[ -n "$VERSION" ]]; then
        install_release "$VERSION" || { warn "Release install failed; building from source"; build_from_source; install_local_build; }
      else
        log "No GitHub release found — building from source"
        build_from_source
        install_local_build
      fi
    elif [[ "$IN_REPO" == 1 ]]; then
      install_release "$VERSION" || { warn "Release v$VERSION not found; building from source"; build_from_source; install_local_build; }
    else
      VERSION="$(curl -fsSL --max-time 10 "https://api.github.com/repos/${REPO}/releases/latest" 2>/dev/null | grep -m1 '"tag_name":' | sed -E 's/.*"v([^"]+)".*/\1/')"
      [[ -n "$VERSION" ]] || die "Could not determine the latest release — pass --version vX.Y.Z"
      install_release "$VERSION"
    fi
    ;;
esac

launch_app
echo "✅ CiteTrack installed. Menu bar count appears within ~15 seconds."
echo "   Open Analytics Studio from the menu bar for settings."
