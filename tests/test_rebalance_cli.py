"""Tests for the advisory rebalance CLI (offline)."""

from __future__ import annotations

import json
import os
from pathlib import Path

from scripts import rebalance as cli


def _files(tmp_path: Path) -> tuple[Path, Path, Path]:
    target = tmp_path / "target.json"
    positions = tmp_path / "positions.json"
    prices = tmp_path / "prices.json"
    target.write_text(json.dumps({"AAPL": 0.5}), encoding="utf-8")
    positions.write_text(json.dumps({"AAPL": {"quantity": 10, "price_eur": 100.0}}), encoding="utf-8")
    prices.write_text(json.dumps({"AAPL": 100.0}), encoding="utf-8")
    return target, positions, prices


def test_advisory_cli(tmp_path: Path) -> None:
    target, positions, prices = _files(tmp_path)
    out = tmp_path / "rebalance.md"
    code = cli.main([
        "--target", str(target), "--positions", str(positions), "--prices", str(prices),
        "--cash", "1000", "--equity", "2000", "--output", str(out),
    ])
    assert code == 0
    assert out.is_file()
    assert "Advisory" in out.read_text(encoding="utf-8")


def test_demo_disabled_refuses(tmp_path: Path, monkeypatch) -> None:
    monkeypatch.delenv("T212_REBALANCE_DEMO", raising=False)
    target, positions, prices = _files(tmp_path)
    out = tmp_path / "rebalance.md"
    code = cli.main([
        "--target", str(target), "--positions", str(positions), "--prices", str(prices),
        "--cash", "1000", "--equity", "2000", "--output", str(out), "--demo",
    ])
    assert code == 1
    assert not (tmp_path / "rebalance_demo.json").exists()
