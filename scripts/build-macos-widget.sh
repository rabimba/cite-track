#!/usr/bin/env bash
# Build the macOS WidgetKit extension (.appex) from the CiteTrackWidgets SwiftPM
# package, embed it into a built CiteTrack.app, and re-sign both bundles.
#
# Usage: ./scripts/build-macos-widget.sh [path/to/CiteTrack.app]
#   (defaults to target/release/bundle/macos/CiteTrack.app)
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
APP_PATH="${1:-$ROOT_DIR/target/release/bundle/macos/CiteTrack.app}"
PKG_DIR="$ROOT_DIR/platforms/macos/CiteTrackWidgets"
BUILD_DIR="$PKG_DIR/.build/widget-release"
APPEX_NAME="CiteTrackWidgets.appex"
APPEX_PATH="$APP_PATH/Contents/PlugIns/$APPEX_NAME"
APP_BUNDLE_ID="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' "$APP_PATH/Contents/Info.plist" 2>/dev/null || echo org.citetrack.app)"
APPEX_BUNDLE_ID="$APP_BUNDLE_ID.widgets"

ENTITLEMENTS_APP="$BUILD_DIR/app.entitlements"
ENTITLEMENTS_APPEX="$BUILD_DIR/appex.entitlements"

[[ -d "$APP_PATH" ]] || { echo "App bundle not found: $APP_PATH (build it first: npx tauri build --bundles app)" >&2; exit 1; }

SDK_VER="$(xcrun --sdk macosx --show-sdk-version 2>/dev/null || echo 14.0)"

echo "==> Building CiteTrackWidgetExtension (release)..."
swift build --package-path "$PKG_DIR" -c release --product CiteTrackWidgetExtension \
  --scratch-path "$BUILD_DIR" \
  -Xswiftc -application-extension \
  -Xlinker -e -Xlinker _NSExtensionMain \
  -Xlinker -platform_version -Xlinker macos -Xlinker 14.0 -Xlinker "$SDK_VER"

BIN="$BUILD_DIR/release/CiteTrackWidgetExtension"
[[ -f "$BIN" ]] || { echo "Extension binary not found at $BIN" >&2; exit 1; }

echo "==> Assembling $APPEX_NAME..."
rm -rf "$APPEX_PATH"
mkdir -p "$APPEX_PATH/Contents/MacOS"

plutil -create xml1 "$APPEX_PATH/Contents/Info.plist" -o "$APPEX_PATH/Contents/Info.plist"
plutil -insert CFBundleDevelopmentRegion -string "en" "$APPEX_PATH/Contents/Info.plist"
plutil -insert CFBundleInfoDictionaryVersion -string "6.0" "$APPEX_PATH/Contents/Info.plist"
plutil -insert CFBundleIdentifier -string "$APPEX_BUNDLE_ID" "$APPEX_PATH/Contents/Info.plist"
plutil -insert CFBundleName -string "CiteTrackWidgets" "$APPEX_PATH/Contents/Info.plist"
plutil -insert CFBundleDisplayName -string "CiteTrack Widgets" "$APPEX_PATH/Contents/Info.plist"
plutil -insert CFBundlePackageType -string "XPC!" "$APPEX_PATH/Contents/Info.plist"
plutil -insert CFBundleVersion -string "$(/usr/libexec/PlistBuddy -c 'Print :CFBundleVersion' "$APP_PATH/Contents/Info.plist" 2>/dev/null || echo 1)" "$APPEX_PATH/Contents/Info.plist"
plutil -insert CFBundleShortVersionString -string "$(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' "$APP_PATH/Contents/Info.plist" 2>/dev/null || echo 1.0.0)" "$APPEX_PATH/Contents/Info.plist"
plutil -insert CFBundleExecutable -string "CiteTrackWidgetExtension" "$APPEX_PATH/Contents/Info.plist"
plutil -insert CFBundleSupportedPlatforms -json '["MacOSX"]' "$APPEX_PATH/Contents/Info.plist"
plutil -insert DTPlatformName -string "macosx" "$APPEX_PATH/Contents/Info.plist"
plutil -insert DTPlatformVersion -string "$SDK_VER" "$APPEX_PATH/Contents/Info.plist"
plutil -insert DTSDKName -string "macosx$SDK_VER" "$APPEX_PATH/Contents/Info.plist"
plutil -insert LSMinimumSystemVersion -string "14.0" "$APPEX_PATH/Contents/Info.plist"
# Mark this bundle as a WidgetKit extension (NSExtension with WidgetKit kind).
plutil -insert NSExtension -json '{"NSExtensionPointIdentifier":"com.apple.widgetkit-extension"}' "$APPEX_PATH/Contents/Info.plist"

cp "$BIN" "$APPEX_PATH/Contents/MacOS/CiteTrackWidgetExtension"

echo "==> Writing widget extension entitlements..."
mkdir -p "$BUILD_DIR"
cat > "$ENTITLEMENTS_APPEX" <<'EOF'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>com.apple.security.app-sandbox</key>
    <true/>
    <key>com.apple.security.temporary-exception.files.home-relative-path.read-only</key>
    <array>
        <string>/Library/Application Support/CiteTrack/</string>
    </array>
</dict>
</plist>
EOF

echo "==> Signing (ad-hoc)..."
codesign --force --sign - --entitlements "$ENTITLEMENTS_APPEX" "$APPEX_PATH"
codesign --force --sign - "$APP_PATH"

LSREG="/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister"
if [[ -x "$LSREG" ]]; then
  if [[ "$APP_PATH" == /Applications/* ]]; then
    "$LSREG" -u "$ROOT_DIR/target/release/bundle/macos/CiteTrack.app" 2>/dev/null || true
    "$LSREG" -f "$APP_PATH" 2>/dev/null || true
    pluginkit -a "$APPEX_PATH" 2>/dev/null || true
    pluginkit -e use -i "$APPEX_BUNDLE_ID" 2>/dev/null || true
  elif [[ -d "/Applications/CiteTrack.app" ]]; then
    "$LSREG" -u "$APP_PATH" 2>/dev/null || true
    "$LSREG" -f "/Applications/CiteTrack.app" 2>/dev/null || true
  fi
fi

echo "==> Done. Widget extension embedded:"
echo "    $APPEX_PATH"
echo "Restart the app (and WidgetKit: killall chronod NotificationCenter) to pick it up."
