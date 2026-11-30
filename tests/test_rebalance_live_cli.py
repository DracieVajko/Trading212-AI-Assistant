"""Tests for the rebalance CLI live gate (offline)."""

from __future__ import annotations

import json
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


def test_live_disabled_refuses(tmp_path, monkeypatch) -> None:
    monkeypatch.delenv("T212_LIVE_ORDER_ENABLED", raising=False)
    monkeypatch.delenv("T212_LIVE_ACK", raising=False)
    monkeypatch.delenv("T212_LIVE_BUY_AUTO_APPROVE", raising=False)
    target, positions, prices = _files(tmp_path)
    out = tmp_path / "rebalance.md"
    code = cli.main([
        "--target", str(target), "--positions", str(positions), "--prices", str(prices),
        "--cash", "1000", "--equity", "2000", "--output", str(out), "--live",
    ])
    assert code == 1
    assert not (tmp_path / "rebalance_live.json").exists()
