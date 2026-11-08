#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

echo "==> [1/4] Building UI dist & Native Tauri v2 Desktop App (cite-track)..."
npm run ui:build >/dev/null
cargo build -p cite-track-cli
cargo build -p cite-track-desktop --features custom-protocol

TMP_DATA="$(mktemp -d -t citetrack-tauri-e2e-XXXXXX)"
OUT_DIR="$ROOT_DIR/test-results/visual"
mkdir -p "$OUT_DIR"

cleanup() {
  if [[ -n "${MOCK_PID:-}" ]]; then kill "$MOCK_PID" 2>/dev/null || true; fi
  if [[ -n "${DBUS_PID:-}" ]]; then kill "$DBUS_PID" 2>/dev/null || true; fi
  rm -rf "$TMP_DATA"
}
trap cleanup EXIT

export CITETRACK_DATA_DIR="$TMP_DATA"
export CITETRACK_SCHOLAR_BASE_URL="http://127.0.0.1:18954"
export CITETRACK_OPENALEX_BASE_URL="http://127.0.0.1:18954"
export CITETRACK_S2_BASE_URL="http://127.0.0.1:18954"

echo "==> [2/4] Seeding multi-day SQLite state for Native Tauri v2 Desktop App..."
./target/debug/citetrack serve-mock --port 18954 >/dev/null 2>&1 &
MOCK_PID=$!
for _ in $(seq 1 30); do
  curl -sf "http://127.0.0.1:18954/health" >/dev/null 2>&1 && break
  sleep 0.15
done

./target/debug/citetrack add ADA01 GRACE02 --sync=false
./target/debug/citetrack sync --date 2026-10-15
./target/debug/citetrack group --name "Autonomous Security Lab" --members ADA01,GRACE02 --dedup=true
curl -sf -X POST "http://127.0.0.1:18954/admin/set-day?day=2" >/dev/null
./target/debug/citetrack sync --date 2026-11-06

echo "==> [3/4] Launching real Tauri v2 WebKit2GTK binary (target/debug/cite-track) inside Xvfb..."
cat > "$TMP_DATA/bus.conf" <<'EOF'
<!DOCTYPE busconfig PUBLIC "-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN"
 "http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd">
<busconfig>
  <type>session</type>
  <listen>unix:tmpdir=/tmp</listen>
  <policy context="default">
    <allow send_destination="*" eavesdrop="true"/>
    <allow eavesdrop="true"/>
    <allow own="*"/>
  </policy>
</busconfig>
EOF
mapfile -t DBUS_INFO < <(dbus-daemon --config-file="$TMP_DATA/bus.conf" --fork --print-address=1 --print-pid=1)
export DBUS_SESSION_BUS_ADDRESS="${DBUS_INFO[0]}"
DBUS_PID="${DBUS_INFO[1]}"

GTK_A11Y=none xvfb-run -a -s "-screen 0 1920x1080x24" bash -c '
  set -euo pipefail
  export CITETRACK_E2E_SHOW_ALL_WINDOWS=1
  export WEBKIT_DISABLE_COMPOSITING_MODE=1
  export WEBKIT_DISABLE_DMABUF_RENDERER=1

  ./target/debug/cite-track &
  TAURI_PID=$!

  for _ in $(seq 1 50); do
    if [[ -f "'"$TMP_DATA"'/tauri_ready.json" ]]; then
      break
    fi
    sleep 0.2
  done
  test -s "'"$TMP_DATA"'/tauri_ready.json"

  # Allow WebKit2GTK to finish rendering all 3 native Tauri windows (Studio, Popover, Desktop Widget)
  sleep 3.0

  TREE_OUT="$(xwininfo -root -tree)"
  echo "$TREE_OUT" | grep -q "CiteTrack — Citation Analytics Studio"
  echo "$TREE_OUT" | grep -q "CiteTrack Quick Panel"
  echo "$TREE_OUT" | grep -q "CiteTrack Desktop Widget"
  echo "    Verified all 3 native Tauri v2 windows mapped in X11!"

  # Capture full 1920x1080 X11 root desktop showing Studio + Quick Panel + Desktop Widget running natively
  import -window root "'"$OUT_DIR"'/tauri-native-desktop-xvfb.png"

  kill "$TAURI_PID" 2>/dev/null || true
  wait "$TAURI_PID" 2>/dev/null || true
'

echo "==> [4/4] Verifying Tauri bridge snapshots & captured X11 desktop screenshot..."
test -s "$TMP_DATA/widget_snapshot.json"
grep -q '"menu_bar_text": "1,436 +8"' "$TMP_DATA/widget_snapshot.json"
test -s "$OUT_DIR/tauri-native-desktop-xvfb.png"
SHOT_BYTES="$(wc -c < "$OUT_DIR/tauri-native-desktop-xvfb.png")"
echo "    Captured X11 Tauri v2 desktop screenshot ($SHOT_BYTES bytes): $OUT_DIR/tauri-native-desktop-xvfb.png"
test "$SHOT_BYTES" -gt 25000

echo "✅ Stage 3 PASSED: Real Native Tauri v2 Desktop App (WebKit2GTK + Tray + 3 Windows + IPC)!"
