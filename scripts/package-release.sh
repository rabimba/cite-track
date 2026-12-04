#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

VERSION=""
WITH_WINDOWS_CROSS=0
WITH_WINDOWS_ARM64=0
TARGET_OVERRIDE=""

while [[ $# -gt 0 ]]; do
  case "$1" in
    --version)
      VERSION="$2"
      shift 2
      ;;
    --with-windows-cross)
      WITH_WINDOWS_CROSS=1
      shift
      ;;
    --with-windows-arm64)
      WITH_WINDOWS_ARM64=1
      shift
      ;;
    --target)
      TARGET_OVERRIDE="$2"
      shift 2
      ;;
    *)
      echo "Unknown option: $1" >&2
      echo "Usage: $0 [--version X.Y.Z] [--with-windows-cross] [--with-windows-arm64] [--target TRIPLE]" >&2
      exit 1
      ;;
  esac
done

if [[ -z "$VERSION" ]]; then
  VERSION="$(grep -m1 '^version = ' Cargo.toml | sed -E 's/version = "([^"]+)"/\1/')"
fi
VERSION="${VERSION#v}"

OUT_DIR="$ROOT_DIR/dist/releases"
STAGE_ROOT="$ROOT_DIR/dist/staging"
rm -rf "$STAGE_ROOT"
mkdir -p "$OUT_DIR" "$STAGE_ROOT"

HOST_OS="$(uname -s)"
HOST_ARCH="$(uname -m)"

echo "==> Packaging CiteTrack v${VERSION} on ${HOST_OS} (${HOST_ARCH})..."
npm run ui:build

package_linux() {
  echo "==> Building optimized Linux release binaries..."
  cargo build --release -p cite-track-cli -p cite-track-linux-widget
  cargo build --release -p cite-track-desktop --features custom-protocol

  local deb_arch="amd64"
  case "$HOST_ARCH" in
    x86_64|amd64) deb_arch="amd64" ;;
    aarch64|arm64) deb_arch="arm64" ;;
    *) deb_arch="$HOST_ARCH" ;;
  esac

  # 1. Unified Debian / Ubuntu .deb Installer
  if command -v dpkg-deb >/dev/null 2>&1; then
    echo "==> Building Debian/Ubuntu installer: citetrack_${VERSION}_${deb_arch}.deb..."
    local deb_root="$STAGE_ROOT/deb/citetrack_${VERSION}_${deb_arch}"
    mkdir -p \
      "$deb_root/DEBIAN" \
      "$deb_root/usr/bin" \
      "$deb_root/usr/share/applications" \
      "$deb_root/usr/share/icons/hicolor/32x32/apps" \
      "$deb_root/usr/share/icons/hicolor/128x128/apps" \
      "$deb_root/usr/share/icons/hicolor/256x256/apps" \
      "$deb_root/usr/share/gnome-shell/extensions/citetrack@citetrack.org" \
      "$deb_root/usr/share/plasma/plasmoids/org.citetrack.plasmoid"

    install -m 0755 target/release/cite-track "$deb_root/usr/bin/cite-track"
    install -m 0755 target/release/cite-track-linux-widget "$deb_root/usr/bin/cite-track-linux-widget"
    install -m 0755 target/release/citetrack "$deb_root/usr/bin/citetrack"

    if command -v strip >/dev/null 2>&1; then
      strip "$deb_root/usr/bin/cite-track" "$deb_root/usr/bin/cite-track-linux-widget" "$deb_root/usr/bin/citetrack" || true
    fi

    install -m 0644 src-tauri/icons/32x32.png "$deb_root/usr/share/icons/hicolor/32x32/apps/org.citetrack.App.png"
    install -m 0644 src-tauri/icons/128x128.png "$deb_root/usr/share/icons/hicolor/128x128/apps/org.citetrack.App.png"
    install -m 0644 src-tauri/icons/icon.png "$deb_root/usr/share/icons/hicolor/256x256/apps/org.citetrack.App.png"

    cp -r platforms/linux/gnome-extension/citetrack@citetrack.org/* \
      "$deb_root/usr/share/gnome-shell/extensions/citetrack@citetrack.org/"
    cp -r platforms/linux/kde-plasmoid/org.citetrack.plasmoid/* \
      "$deb_root/usr/share/plasma/plasmoids/org.citetrack.plasmoid/"

    cat > "$deb_root/usr/share/applications/org.citetrack.App.desktop" <<'EOF'
[Desktop Entry]
Type=Application
Name=CiteTrack
Comment=Academic Citation Tracker, Menu Bar Companion & Analytics Studio
Exec=/usr/bin/cite-track --studio
Icon=org.citetrack.App
Terminal=false
Categories=Science;Education;Utility;
StartupWMClass=cite-track
EOF

    cat > "$deb_root/usr/share/applications/org.citetrack.Widget.desktop" <<'EOF'
[Desktop Entry]
Type=Application
Name=CiteTrack Desktop Widget
Comment=Minimal Click-to-Cycle Desktop Citation Widget
Exec=/usr/bin/cite-track-linux-widget --preset compact
Icon=org.citetrack.App
Terminal=false
Categories=Science;Education;Utility;
EOF

    local installed_kb
    installed_kb="$(du -sk "$deb_root/usr" | awk '{print $1}')"

    cat > "$deb_root/DEBIAN/control" <<EOF
Package: citetrack
Version: ${VERSION}
Section: science
Priority: optional
Architecture: ${deb_arch}
Installed-Size: ${installed_kb}
Maintainer: CiteTrack Maintainers <maintainers@citetrack.org>
Homepage: https://github.com/rabimba/cite-track
Depends: libc6, libgtk-4-1, libadwaita-1-0, libwebkit2gtk-4.1-0, libayatana-appindicator3-1 | libappindicator3-1
Description: Native academic citation tracker, desktop widget, and analytics studio
 CiteTrack tracks Google Scholar citations locally in SQLite with a minimal
 OS-native menu bar counter, click-to-cycle desktop widget, GNOME & KDE
 panel extensions, and OpenAlex + Semantic Scholar citation intelligence.
EOF

    cat > "$deb_root/DEBIAN/postinst" <<'EOF'
#!/bin/sh
set -e
if command -v update-desktop-database >/dev/null 2>&1; then
  update-desktop-database -q /usr/share/applications || true
fi
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
  gtk-update-icon-cache -q -t -f /usr/share/icons/hicolor || true
fi
exit 0
EOF
    chmod 0755 "$deb_root/DEBIAN/postinst"

    dpkg-deb --build --root-owner-group "$deb_root" "$OUT_DIR/citetrack_${VERSION}_${deb_arch}.deb"
  fi

  # 2. Portable Universal Linux Tarball (works on Fedora, Arch, openSUSE, Ubuntu without sudo)
  echo "==> Building portable Linux bundle: citetrack-${VERSION}-linux-${HOST_ARCH}.tar.gz..."
  local tar_dir_name="citetrack-${VERSION}-linux-${HOST_ARCH}"
  local tar_root="$STAGE_ROOT/$tar_dir_name"
  mkdir -p \
    "$tar_root/bin" \
    "$tar_root/share/icons" \
    "$tar_root/share/gnome-extension/citetrack@citetrack.org" \
    "$tar_root/share/kde-plasmoid/org.citetrack.plasmoid"

  install -m 0755 target/release/cite-track "$tar_root/bin/cite-track"
  install -m 0755 target/release/cite-track-linux-widget "$tar_root/bin/cite-track-linux-widget"
  install -m 0755 target/release/citetrack "$tar_root/bin/citetrack"
  if command -v strip >/dev/null 2>&1; then
    strip "$tar_root/bin/cite-track" "$tar_root/bin/cite-track-linux-widget" "$tar_root/bin/citetrack" || true
  fi
  install -m 0644 src-tauri/icons/icon.png "$tar_root/share/icons/org.citetrack.App.png"
  cp -r platforms/linux/gnome-extension/citetrack@citetrack.org/* \
    "$tar_root/share/gnome-extension/citetrack@citetrack.org/"
  cp -r platforms/linux/kde-plasmoid/org.citetrack.plasmoid/* \
    "$tar_root/share/kde-plasmoid/org.citetrack.plasmoid/"
  install -m 0644 README.md "$tar_root/README.md"

  cat > "$tar_root/install.sh" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PREFIX="${PREFIX:-$HOME/.local}"

# Replace (rather than merge into) the extension/plasmoid directories so files
# removed or renamed in a newer release cannot linger and break the panel
# integration after an upgrade.
rm -rf "$PREFIX/share/gnome-shell/extensions/citetrack@citetrack.org" \
       "$PREFIX/share/plasma/plasmoids/org.citetrack.plasmoid"

mkdir -p "$PREFIX/bin" \
  "$PREFIX/share/icons/hicolor/256x256/apps" \
  "$PREFIX/share/applications" \
  "$PREFIX/share/gnome-shell/extensions/citetrack@citetrack.org" \
  "$PREFIX/share/plasma/plasmoids/org.citetrack.plasmoid"

install -m 0755 "$HERE/bin/cite-track" "$PREFIX/bin/cite-track"
install -m 0755 "$HERE/bin/cite-track-linux-widget" "$PREFIX/bin/cite-track-linux-widget"
install -m 0755 "$HERE/bin/citetrack" "$PREFIX/bin/citetrack"
install -m 0644 "$HERE/share/icons/org.citetrack.App.png" "$PREFIX/share/icons/hicolor/256x256/apps/org.citetrack.App.png"

cp -r "$HERE/share/gnome-extension/citetrack@citetrack.org/"* \
  "$PREFIX/share/gnome-shell/extensions/citetrack@citetrack.org/"
cp -r "$HERE/share/kde-plasmoid/org.citetrack.plasmoid/"* \
  "$PREFIX/share/plasma/plasmoids/org.citetrack.plasmoid/"

cat > "$PREFIX/share/applications/org.citetrack.App.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=CiteTrack
Comment=Academic Citation Tracker, Menu Bar Companion & Analytics Studio
Exec=$PREFIX/bin/cite-track --studio
Icon=$PREFIX/share/icons/hicolor/256x256/apps/org.citetrack.App.png
Terminal=false
Categories=Science;Education;Utility;
StartupWMClass=cite-track
DESKTOP

cat > "$PREFIX/share/applications/org.citetrack.Widget.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=CiteTrack Desktop Widget
Comment=Minimal Click-to-Cycle Desktop Citation Widget
Exec=$PREFIX/bin/cite-track-linux-widget --preset compact
Icon=$PREFIX/share/icons/hicolor/256x256/apps/org.citetrack.App.png
Terminal=false
Categories=Science;Education;Utility;
DESKTOP

echo "✅ CiteTrack installed to $PREFIX/bin/{cite-track,cite-track-linux-widget,citetrack}"
echo "   Launch Studio:  $PREFIX/bin/cite-track --studio"
echo "   Menu Bar mode:  $PREFIX/bin/cite-track --background &"
echo "   Desktop Widget: $PREFIX/bin/cite-track-linux-widget --preset compact &"
EOF
  chmod 0755 "$tar_root/install.sh"

  cat > "$tar_root/uninstall.sh" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail
PREFIX="${PREFIX:-$HOME/.local}"
rm -f "$PREFIX/bin/cite-track" "$PREFIX/bin/cite-track-linux-widget" "$PREFIX/bin/citetrack"
rm -f "$PREFIX/share/applications/org.citetrack.App.desktop" "$PREFIX/share/applications/org.citetrack.Widget.desktop"
rm -f "$PREFIX/share/icons/hicolor/256x256/apps/org.citetrack.App.png"
rm -rf "$PREFIX/share/gnome-shell/extensions/citetrack@citetrack.org"
rm -rf "$PREFIX/share/plasma/plasmoids/org.citetrack.plasmoid"
echo "✅ Removed CiteTrack binaries and desktop integrations from $PREFIX (your local SQLite data in ~/.local/share/CiteTrack was preserved)."
EOF
  chmod 0755 "$tar_root/uninstall.sh"

  tar -C "$STAGE_ROOT" -czf "$OUT_DIR/${tar_dir_name}.tar.gz" "$tar_dir_name"

  # 3. Standalone GNOME Shell Extension Bundle (.zip for `gnome-extensions install`)
  if command -v zip >/dev/null 2>&1; then
    echo "==> Building GNOME Shell Extension package: citetrack@citetrack.org.shell-extension.zip..."
    (
      cd "$ROOT_DIR/platforms/linux/gnome-extension/citetrack@citetrack.org"
      rm -f "$OUT_DIR/citetrack@citetrack.org.shell-extension.zip"
      zip -q -r "$OUT_DIR/citetrack@citetrack.org.shell-extension.zip" extension.js metadata.json stylesheet.css
    )
  fi
}

package_macos() {
  echo "==> Building macOS release CLI & Tauri .app/.dmg bundle..."
  local tauri_target_args=()
  if rustup target list --installed | grep -q "aarch64-apple-darwin" && \
     rustup target list --installed | grep -q "x86_64-apple-darwin"; then
    tauri_target_args=(--target universal-apple-darwin)
    cargo build --release --target aarch64-apple-darwin -p cite-track-cli
    cargo build --release --target x86_64-apple-darwin -p cite-track-cli
    mkdir -p "$STAGE_ROOT/macos-bin"
    lipo -create \
      target/aarch64-apple-darwin/release/citetrack \
      target/x86_64-apple-darwin/release/citetrack \
      -output "$STAGE_ROOT/macos-bin/citetrack"
  else
    cargo build --release -p cite-track-cli
    mkdir -p "$STAGE_ROOT/macos-bin"
    cp target/release/citetrack "$STAGE_ROOT/macos-bin/citetrack"
  fi

  local tauri_build_args=(--bundles app)
  # Build only the .app first: the WidgetKit extension must be embedded (and
  # both re-signed) BEFORE the .dmg is produced, otherwise the shipped DMG
  # installs an app whose widgets are missing.
  # `${tauri_target_args[@]+"..."}" guards empty-array expansion under
  # `set -u` on macOS's stock bash 3.2.
  npx tauri build ${tauri_target_args[@]+"${tauri_target_args[@]}"} "${tauri_build_args[@]}" -- --features custom-protocol

  local app_src
  app_src="$(find target -path "*/release/bundle/macos/*.app" -maxdepth 5 | head -n 1 || true)"
  if [[ -n "$app_src" ]]; then
    # Bundle the CLI inside CiteTrack.app/Contents/MacOS so DMG installs via
    # install.sh can symlink ~/.local/bin/citetrack directly into the app bundle.
    install -m 0755 "$STAGE_ROOT/macos-bin/citetrack" "$app_src/Contents/MacOS/citetrack"
    if [[ -x "$ROOT_DIR/scripts/build-macos-widget.sh" ]]; then
      "$ROOT_DIR/scripts/build-macos-widget.sh" "$app_src"
    else
      codesign --force --sign - "$app_src"
    fi
  fi

  if [[ -n "$app_src" ]]; then
    # Produce the DMG from the already-extended, already-signed .app.
    local dmg_stage="$STAGE_ROOT/dmg-stage"
    rm -rf "$dmg_stage"
    mkdir -p "$dmg_stage"
    cp -R "$app_src" "$dmg_stage/"
    hdiutil create -volname "CiteTrack" -srcfolder "$dmg_stage" -ov -format UDZO \
      "$OUT_DIR/CiteTrack_${VERSION}_macos.dmg" >/dev/null
    rm -rf "$dmg_stage"
  fi

  local mac_pkg_name="citetrack-${VERSION}-macos"
  mkdir -p "$STAGE_ROOT/$mac_pkg_name"
  if [[ -n "$app_src" ]]; then
    cp -R "$app_src" "$STAGE_ROOT/$mac_pkg_name/"
  fi
  install -m 0755 "$STAGE_ROOT/macos-bin/citetrack" "$STAGE_ROOT/$mac_pkg_name/citetrack"

  cat > "$STAGE_ROOT/$mac_pkg_name/uninstall.sh" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail
if command -v osascript >/dev/null 2>&1; then
  osascript -e 'tell application "CiteTrack" to quit' >/dev/null 2>&1 || true
fi
rm -rf "/Applications/CiteTrack.app"
rm -f "$HOME/.local/bin/citetrack"
echo "✅ Removed CiteTrack.app and the citetrack CLI (local SQLite data in ~/Library/Application Support/CiteTrack was preserved)."
EOF
  chmod 0755 "$STAGE_ROOT/$mac_pkg_name/uninstall.sh"

  tar -C "$STAGE_ROOT" -czf "$OUT_DIR/${mac_pkg_name}.tar.gz" "$mac_pkg_name"
}

write_windows_install_ps1() {
  local out_file="$1"
  cat > "$out_file" <<'EOF'
$ErrorActionPreference = "Stop"
$Running = Get-Process -Name "cite-track", "citetrack" -ErrorAction SilentlyContinue
if ($Running) {
    $Running | Stop-Process -Force -ErrorAction SilentlyContinue
    $Running | Wait-Process -Timeout 5 -ErrorAction SilentlyContinue
    Start-Sleep -Milliseconds 400
}
$Dest = Join-Path $env:LOCALAPPDATA "Programs\CiteTrack"
New-Item -ItemType Directory -Force -Path $Dest | Out-Null
foreach ($Bin in @("cite-track.exe", "citetrack.exe")) {
    $Src = Join-Path $PSScriptRoot $Bin
    if (Test-Path $Src) {
        Copy-Item -Force $Src (Join-Path $Dest $Bin)
    }
}
$UiSrc = Join-Path $PSScriptRoot "ui"
if (Test-Path $UiSrc) {
    $UiDest = Join-Path $Dest "ui"
    Remove-Item -Recurse -Force -ErrorAction SilentlyContinue $UiDest
    Copy-Item -Recurse -Force $UiSrc $UiDest
}
$UserPath = [Environment]::GetEnvironmentVariable("Path", "User")
$PathEntries = ($UserPath -split ";") | Where-Object { $_ -ne "" }
if ($PathEntries -notcontains $Dest) {
    $NewPath = (($PathEntries + $Dest) -join ";")
    [Environment]::SetEnvironmentVariable("Path", $NewPath, "User")
}
$DesktopExe = Join-Path $Dest "cite-track.exe"
if (Test-Path $DesktopExe) {
    $StartMenuDir = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs"
    if (Test-Path $StartMenuDir) {
        $WshShell = New-Object -ComObject WScript.Shell
        $Shortcut = $WshShell.CreateShortcut((Join-Path $StartMenuDir "CiteTrack.lnk"))
        $Shortcut.TargetPath = $DesktopExe
        $Shortcut.WorkingDirectory = $Dest
        $Shortcut.Description = "CiteTrack - Academic Citation Tracker and Desktop Widget"
        $Shortcut.Save()
    }
}
Write-Host "Installed CiteTrack to $Dest (Start Menu shortcut created; run 'cite-track.exe' or 'citetrack.exe serve-studio')"
EOF
}

write_windows_uninstall_ps1() {
  local out_file="$1"
  cat > "$out_file" <<'EOF'
$ErrorActionPreference = "Stop"
$Running = Get-Process -Name "cite-track", "citetrack" -ErrorAction SilentlyContinue
if ($Running) {
    $Running | Stop-Process -Force -ErrorAction SilentlyContinue
    $Running | Wait-Process -Timeout 5 -ErrorAction SilentlyContinue
    Start-Sleep -Milliseconds 400
}
$Dest = Join-Path $env:LOCALAPPDATA "Programs\CiteTrack"
Remove-Item -Recurse -Force -ErrorAction SilentlyContinue $Dest
$StartMenuShortcut = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs\CiteTrack.lnk"
Remove-Item -Force -ErrorAction SilentlyContinue $StartMenuShortcut
$UserPath = [Environment]::GetEnvironmentVariable("Path", "User")
if ($UserPath) {
    $DestEscaped = [regex]::Escape($Dest)
    $NewPath = (($UserPath -split ";") | Where-Object { $_ -and ($_ -notmatch "^${DestEscaped}$") }) -join ";"
    [Environment]::SetEnvironmentVariable("Path", $NewPath, "User")
}
Write-Host "Removed CiteTrack from $Dest (local data in %LOCALAPPDATA%\CiteTrack was preserved)."
EOF
}

package_windows_target() {
  local win_target="$1"
  local win_arch_short="x64"
  local win_arch_long="x86_64"
  case "$win_target" in
    aarch64-pc-windows-msvc)
      win_arch_short="arm64"
      win_arch_long="arm64"
      ;;
    x86_64-pc-windows-msvc)
      win_arch_short="x64"
      win_arch_long="x86_64"
      ;;
    *)
      echo "Unsupported Windows target triple: $win_target" >&2
      exit 1
      ;;
  esac

  echo "==> Building Windows 11 (${win_target}) release CLI & NSIS installer..."
  rustup target add "$win_target" >/dev/null 2>&1 || true
  cargo build --release --target "$win_target" -p cite-track-cli

  local tauri_bundles="nsis"
  if [[ "$win_arch_short" == "x64" ]] && { command -v candle.exe >/dev/null 2>&1 || command -v candle >/dev/null 2>&1; }; then
    tauri_bundles="nsis,msi"
  fi
  npx tauri build --target "$win_target" --bundles "$tauri_bundles" -- --features custom-protocol

  local bundle_root="target/${win_target}/release/bundle"
  local nsis_src
  nsis_src="$(find "$bundle_root/nsis" -name "*-setup.exe" 2>/dev/null | head -n 1 || true)"
  if [[ -n "$nsis_src" ]]; then
    cp "$nsis_src" "$OUT_DIR/CiteTrack_${VERSION}_windows_${win_arch_short}-setup.exe"
  fi

  local msi_src
  msi_src="$(find "$bundle_root/msi" -name "*.msi" 2>/dev/null | head -n 1 || true)"
  if [[ -n "$msi_src" ]]; then
    cp "$msi_src" "$OUT_DIR/CiteTrack_${VERSION}_windows_${win_arch_short}.msi"
  fi

  local win_zip_name="citetrack-${VERSION}-windows-${win_arch_long}"
  local win_zip_dir="$STAGE_ROOT/$win_zip_name"
  mkdir -p "$win_zip_dir"
  cp "target/${win_target}/release/cite-track.exe" "$win_zip_dir/cite-track.exe"
  cp "target/${win_target}/release/citetrack.exe" "$win_zip_dir/citetrack.exe"
  if [[ -d "ui/dist" ]]; then
    cp -R "ui/dist" "$win_zip_dir/ui"
  fi
  cp README.md "$win_zip_dir/README.md"
  write_windows_install_ps1 "$win_zip_dir/install.ps1"
  write_windows_uninstall_ps1 "$win_zip_dir/uninstall.ps1"
  if command -v 7z >/dev/null 2>&1; then
    (cd "$STAGE_ROOT" && 7z a -tzip "$OUT_DIR/${win_zip_name}.zip" "$win_zip_name" >/dev/null)
  elif command -v zip >/dev/null 2>&1; then
    (cd "$STAGE_ROOT" && zip -q -r "$OUT_DIR/${win_zip_name}.zip" "$win_zip_name")
  elif command -v powershell.exe >/dev/null 2>&1; then
    powershell.exe -NoProfile -Command "Compress-Archive -Force -Path '$win_zip_dir' -DestinationPath '$OUT_DIR/${win_zip_name}.zip'"
  fi
}

package_windows_native() {
  local default_win_target="x86_64-pc-windows-msvc"
  case "$HOST_ARCH" in
    aarch64|arm64|ARM64) default_win_target="aarch64-pc-windows-msvc" ;;
  esac
  if [[ -n "$TARGET_OVERRIDE" ]]; then
    package_windows_target "$TARGET_OVERRIDE"
    return
  fi
  package_windows_target "$default_win_target"
  if [[ "$WITH_WINDOWS_ARM64" -eq 1 && "$default_win_target" != "aarch64-pc-windows-msvc" ]]; then
    package_windows_target "aarch64-pc-windows-msvc"
  fi
}

package_windows_cross_from_linux() {
  echo "==> Cross-compiling Windows x86_64 & ARM64 release CLI bundles via Docker..."
  docker build -t citetrack-win-cross -f docker/Dockerfile.windows-cross .
  for pair in "x86_64-pc-windows-msvc:x86_64" "aarch64-pc-windows-msvc:arm64"; do
    local win_target="${pair%%:*}"
    local win_arch="${pair##*:}"
    docker run --rm \
      -v "$ROOT_DIR":/workspace \
      -v citetrack-cargo-reg:/usr/local/cargo/registry \
      -v citetrack-xwin-cache:/root/.cache/cargo-xwin \
      citetrack-win-cross \
      cargo xwin build --release --target "$win_target" -p cite-track-cli

    local win_dir="citetrack-${VERSION}-windows-${win_arch}-cli"
    mkdir -p "$STAGE_ROOT/$win_dir"
    cp "target/${win_target}/release/citetrack.exe" "$STAGE_ROOT/$win_dir/citetrack.exe"
    cp README.md "$STAGE_ROOT/$win_dir/README.md"
    write_windows_install_ps1 "$STAGE_ROOT/$win_dir/install.ps1"
    write_windows_uninstall_ps1 "$STAGE_ROOT/$win_dir/uninstall.ps1"
    (cd "$STAGE_ROOT" && zip -q -r "$OUT_DIR/${win_dir}.zip" "$win_dir")
  done
}

case "$HOST_OS" in
  Linux*)
    package_linux
    if [[ "$WITH_WINDOWS_CROSS" -eq 1 ]]; then
      package_windows_cross_from_linux
    fi
    ;;
  Darwin*)
    package_macos
    ;;
  MINGW*|MSYS*|CYGWIN*)
    package_windows_native
    ;;
  *)
    echo "Unsupported host OS: $HOST_OS" >&2
    exit 1
    ;;
esac

# Generate SHA-256 Checksums
(
  cd "$OUT_DIR"
  rm -f SHA256SUMS.txt
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum * > SHA256SUMS.txt
  elif command -v shasum >/dev/null 2>&1; then
    shasum -a 256 * > SHA256SUMS.txt
  fi
)

rm -rf "$STAGE_ROOT"

echo ""
echo "✅ Redistributable packages ready in $OUT_DIR:"
ls -lh "$OUT_DIR"
