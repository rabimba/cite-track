#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

echo "==> [1/6] Building native Linux CLI & pure GTK4/Cairo Desktop Widget..."
cargo build -p cite-track-cli -p cite-track-linux-widget

TMP_DATA="$(mktemp -d -t citetrack-linux-e2e-XXXXXX)"
OUT_DIR="$ROOT_DIR/test-results/visual"
mkdir -p "$OUT_DIR"

cleanup() {
  if [[ -n "${MOCK_PID:-}" ]]; then kill "$MOCK_PID" 2>/dev/null || true; fi
  if [[ -n "${DBUS_PID:-}" ]]; then kill "$DBUS_PID" 2>/dev/null || true; fi
  rm -rf "$TMP_DATA"
}
trap cleanup EXIT

export CITETRACK_DATA_DIR="$TMP_DATA"
export CITETRACK_SCHOLAR_BASE_URL="http://127.0.0.1:18952"
export CITETRACK_OPENALEX_BASE_URL="http://127.0.0.1:18952"
export CITETRACK_S2_BASE_URL="http://127.0.0.1:18952"

echo "==> [2/6] Starting deterministic Mock Scholar/OpenAlex/S2 server & seeding Day 1 baseline..."
./target/debug/citetrack serve-mock --port 18952 >/dev/null 2>&1 &
MOCK_PID=$!
for _ in $(seq 1 30); do
  curl -sf "http://127.0.0.1:18952/health" >/dev/null 2>&1 && break
  sleep 0.15
done

./target/debug/citetrack add ADA01 GRACE02 --sync=false
./target/debug/citetrack sync --date 2026-10-15

echo "==> [3/6] Launching GTK4 + Cairo Widget in Xvfb, verifying X11 _NET_WM_STATE atoms & GNOME gjs D-Bus signals..."
cat > "$TMP_DATA/gnome_dbus_e2e.js" <<'EOF'
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';

const loop = new GLib.MainLoop(null, false);
let receivedSignalJson = null;

const subId = Gio.DBus.session.signal_subscribe(
  'org.citetrack.Daemon',
  'org.citetrack.Daemon',
  'SummaryChanged',
  '/org/citetrack/Daemon',
  null,
  Gio.DBusSignalFlags.NONE,
  (_conn, _sender, _path, _iface, _signal, params) => {
    receivedSignalJson = params.get_child_value(0).get_string()[0];
    loop.quit();
  }
);

// Trigger SyncNow over D-Bus (exact method used by GNOME 46 Shell Extension & KDE Plasmoid)
Gio.DBus.session.call(
  'org.citetrack.Daemon',
  '/org/citetrack/Daemon',
  'org.citetrack.Daemon',
  'SyncNow',
  null,
  new GLib.VariantType('(b)'),
  Gio.DBusCallFlags.NONE,
  15000,
  null,
  (conn, res) => {
    conn.call_finish(res);
  }
);

GLib.timeout_add_seconds(GLib.PRIORITY_DEFAULT, 12, () => {
  print('TIMEOUT waiting for SummaryChanged signal');
  loop.quit();
  return GLib.SOURCE_REMOVE;
});

loop.run();
Gio.DBus.session.signal_unsubscribe(subId);

if (!receivedSignalJson) {
  throw new Error('Did not receive SummaryChanged D-Bus signal from org.citetrack.Daemon');
}
const parsed = JSON.parse(receivedSignalJson);
if (parsed.menu_bar_text !== '1,436 +8' || parsed.h_index !== 19) {
  throw new Error(`Unexpected SummaryChanged payload: ${receivedSignalJson}`);
}
print(`GJS_SIGNAL_OK:${parsed.menu_bar_text}:h${parsed.h_index}`);
EOF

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
  ./target/debug/cite-track-linux-widget --preset compact --theme dark --locked &
  WIDGET_PID=$!

  # Wait for D-Bus service & X11 window realization
  for _ in $(seq 1 40); do
    if gdbus call --session --dest org.citetrack.Daemon --object-path /org/citetrack/Daemon --method org.citetrack.Daemon.GetMenuBarText >/dev/null 2>&1; then
      break
    fi
    sleep 0.15
  done
  for _ in $(seq 1 40); do
    if xwininfo -root -tree | grep -q "CiteTrack Desktop Widget"; then
      break
    fi
    sleep 0.1
  done

  DBUS_DAY1="$(gdbus call --session \
    --dest org.citetrack.Daemon \
    --object-path /org/citetrack/Daemon \
    --method org.citetrack.Daemon.GetMenuBarText)"
  echo "    D-Bus Day 1 GetMenuBarText -> $DBUS_DAY1"
  echo "$DBUS_DAY1" | grep -q "1,428"

  # Inspect X11 Window Manager Desktop-Pinning Atoms via xwininfo + xprop
  sleep 0.25
  WIN_HEX="$(xwininfo -root -tree | grep "CiteTrack Desktop Widget" | head -n1 | awk "{print \$1}")"
  echo "    Found GTK4 Desktop Widget XID: $WIN_HEX"
  XPROP_OUT="$(xprop -id "$WIN_HEX")"
  echo "$XPROP_OUT" | grep -q "_NET_WM_STATE_BELOW"
  echo "$XPROP_OUT" | grep -q "_NET_WM_STATE_STICKY"
  echo "$XPROP_OUT" | grep -q "_NET_WM_STATE_SKIP_TASKBAR"
  echo "$XPROP_OUT" | grep -q "_NET_WM_STATE_SKIP_PAGER"
  echo "$XPROP_OUT" | grep -q "_NET_WM_WINDOW_TYPE_UTILITY"
  echo "    Verified X11 _NET_WM_STATE_{BELOW,STICKY,SKIP_TASKBAR,SKIP_PAGER} + UTILITY atoms!"

  # Advance Mock Scholar Server to Day 2 and run GNOME 46 GJS D-Bus client to verify SyncNow + SummaryChanged signal!
  curl -sf -X POST "http://127.0.0.1:18952/admin/set-day?day=2" >/dev/null
  GJS_OUT="$(gjs -m "'"$TMP_DATA"'/gnome_dbus_e2e.js")"
  echo "    GNOME GJS D-Bus Signal Client -> $GJS_OUT"
  echo "$GJS_OUT" | grep -q "GJS_SIGNAL_OK:1,436 +8:h19"

  kill "$WIDGET_PID" 2>/dev/null || true
  wait "$WIDGET_PID" 2>/dev/null || true

  # Render pixel-accurate GTK4 + Cairo native widget visual snapshots (Dark, Light, Micro Pill, Lab Card)
  ./target/debug/cite-track-linux-widget --enable-dbus=false --preset compact --theme dark \
    --screenshot-out "'"$OUT_DIR"'/gtk4-native-widget-compact-dark.png"
  ./target/debug/cite-track-linux-widget --enable-dbus=false --preset compact --theme light \
    --screenshot-out "'"$OUT_DIR"'/gtk4-native-widget-compact-light.png"
  ./target/debug/cite-track-linux-widget --enable-dbus=false --preset micro --theme dark \
    --screenshot-out "'"$OUT_DIR"'/gtk4-native-widget-micro-dark.png"
  ./target/debug/cite-track-linux-widget --enable-dbus=false --preset lab --theme dark \
    --screenshot-out "'"$OUT_DIR"'/gtk4-native-widget-lab-dark.png"
'

echo "==> [4/6] Verifying Waybar JSON, Retina Share Card PNGs & LaTeX CV export after D-Bus SyncNow..."
WAYBAR_OUT="$(./target/debug/citetrack status --format waybar)"
echo "    Waybar JSON: $WAYBAR_OUT"
echo "$WAYBAR_OUT" | grep -q '"text":"1,436 +8"'

./target/debug/citetrack share-card --profile ADA01 --theme night --out "$OUT_DIR/share-card-night.png"
./target/debug/citetrack share-card --profile ADA01 --theme gazette --out "$OUT_DIR/share-card-gazette.png"
./target/debug/citetrack export-cv --profile ADA01 --latex "$TMP_DATA/citations_metrics.tex" --markdown "$TMP_DATA/tenure.md"
grep -q '\\newcommand{\\TotalCitations}{1,436}' "$TMP_DATA/citations_metrics.tex"

echo "==> [5/6] Validating GNOME Shell 46 Extension & KDE Plasma 6 Plasmoid manifests..."
python3 -c 'import json; m=json.load(open("platforms/linux/gnome-extension/citetrack@citetrack.org/metadata.json")); assert "46" in m["shell-version"]'
python3 -c 'import json; m=json.load(open("platforms/linux/kde-plasmoid/org.citetrack.plasmoid/metadata.json")); assert m["KPlugin"]["Id"]=="org.citetrack.plasmoid"'
node --input-type=module --check < platforms/linux/gnome-extension/citetrack@citetrack.org/extension.js

echo "==> [6/6] Verifying non-empty GTK4 & Share Card PNG artifacts..."
for f in gtk4-native-widget-compact-dark.png gtk4-native-widget-compact-light.png gtk4-native-widget-micro-dark.png gtk4-native-widget-lab-dark.png share-card-night.png share-card-gazette.png; do
  test -s "$OUT_DIR/$f"
done

echo "✅ Stage 2 PASSED: Native Linux GTK4/Cairo Widget, X11 Atoms, GNOME GJS D-Bus Signals & Share Cards!"
