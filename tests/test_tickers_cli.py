"""Tests for the CLI ticker manager (scripts/tickers.py).

All tests use a temporary portfolio_config.json; the real (gitignored) config is
never touched. No broker or secret files are accessed, and automatic sources are
injected as an empty list so no network fetch occurs.
"""

from __future__ import annotations

import argparse
import json
import os
import subprocess
import sys
from pathlib import Path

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


@pytest.mark.parametrize("command", ["add", "remove"])
def test_malformed_config_is_not_overwritten(cfg_path, command):
    """An existing but unparseable config must refuse the write, not be reset."""
    cfg_path.write_text("{ this is not json", encoding="utf-8")
    before = cfg_path.read_text(encoding="utf-8")

    with pytest.raises(SystemExit, match="config|JSON"):
        getattr(tickers, f"cmd_{command}")(_args(["AAPL"]))

    assert cfg_path.read_text(encoding="utf-8") == before


def test_unreadable_config_is_not_overwritten(cfg_path, monkeypatch):
    """A transient read error must refuse the write, not silently reset config."""
    from pathlib import Path

    real_read_text = Path.read_text

    def _boom(self, *a, **kw):
        if self == cfg_path:
            raise PermissionError("simulated unreadable config")
        return real_read_text(self, *a, **kw)

    monkeypatch.setattr(Path, "read_text", _boom)
    before = b'{"settings": {}}'

    with pytest.raises(SystemExit, match="config|read"):
        tickers.cmd_add(_args(["AAPL"]))

    assert cfg_path.read_bytes() == before


@pytest.mark.parametrize(
    "payload",
    [[], {"settings": []}, {"settings": {"discovery2": []}}],
)
def test_wrong_shaped_config_is_not_overwritten(cfg_path, payload):
    """Malformed config shapes must not be silently replaced by a fresh config."""
    cfg_path.write_text(json.dumps(payload), encoding="utf-8")
    before = cfg_path.read_text(encoding="utf-8")

    with pytest.raises(SystemExit, match="config"):
        tickers.cmd_add(_args(["AAPL"]))

    assert cfg_path.read_text(encoding="utf-8") == before


def test_non_discovery2_settings_preserved(cfg_path):
    """Normal add/remove must leave unrelated config sections untouched."""
    payload = {
        "settings": {"day_trader": {"execution": {"limit": 3}}},
        "other": {"keep": ["a", "b"]},
    }
    _write_config(cfg_path, payload)

    tickers.cmd_add(_args(["AAPL"]))
    tickers.cmd_remove(_args(["aapl"]))

    cfg = json.loads(cfg_path.read_text(encoding="utf-8"))
    assert cfg["settings"]["day_trader"] == {"execution": {"limit": 3}}
    assert cfg["other"] == {"keep": ["a", "b"]}
    assert cfg["settings"]["discovery2"]["manual_tickers"] == []


def test_list_by_path_imports_engine_and_uses_sources(tmp_path):
    """Regression for the documented `py -3.12 scripts/tickers.py list` form.

    Running the file by path puts scripts/ (not the repo root) on sys.path[0].
    A sitecustomize module makes requests.get fail at interpreter startup, so
    the universe builder must use its offline fallback; no network is reached.
    Without the sys.path fix, cmd_list prints the "unavailable" fallback.
    """
    root = Path(__file__).resolve().parents[1]
    (tmp_path / "sitecustomize.py").write_text(
        "import requests\n"
        "def _offline_get(*args, **kwargs):\n"
        "    raise RuntimeError('offline regression test')\n"
        "requests.get = _offline_get\n",
        encoding="utf-8",
    )
    env = os.environ.copy()
    pythonpath = env.get("PYTHONPATH", "")
    env["PYTHONPATH"] = str(tmp_path) + (os.pathsep + pythonpath if pythonpath else "")

    proc = subprocess.run(
        [sys.executable, str(root / "scripts" / "tickers.py"), "list"],
        cwd=str(root),
        env=env,
        capture_output=True,
        text=True,
        timeout=60,
    )

    assert proc.returncode == 0, proc.stderr
    assert "unavailable" not in proc.stdout
    assert "Automatic tickers (" in proc.stdout
    assert "AAPL" in proc.stdout  # offline fallback universe is used
