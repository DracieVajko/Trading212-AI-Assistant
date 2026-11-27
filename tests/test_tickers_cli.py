"""Tests for the CLI ticker manager (scripts/tickers.py).

All tests use a temporary portfolio_config.json; the real (gitignored) config is
never touched. No broker or secret files are accessed, and automatic sources are
injected as an empty list so no network fetch occurs.
"""

from __future__ import annotations

import argparse
import json

import pytest

from scripts import tickers


def _write_config(path, payload=None) -> None:
    path.write_text(
        json.dumps(payload if payload is not None else {"settings": {}}),
        encoding="utf-8",
    )


@pytest.fixture
def cfg_path(tmp_path, monkeypatch):
    """Point the CLI at a fresh temp config with an empty automatic source list."""
    path = tmp_path / "portfolio_config.json"
    _write_config(path)
    monkeypatch.setattr(tickers, "CONFIG_PATH", path)
    monkeypatch.setattr(tickers, "automatic_sources", lambda: [])
    return path


def _manual(path) -> list[str]:
    cfg = json.loads(path.read_text(encoding="utf-8"))
    return cfg["settings"]["discovery2"]["manual_tickers"]


def _args(symbols=None) -> argparse.Namespace:
    return argparse.Namespace(symbols=symbols or [])


def test_add_remove_list_roundtrip(cfg_path, capsys):
    tickers.cmd_add(_args(["EXI2.DE", "pdd", "PDD"]))
    assert _manual(cfg_path) == ["EXI2.DE", "PDD"]

    tickers.cmd_remove(_args(["exi2.de"]))
    assert _manual(cfg_path) == ["PDD"]

    tickers.cmd_list(_args())
    out = capsys.readouterr().out
    assert "PDD" in out
    assert "Automatic" in out


def test_discovery2_defaults_written(cfg_path):
    tickers.cmd_add(_args(["MSFT"]))
    cfg = json.loads(cfg_path.read_text(encoding="utf-8"))
    d2 = cfg["settings"]["discovery2"]
    assert d2["enabled"] is True
    assert d2["shortlist_size"] == 8
    assert d2["sector_etfs_enabled"] is True


def test_invalid_symbol_rejected(cfg_path):
    before = cfg_path.read_text(encoding="utf-8")
    with pytest.raises(SystemExit):
        tickers.cmd_add(_args(["BAD SYMBOL"]))
    assert cfg_path.read_text(encoding="utf-8") == before
    assert "manual_tickers" not in before


def test_add_remove_never_touch_automatic_sources(cfg_path, monkeypatch):
    def _boom():
        raise AssertionError("automatic sources must not be fetched by add/remove")

    monkeypatch.setattr(tickers, "automatic_sources", _boom)
    tickers.cmd_add(_args(["AAPL"]))
    tickers.cmd_remove(_args(["AAPL"]))
    assert _manual(cfg_path) == []


def test_remove_reports_missing(cfg_path, capsys):
    tickers.cmd_add(_args(["AAPL"]))
    tickers.cmd_remove(_args(["NOPE"]))
    assert _manual(cfg_path) == ["AAPL"]
    assert "not found" in capsys.readouterr().out.lower()


def test_main_dispatch(cfg_path):
    assert tickers.main(["add", "exi2.de", "pdd"]) == 0
    assert _manual(cfg_path) == ["EXI2.DE", "PDD"]
    assert tickers.main(["remove", "pdd"]) == 0
    assert _manual(cfg_path) == ["EXI2.DE"]
    assert tickers.main(["list"]) == 0
