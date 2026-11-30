"""End-to-end advisory flow: CLI artifact → registry → tear sheet."""

from __future__ import annotations

import json
from pathlib import Path

from investment_engine.backtesting import experiments, tear_sheet
from scripts import backtest as cli

ROOT = Path(__file__).resolve().parents[1]
CFG = ROOT / "experimental" / "backtest" / "config" / "tech_pie_pullback_v1.json"
DATA = ROOT / "tests" / "backtest" / "fixtures" / "sample_ohlcv.csv"
FX = ROOT / "experimental" / "backtest" / "config" / "fx_rates.json"


def test_run_artifact_feeds_registry_and_tear_sheet(tmp_path) -> None:
    out = tmp_path / "out"
    code = cli.main([
        "run", "--config", str(CFG), "--data", str(DATA), "--fx", str(FX),
        "--output", str(out),
    ])
    assert code == 0
    run_files = sorted(out.glob("run_*.json"))
    assert len(run_files) == 1
    result = json.loads(run_files[0].read_text(encoding="utf-8"))
    assert result["strategy_name"]
    assert result["config_hash"]
    assert result["data_hash"]
    assert isinstance(result["metrics"], dict)
    assert result["metrics"]

    db = tmp_path / "research.db"
    run_id = experiments.log_run(result, db)
    assert run_id == result["run_id"]
    assert len(experiments.list_runs(db_path=db)) == 1

    markdown = tear_sheet.render_markdown(result)
    assert "n/a" not in markdown
    assert result["run_id"] in markdown


def test_compare_artifact_normalized() -> None:
    raw = {
        "run_id": "cmp1",
        "strategy_name": "tech_pie_pullback_v1",
        "config_hash": "a" * 64,
        "data_hash": "b" * 64,
        "all_metrics": {
            "strategy": {"sharpe_ratio": 1.2, "max_drawdown": 0.1},
            "buy_and_hold": {"sharpe_ratio": 1.0, "max_drawdown": 0.2},
        },
    }
    normalized = cli._normalize_result(raw, artifact_dir="reports/backtest")
    assert normalized["metrics"]["sharpe_ratio"] == 1.2
    assert normalized["benchmark"]["sharpe_ratio"] == 1.0
    markdown = tear_sheet.render_markdown(normalized)
    assert "Benchmark Sharpe" in markdown
    assert "1.0" in markdown
