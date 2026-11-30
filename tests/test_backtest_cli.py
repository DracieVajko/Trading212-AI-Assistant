"""Tests for the advisory backtest CLI (offline, dispatched calls mocked)."""

from __future__ import annotations

import pytest

from scripts import backtest as cli


def test_run_dispatch(monkeypatch, tmp_path) -> None:
    calls: list[tuple] = []

    class FakeEngine:
        def __init__(self, config_path, fx_config_path=None):
            calls.append(("init", str(config_path), fx_config_path))

        def run_and_write(self, df, meta, output_dir=None, as_of=None):
            calls.append(("run", output_dir))
            return {"metrics_dict": {"sharpe_ratio": 1.0}}

    monkeypatch.setattr(cli.io, "load_ohlcv", lambda data, fx: (object(), {"data_hash": "a" * 64}))
    monkeypatch.setattr(cli, "BacktestEngine", FakeEngine)
    code = cli.main([
        "run", "--config", "cfg.json", "--data", "data.csv",
        "--fx", "fx.json", "--output", str(tmp_path / "out"),
    ])
    assert code == 0
    assert calls[0][0] == "init"
    assert calls[1][0] == "run"


def test_walkforward_dispatch(monkeypatch) -> None:
    seen: list[str] = []
    monkeypatch.setattr(
        cli.walkforward, "run_walkforward",
        lambda cfg, **kwargs: seen.append(cfg) or {"run_id": "x", "folds": []},
    )
    code = cli.main(["walkforward", "--config", "wf.json"])
    assert code == 0
    assert seen == ["wf.json"]


def test_compare_dispatch(monkeypatch) -> None:
    seen: list[str] = []
    monkeypatch.setattr(
        cli.compare, "run_comparison",
        lambda cfg, **kwargs: seen.append(cfg) or {"run_id": "y"},
    )
    code = cli.main(["compare", "--config", "cmp.json"])
    assert code == 0
    assert seen == ["cmp.json"]


def test_missing_config() -> None:
    with pytest.raises(SystemExit):
        cli.main(["compare"])


def test_offline(monkeypatch) -> None:
    import builtins

    real_import = builtins.__import__

    def blocked(name, *args, **kwargs):
        if name.startswith(("yfinance", "requests")):
            raise AssertionError("network import in backtest CLI")
        return real_import(name, *args, **kwargs)

    monkeypatch.setattr(cli.compare, "run_comparison", lambda cfg, **kwargs: {"run_id": "z"})
    builtins.__import__ = blocked
    try:
        code = cli.main(["compare", "--config", "cfg.json"])
    finally:
        builtins.__import__ = real_import
    assert code == 0
