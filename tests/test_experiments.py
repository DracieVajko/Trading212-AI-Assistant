"""Tests for the SQLite experiment registry (tmp DB, offline)."""

from __future__ import annotations

import json

import pytest

from investment_engine.backtesting import experiments
from scripts import experiments as cli


def _run_json(run_id: str = "abc123") -> dict:
    return {
        "run_id": run_id,
        "strategy_name": "tech_pie_pullback_v1",
        "code_version": "v1",
        "config_hash": "a" * 64,
        "data_hash": "b" * 64,
        "start_date": "2024-01-01",
        "end_date": "2024-12-31",
        "metrics": {"sharpe_ratio": 1.2, "max_drawdown": 0.1},
        "params": {"window": 14},
        "artifact_dir": "reports/backtest/abc123",
    }


def test_init_and_log(tmp_path) -> None:
    db = tmp_path / "research.db"
    experiments.init_db(db)
    run_id = experiments.log_run(_run_json(), db)
    assert run_id == "abc123"
    runs = experiments.list_runs("tech_pie_pullback_v1", db)
    assert len(runs) == 1
    assert runs[0]["metrics"]["sharpe_ratio"] == 1.2


def test_duplicate_skipped(tmp_path) -> None:
    db = tmp_path / "research.db"
    experiments.init_db(db)
    assert experiments.log_run(_run_json(), db) == "abc123"
    assert experiments.log_run(_run_json(), db) is None
    assert len(experiments.list_runs("tech_pie_pullback_v1", db)) == 1


def test_best_run(tmp_path) -> None:
    db = tmp_path / "research.db"
    experiments.init_db(db)
    experiments.log_run(_run_json("run-low"), db)
    high = _run_json("run-high")
    high["metrics"] = {"sharpe_ratio": 2.5}
    experiments.log_run(high, db)
    assert experiments.best_run("tech_pie_pullback_v1", "sharpe_ratio", db)["run_id"] == "run-high"


def test_compare_runs(tmp_path) -> None:
    db = tmp_path / "research.db"
    experiments.init_db(db)
    experiments.log_run(_run_json("a"), db)
    experiments.log_run(_run_json("b"), db)
    result = experiments.compare_runs("a", "b", db)
    assert result["a"]["metrics"]["sharpe_ratio"] == result["b"]["metrics"]["sharpe_ratio"]


def test_bad_json(tmp_path) -> None:
    db = tmp_path / "research.db"
    experiments.init_db(db)
    with pytest.raises(ValueError):
        experiments.log_run({"run_id": "x"}, db)


def test_cli_list(tmp_path, capsys) -> None:
    db = tmp_path / "research.db"
    experiments.init_db(db)
    experiments.log_run(_run_json(), db)
    code = cli.main(["list", "--db", str(db)])
    assert code == 0
    assert "abc123" in capsys.readouterr().out


def test_offline(tmp_path) -> None:
    import builtins

    db = tmp_path / "research.db"
    experiments.init_db(db)
    real_import = builtins.__import__

    def blocked(name, *args, **kwargs):
        if name.startswith(("yfinance", "requests")):
            raise AssertionError("network import")
        return real_import(name, *args, **kwargs)

    builtins.__import__ = blocked
    try:
        assert experiments.log_run(_run_json(), db) == "abc123"
    finally:
        builtins.__import__ = real_import
