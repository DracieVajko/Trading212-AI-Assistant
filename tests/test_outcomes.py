"""Tests for pure signal outcome calculations (no DB, no network)."""

from __future__ import annotations

import pandas as pd
import pytest

from investment_engine.research import outcomes


def _bars() -> pd.DataFrame:
    dates = pd.bdate_range("2024-01-01", periods=10)
    return pd.DataFrame(
        {
            "open": [float(v) for v in range(10, 20)],
            "high": [float(v) + 1 for v in range(10, 20)],
            "low": [float(v) - 1 for v in range(10, 20)],
            "close": [float(v) + 0.5 for v in range(10, 20)],
            "volume": [100.0] * 10,
        },
        index=dates,
    )


def test_forward_return_basic() -> None:
    # Entry at the open of the next session (Jan 2), exit at the close two
    # sessions later (Jan 3) — not three sessions as the old code did.
    value = outcomes.forward_return(_bars(), "2024-01-01", 2)
    assert value == pytest.approx(12.5 / 11.0 - 1.0)


def test_forward_return_missing() -> None:
    bars = _bars()
    assert outcomes.forward_return(bars, bars.index[-1], 1) is None
    assert outcomes.forward_return(bars, bars.index[0], 99) is None


def test_benchmark_return_basic() -> None:
    value = outcomes.benchmark_return(_bars(), "2024-01-01", 2)
    assert value == pytest.approx(12.5 / 11.0 - 1.0)


def test_score_signal_ok() -> None:
    bars = _bars()
    rows = outcomes.score_signal(
        {"id": 7, "as_of": "2024-01-01"}, bars, bars, horizons=(1, 2, 3)
    )
    assert len(rows) == 3
    assert [r["horizon_days"] for r in rows] == [1, 2, 3]
    assert all(r["status"] == "ok" for r in rows)
    assert rows[0]["signal_id"] == 7
    assert rows[0]["excess"] == pytest.approx(0.0)


def test_score_signal_missing_data() -> None:
    bars = _bars()
    rows = outcomes.score_signal({"id": 8, "as_of": bars.index[-1]}, bars, bars)
    assert all(r["status"] == "missing_data" for r in rows)
    assert all(r["actual_return"] is None for r in rows)


def test_no_network() -> None:
    assert not hasattr(outcomes, "yfinance")
    assert not hasattr(outcomes, "requests")
