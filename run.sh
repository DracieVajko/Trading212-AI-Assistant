#!/usr/bin/env bash
# Thin wrapper: the real CLI is scripts/run_cli.py (same as run.bat).
set -euo pipefail
cd "$(dirname "$0")"
PY="${PYTHON:-python3.12}"
command -v "$PY" >/dev/null 2>&1 || PY=python3
exec "$PY" scripts/run_cli.py "$@"
