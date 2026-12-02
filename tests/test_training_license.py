"""Tests for training-pack license validation and publish dry-run."""

from __future__ import annotations

import json
from datetime import date
from pathlib import Path

from investment_engine.product import license as lic


def _write(tmp_path: Path, data: dict) -> Path:
    p = tmp_path / "license.json"
    p.write_text(json.dumps(data), encoding="utf-8")
    return p


def test_missing_license_allowed(tmp_path: Path) -> None:
    assert lic.validate_license(None)["ok"] is True


def test_valid_license(tmp_path: Path) -> None:
    p = _write(tmp_path, {"customer": "a@b.c", "expires": "2030-01-01", "packs": ["2026-12-02"]})
    result = lic.validate_license(p, "2026-12-02", today=date(2026, 12, 2))
    assert result["ok"] is True


def test_expired_license_rejected(tmp_path: Path) -> None:
    p = _write(tmp_path, {"expires": "2020-01-01"})
    result = lic.validate_license(p, today=date(2026, 12, 2))
    assert result["ok"] is False
    assert "expired" in result["reason"]


def test_pack_not_covered_rejected(tmp_path: Path) -> None:
    p = _write(tmp_path, {"expires": "2030-01-01", "packs": ["2026-11-01"]})
    result = lic.validate_license(p, "2026-12-02")
    assert result["ok"] is False


def test_publish_dry_run_copies(tmp_path: Path) -> None:
    from scripts import publish_training_pack as pub

    repo = tmp_path / "repo"
    (repo / ".git").mkdir(parents=True)
    pack = tmp_path / "training_pack_2026-12-02.zip"
    pack.write_bytes(b"zip")
    code = pub.main([
        "--pack", str(pack), "--repo", str(repo), "--version", "2026-12-02",
    ])
    assert code == 0
    assert (repo / "packs" / "training_pack_2026-12-02.zip").is_file()
    latest = json.loads((repo / "latest.json").read_text(encoding="utf-8"))
    assert latest["version"] == "2026-12-02"
