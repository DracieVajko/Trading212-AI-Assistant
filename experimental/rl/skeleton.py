"""RL sandbox skeleton - stdlib only, never imports TF/Ray.

This file documents the shape of an RL experiment without importing any
heavy framework. Real training belongs in a separate venv; this module is
never imported by production.
"""


def describe_experiment() -> dict:
    return {
        "data": "local OHLCV from data/market_data.db (price_store)",
        "environment": "portfolio with target weights and transaction costs",
        "action_space": "buy / hold / sell per symbol",
        "reward": "risk-adjusted return (Sharpe-like) over a fixed horizon",
        "training": "walk-forward; never tune on the test window",
        "live": "never - advisory research only",
    }

