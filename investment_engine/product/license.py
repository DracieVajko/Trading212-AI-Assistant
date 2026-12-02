"""Training-pack license file (informational, not DRM).

Enforcement is the private-repository access itself. This module only checks
that a license file is present, unexpired and covers the pack version so the
customer gets a clear error instead of a silent import.
"""

from __future__ import annotations

import json
from datetime import date, datetime
from pathlib import Path
from typing import Any


def load_license(path: str | Path) -> dict[str, Any]:
    data = json.loads(Path(path).read_text(encoding="utf-8"))
    if not isinstance(data, dict):
        raise ValueError("license must be a JSON object")
    return data


def validate_license(
    path: str | Path | None,
    pack_version: str | None = None,
    today: date | None = None,
) -> dict[str, Any]:
    """Return {ok, reason}. A missing license is allowed (repo access is the gate)."""
    if not path:
        return {"ok": True, "reason": "no license file supplied; repository access is the gate"}
    data = load_license(path)
    expires = str(data.get("expires", "") or "")
    if expires:
        try:
            expiry = datetime.strptime(expires, "%Y-%m-%d").date()
        except ValueError:
            return {"ok": False, "reason": "license expires must be YYYY-MM-DD"}
        current = today or date.today()
        if current > expiry:
            return {"ok": False, "reason": f"license expired on {expires}"}
    packs = data.get("packs")
    if pack_version and isinstance(packs, list) and packs and pack_version not in packs:
        return {"ok": False, "reason": f"license does not cover pack {pack_version}"}
    return {"ok": True, "reason": "valid", "customer": data.get("customer", "")}
