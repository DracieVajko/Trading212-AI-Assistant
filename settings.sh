#!/usr/bin/env bash
# Thin wrapper: the real CLI is scripts/settings_cli.py (same as settings.bat).
set -euo pipefail
cd "$(dirname "$0")"
PY="${PYTHON:-python3.12}"
command -v "$PY" >/dev/null 2>&1 || PY=python3
exec "$PY" scripts/settings_cli.py "$@"
