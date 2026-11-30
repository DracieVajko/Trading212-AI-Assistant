"""Tests for the advisory strategy health monitor (no orders, no network)."""

from __future__ import annotations

import pytest

from investment_engine.research import strategy_health


def test_weight_drift_within_band() -> None:
    drifts = strategy_health.weight_drift({"AAPL": 0.5, "MSFT": 0.5}, {"AAPL": 0.51, "MSFT": 0.49}, band_pct=2.0)
    assert drifts == []


def test_weight_drift_exceeds() -> None:
    drifts = strategy_health.weight_drift({"AAPL": 0.5}, {"AAPL": 0.6}, band_pct=2.0)
    assert len(drifts) == 1
    assert drifts[0]["symbol"] == "AAPL"
    assert drifts[0]["exceeds"] is True


def test_risk_score_colors() -> None:
    good = strategy_health.risk_score(0.0, 0.0, 0.0, 0.1, 1.0)
    bad = strategy_health.risk_score(0.6, 0.4, 0.6, 0.9, 0.0)
    assert good["color"] == "green"
    assert bad["color"] == "red"
    assert 0 <= good["score"] <= 100
    assert 0 <= bad["score"] <= 100


def test_evaluate_trim_on_red() -> None:
    result = strategy_health.evaluate(
        {
            "target_weights": {"AAPL": 0.5},
            "current_weights": {"AAPL": 0.8},
            "band_pct": 2.0,
            "metrics": {"volatility": 0.6, "drawdown": 0.4, "concentration": 0.6,
                        "exposure": 0.9, "liquidity": 0.0},
            "thresholds": {"drawdown_max": 0.2, "sharpe_min": 1.0, "hit_rate_min": 0.5, "stale_days_max": 5},
            "sharpe": 0.3,
            "hit_rate": 0.2,
            "stale_days": 10,
        }
    )
    assert result["status"] == "red"
    assert len(result["trim_suggestions"]) > 0
    assert result["risk_score"]["color"] == "red"


def test_evaluate_green_no_trim() -> None:
    result = strategy_health.evaluate(
        {
            "target_weights": {"AAPL": 0.5},
            "current_weights": {"AAPL": 0.5},
            "band_pct": 2.0,
            "metrics": {"volatility": 0.0, "drawdown": 0.0, "concentration": 0.0,
                        "exposure": 0.1, "liquidity": 1.0},
            "thresholds": {"drawdown_max": 0.2, "sharpe_min": 1.0, "hit_rate_min": 0.5, "stale_days_max": 5},
            "sharpe": 1.5,
            "hit_rate": 0.7,
            "stale_days": 1,
        }
    )
    assert result["status"] == "green"
    assert result["trim_suggestions"] == []


def test_offline() -> None:
    import builtins

    real_import = builtins.__import__

    def blocked(name, *args, **kwargs):
        if name.startswith(("yfinance", "requests")):
            raise AssertionError("network import")
        return real_import(name, *args, **kwargs)

    builtins.__import__ = blocked
    try:
        strategy_health.risk_score(0.0, 0.0, 0.0, 0.0, 1.0)
    finally:
        builtins.__import__ = real_import
