"""Promotion smoke tests: sandbox modules live under investment_engine."""

from __future__ import annotations

import importlib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]

_MODULES = [
    "engine", "costs", "metrics", "walkforward", "validate",
    "compare", "benchmarks", "indicators", "io",
    "strategy.base", "strategy.tech_pie_pullback_v1",
]


def test_all_promoted_modules_import() -> None:
    for name in _MODULES:
        assert importlib.import_module(f"investment_engine.backtesting.{name}") is not None


def test_backtest_engine_is_sandbox() -> None:
    from investment_engine.backtesting import BacktestEngine

    assert BacktestEngine.__module__ == "investment_engine.backtesting.engine"
    assert hasattr(BacktestEngine, "run")


def test_experimental_wrapper_importable() -> None:
    from experimental.backtest import ValidationError, ValidationReport

    assert ValidationError.__name__ == "ValidationError"
    assert ValidationReport.__name__ == "ValidationReport"


def test_vectorbt_engine_archived() -> None:
    assert not (ROOT / "investment_engine" / "backtesting" / "backtest_engine.py").exists()
    assert (ROOT / "docs" / "archive" / "backtesting" / "backtest_engine.py").exists()
