#!/usr/bin/env bash
# Deprecated forwarder — the unified installer lives at the repository root.
# Kept so existing README links / bookmarks keep working.
set -euo pipefail
ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
exec bash "$ROOT_DIR/install.sh" "$@"
