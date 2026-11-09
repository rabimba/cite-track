#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

echo "==> Building cached Windows MSVC cross-compile + Wine 10 test image..."
docker build -t citetrack-win-cross -f docker/Dockerfile.windows-cross .

echo "==> Cross-compiling Windows x86_64-pc-windows-msvc citetrack.exe & executing inside Wine 10..."
docker run --rm \
  -v "$ROOT_DIR":/workspace \
  -v citetrack-cargo-reg:/usr/local/cargo/registry \
  -v citetrack-xwin-cache:/root/.cache/cargo-xwin \
  citetrack-win-cross \
  bash -c '
    set -euo pipefail
    cargo xwin build --target x86_64-pc-windows-msvc -p cite-track-core -p cite-track-os -p cite-track-cli
    cargo xwin build --target aarch64-pc-windows-msvc -p cite-track-core -p cite-track-os -p cite-track-cli
    WIN_EXE="target/x86_64-pc-windows-msvc/debug/citetrack.exe"
    WIN_ARM64_EXE="target/aarch64-pc-windows-msvc/debug/citetrack.exe"
    ls -lh "$WIN_EXE" "$WIN_ARM64_EXE"
    file "$WIN_EXE" "$WIN_ARM64_EXE" || true
    test -s "$WIN_ARM64_EXE"

    export WINEDEBUG=-all
    WINE_BIN="$(command -v wine64 || command -v wine || echo /usr/lib/wine/wine64)"
    "$WINE_BIN" wineboot --init || true
    export CITETRACK_DATA_DIR="C:\\citetrack_e2e_data"
    "$WINE_BIN" "$WIN_EXE" serve-mock --port 18960 &
    MOCK_PID=$!
    for _ in $(seq 1 40); do
      if curl -sf "http://127.0.0.1:18960/health" >/dev/null 2>&1; then
        break
      fi
      sleep 0.25
    done
    curl -sf "http://127.0.0.1:18960/health" >/dev/null

    export CITETRACK_SCHOLAR_BASE_URL="http://127.0.0.1:18960"
    export CITETRACK_OPENALEX_BASE_URL="http://127.0.0.1:18960"
    export CITETRACK_S2_BASE_URL="http://127.0.0.1:18960"

    "$WINE_BIN" "$WIN_EXE" add ADA01 GRACE02 --sync=false
    "$WINE_BIN" "$WIN_EXE" sync --date 2026-10-15
    "$WINE_BIN" "$WIN_EXE" group --name "WinAutonomousLab" --members ADA01,GRACE02 --dedup=true
    curl -sf -X POST "http://127.0.0.1:18960/admin/set-day?day=2" >/dev/null
    "$WINE_BIN" "$WIN_EXE" sync --date 2026-11-06

    STATUS_OUT="$("$WINE_BIN" "$WIN_EXE" status)"
    echo "    Wine 10 Windows .exe status -> $STATUS_OUT"
    echo "$STATUS_OUT" | grep -q "1,436"

    ANALYTICS_OUT="$("$WINE_BIN" "$WIN_EXE" analytics --profile ADA01)"
    echo "$ANALYTICS_OUT" | grep -q "MIT CSAIL"

    "$WINE_BIN" "$WIN_EXE" share-card --profile ADA01 --theme night --out "C:\\citetrack_e2e_data\\win_card.png"
    "$WINE_BIN" "$WIN_EXE" export-cv --profile ADA01 --latex "C:\\citetrack_e2e_data\\win_metrics.tex" --markdown "C:\\citetrack_e2e_data\\win_tenure.md"
    "$WINE_BIN" "$WIN_EXE" export-json --out "C:\\citetrack_e2e_data\\win_backup.json"

    WIN_HOST_DIR="/root/.wine/drive_c/citetrack_e2e_data"
    test -s "$WIN_HOST_DIR/win_card.png"
    test -s "$WIN_HOST_DIR/win_tenure.md"
    for card in small_card.json medium_card.json large_card.json; do
      test -s "$WIN_HOST_DIR/windows_widgets/$card"
      grep -q "AdaptiveCard" "$WIN_HOST_DIR/windows_widgets/$card"
    done
    grep -q "Switch Metrics" "$WIN_HOST_DIR/windows_widgets/medium_card.json"
    grep -q "1,436" "$WIN_HOST_DIR/win_metrics.tex"

    # Verify lossless Windows JSON Merge-Import into a brand-new Windows data directory
    export CITETRACK_DATA_DIR="C:\\citetrack_e2e_restored"
    "$WINE_BIN" "$WIN_EXE" import-json --in "C:\\citetrack_e2e_data\\win_backup.json"
    RESTORED_STATUS="$("$WINE_BIN" "$WIN_EXE" status)"
    echo "    Wine 10 Restored Windows DB status -> $RESTORED_STATUS"
    echo "$RESTORED_STATUS" | grep -q "1,436"

    kill "$MOCK_PID" 2>/dev/null || true
    echo "✅ Stage 5 PASSED: Windows x86_64-pc-windows-msvc .exe build & Wine 10 E2E execution!"
  '
