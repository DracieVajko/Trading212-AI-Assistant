"""Vectorized backtesting research package (advisory only).

Promoted from ``experimental/backtest``. No broker, execution or secret
imports; this package never places orders.
"""

from __future__ import annotations

from .engine import BacktestEngine
from .costs import CostsConfig
from .metrics import Metrics, compute_metrics, metrics_to_dict
from .validate import ValidationError, ValidationReport, validate_dataframe
from .walkforward import run_walkforward
from .compare import run_comparison

__all__ = [
    "BacktestEngine",
    "CostsConfig",
    "Metrics",
    "compute_metrics",
    "metrics_to_dict",
    "ValidationError",
    "ValidationReport",
    "validate_dataframe",
    "run_walkforward",
    "run_comparison",
]
