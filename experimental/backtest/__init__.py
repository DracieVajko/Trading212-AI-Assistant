"""Compatibility wrapper — canonical code is in investment_engine.backtesting."""

from investment_engine.backtesting import (  # noqa: F401
    BacktestEngine, CostsConfig, Metrics, ValidationError, ValidationReport,
    compute_metrics, metrics_to_dict, run_comparison, run_walkforward,
    validate_dataframe,
)

__all__ = [
    "BacktestEngine", "CostsConfig", "Metrics", "ValidationError",
    "ValidationReport", "compute_metrics", "metrics_to_dict",
    "run_comparison", "run_walkforward", "validate_dataframe",
]
