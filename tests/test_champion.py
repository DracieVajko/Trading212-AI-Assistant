"""Tests for advisory champion versus challenger comparison."""

from __future__ import annotations

from investment_engine.backtesting import experiments


def _run(run_id: str, start: str = "2024-01-01", end: str = "2024-12-31", notes: str | None = None) -> dict:
    return {
        "run_id": run_id,
        "strategy_name": "tech_pie_pullback_v1",
        "experiment": "tech_pie_pullback_v1",
        "config_hash": "a" * 64,
        "data_hash": "b" * 64,
        "start_date": start,
        "end_date": end,
        "metrics": {"sharpe_ratio": 1.0 if run_id == "champion" else 1.5},
        "notes": notes,
    }


def test_same_window_ok(tmp_path) -> None:
    db = tmp_path / "research.db"
    experiments.init_db(db)
    experiments.log_run(_run("champion"), db)
    experiments.log_run(_run("challenger"), db)
    result = experiments.champion_challenger("tech_pie_pullback_v1", "champion", "challenger", db)
    assert result["ok"] is True
    assert result["delta"]["sharpe_ratio"] == 0.5


def test_different_window_rejected(tmp_path) -> None:
    db = tmp_path / "research.db"
    experiments.init_db(db)
    experiments.log_run(_run("champion"), db)
    experiments.log_run(_run("challenger", start="2023-01-01"), db)
    result = experiments.champion_challenger("tech_pie_pullback_v1", "champion", "challenger", db)
    assert result["ok"] is False
    assert "window" in result["reason"].lower()


def test_test_window_not_champion(tmp_path) -> None:
    db = tmp_path / "research.db"
    experiments.init_db(db)
    experiments.log_run(_run("champion", notes="test_window"), db)
    experiments.log_run(_run("challenger"), db)
    result = experiments.champion_challenger("tech_pie_pullback_v1", "champion", "challenger", db)
    assert result["ok"] is False
    assert result["reason"] == "champion_is_oos_only"


def test_missing_run(tmp_path) -> None:
    db = tmp_path / "research.db"
    experiments.init_db(db)
    experiments.log_run(_run("champion"), db)
    result = experiments.champion_challenger("tech_pie_pullback_v1", "champion", "missing", db)
    assert result["ok"] is False
    assert "missing" in result["reason"].lower()
