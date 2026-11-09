#!/usr/bin/env bash
set -euo pipefail

REPO="${CITETRACK_REPO:-rabimba/cite-track}"
OS="$(uname -s)"
ARCH="$(uname -m)"
TMP_DIR="$(mktemp -d)"
trap 'rm -rf "$TMP_DIR"' EXIT

echo "==> Detecting latest CiteTrack release for ${OS} (${ARCH})..."
RELEASE_JSON="$(curl -fsSL "https://api.github.com/repos/${REPO}/releases/latest")"
TAG="$(printf '%s' "$RELEASE_JSON" | grep -m1 '"tag_name":' | sed -E 's/.*"([^"]+)".*/\1/')"
VERSION="${TAG#v}"

if [[ -z "$VERSION" ]]; then
  echo "Could not determine latest GitHub Release tag from https://github.com/${REPO}/releases" >&2
  exit 1
fi

BASE_URL="https://github.com/${REPO}/releases/download/${TAG}"

case "$OS" in
  Linux*)
    if command -v dpkg >/dev/null 2>&1 && [[ "${CITETRACK_USE_DEB:-0}" == "1" ]]; then
      DEB_ARCH="amd64"
      [[ "$ARCH" == "aarch64" || "$ARCH" == "arm64" ]] && DEB_ARCH="arm64"
      DEB_FILE="$TMP_DIR/citetrack_${VERSION}_${DEB_ARCH}.deb"
      curl -fL "${BASE_URL}/citetrack_${VERSION}_${DEB_ARCH}.deb" -o "$DEB_FILE"
      sudo apt-get install -y "$DEB_FILE"
      echo "✅ Installed CiteTrack ${VERSION} system-wide via .deb!"
    else
      TAR_FILE="$TMP_DIR/citetrack.tar.gz"
      curl -fL "${BASE_URL}/citetrack-${VERSION}-linux-${ARCH}.tar.gz" -o "$TAR_FILE"
      tar -xzf "$TAR_FILE" -C "$TMP_DIR"
      "$TMP_DIR/citetrack-${VERSION}-linux-${ARCH}/install.sh"
    fi
    ;;
  Darwin*)
    TAR_FILE="$TMP_DIR/citetrack-macos.tar.gz"
    curl -fL "${BASE_URL}/citetrack-${VERSION}-macos.tar.gz" -o "$TAR_FILE"
    tar -xzf "$TAR_FILE" -C "$TMP_DIR"
    if [[ -d "$TMP_DIR/citetrack-${VERSION}-macos/CiteTrack.app" ]]; then
      cp -R "$TMP_DIR/citetrack-${VERSION}-macos/CiteTrack.app" "/Applications/"
    fi
    mkdir -p "$HOME/.local/bin"
    install -m 0755 "$TMP_DIR/citetrack-${VERSION}-macos/citetrack" "$HOME/.local/bin/citetrack"
    echo "✅ Installed CiteTrack.app to /Applications and citetrack CLI to ~/.local/bin/citetrack!"
    ;;
  *)
    WIN_ASSET="CiteTrack_${VERSION}_windows_x64-setup.exe"
    if [[ "$ARCH" == "aarch64" || "$ARCH" == "arm64" || "$ARCH" == "ARM64" ]]; then
      WIN_ASSET="CiteTrack_${VERSION}_windows_arm64-setup.exe"
    fi
    echo "On Windows 11 (${ARCH}), download ${WIN_ASSET} from https://github.com/${REPO}/releases/latest"
    exit 1
    ;;
esac
