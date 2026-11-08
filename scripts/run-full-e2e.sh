#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

chmod +x scripts/test-e2e-linux.sh scripts/test-e2e-tauri-desktop.sh scripts/test-windows-cross.sh scripts/test-e2e-live-network.sh

declare -a STAGE_NAMES=()
declare -a STAGE_TIMES=()

run_stage() {
  local name="$1"
  shift
  echo ""
  echo "================================================================================"
  echo "▶ $name"
  echo "================================================================================"
  local t0
  t0=$(date +%s)
  "$@"
  local t1
  t1=$(date +%s)
  STAGE_NAMES+=("$name")
  STAGE_TIMES+=("$((t1 - t0))s")
}

run_stage "Stage 1: Rust Workspace Unit/Integration Tests & macOS Apple Silicon Target Check" \
  bash -c 'cargo test --workspace && make check-macos'

run_stage "Stage 2: Native Linux GTK4/Cairo Widget, Xprop Desktop Atoms & GNOME GJS D-Bus E2E" \
  ./scripts/test-e2e-linux.sh

run_stage "Stage 3: Real Native Tauri v2 Desktop App (WebKit2GTK + Tray + 3 Windows in Xvfb)" \
  ./scripts/test-e2e-tauri-desktop.sh

run_stage "Stage 4: Playwright 7-Spec Multi-OS UI, Portability & Rate-Limit Resilience Matrix" \
  npx playwright test

run_stage "Stage 5: Cross-Compiled Windows x86_64-pc-windows-msvc .exe in Wine 10 E2E" \
  ./scripts/test-windows-cross.sh

run_stage "Stage 6: Live Real-Internet Scholar + OpenAlex + Semantic Scholar E2E" \
  ./scripts/test-e2e-live-network.sh

echo ""
echo "================================================================================"
echo "🏆 CITETRACK 6-STAGE END-TO-END VERIFICATION SUMMARY (ALL PASSED)"
echo "================================================================================"
for i in "${!STAGE_NAMES[@]}"; do
  printf "  ✅ %-72s [%s]\n" "${STAGE_NAMES[$i]}" "${STAGE_TIMES[$i]}"
done
echo "================================================================================"
