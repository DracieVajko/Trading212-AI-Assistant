"""Central secret loading.

Secrets live in ``api.env``. Resolution order:

1. ``PORTFOLIO_SECRETS_FILE`` - explicit override. Dev machines point this at
   ``~/.portfolio-secrets/api.env`` so agents never see the file.
2. the project-local ``api.env`` (default; gitignored, and agent reads are
   blocked by permission rules in ``opencode.json``),
3. ``~/.portfolio-secrets/api.env`` - legacy location, used when no project
   file exists.

Only the Python process needs these values; the agent (OpenCode) is blocked by
permission rules in ``opencode.json`` from reading ``*.env`` files, so it cannot
see them even though they live on the same machine.

Create or update the file from a hidden prompt with
``py -3.12 scripts/secrets_cli.py init|set KEY|status``.
"""

from __future__ import annotations

import os
from pathlib import Path

PROJECT_ROOT = Path(__file__).resolve().parents[1]
PROJECT_SECRETS_PATH = PROJECT_ROOT / "api.env"
USER_SECRETS_PATH = Path.home() / ".portfolio-secrets" / "api.env"
# Historical default (kept for backwards-compatible imports).
DEFAULT_SECRETS_PATH = USER_SECRETS_PATH


def secrets_path() -> Path:
    override = os.getenv("PORTFOLIO_SECRETS_FILE")
    if override:
        return Path(override).expanduser()
    if PROJECT_SECRETS_PATH.is_file():
        return PROJECT_SECRETS_PATH
    if USER_SECRETS_PATH.is_file():
        return USER_SECRETS_PATH
    # Nothing exists yet: the project-local file is where secrets are created.
    return PROJECT_SECRETS_PATH


def load_secrets() -> bool:
    """Load secrets into os.environ. Returns True if the file was found."""
    from dotenv import load_dotenv
    p = secrets_path()
    if not p.is_file():
        return False
    load_dotenv(str(p), override=False)
    return True
