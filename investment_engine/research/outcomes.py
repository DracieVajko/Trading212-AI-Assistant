"""Forward-return scoring for recorded signals.

Pure functions only: no database, no network, no broker. Bars are expected as
a DataFrame indexed by date with ``open``/``close`` columns (see
``price_store.get_bars``).
"""

from __future__ import annotations

from typing import Any

import pandas as pd


def _as_timestamp(value: str | pd.Timestamp) -> pd.Timestamp:
    return value if isinstance(value, pd.Timestamp) else pd.Timestamp(value)


def forward_return(
    bars: pd.DataFrame,
    as_of: str | pd.Timestamp,
    horizon_days: int,
    entry: str = "next_open",
) -> float | None:
    """Return from the first open after ``as_of`` to the close N bars later."""
    if bars is None or bars.empty or horizon_days <= 0:
        return None
    if entry != "next_open":
        return None
    when = _as_timestamp(as_of)
    later = bars.index[bars.index > when]
    if len(later) == 0:
        return None
    entry_pos = bars.index.get_loc(later[0])
    # Entry is the open of the first session after ``as_of``; that session is
    # already exposure day 1, so a 1-day horizon exits at its own close.
    exit_pos = entry_pos + horizon_days - 1
    if exit_pos >= len(bars):
        return None
    entry_price = bars["open"].iloc[entry_pos]
    exit_price = bars["close"].iloc[exit_pos]
    if pd.isna(entry_price) or pd.isna(exit_price) or float(entry_price) == 0.0:
        return None
    return float(exit_price) / float(entry_price) - 1.0


def benchmark_return(
    bars: pd.DataFrame,
    as_of: str | pd.Timestamp,
    horizon_days: int,
) -> float | None:
    """Benchmark return using the same ``next_open`` entry as the signal.

    Using the same entry convention makes ``excess`` comparable; a
    close-to-close benchmark would differ by one bar and bias every score.
    """
    return forward_return(bars, as_of, horizon_days, entry="next_open")


def score_signal(
    signal: dict[str, Any],
    bars: pd.DataFrame,
    benchmark_bars: pd.DataFrame,
    horizons: tuple[int, ...] = (1, 5, 20),
) -> list[dict[str, Any]]:
    """Score one signal across horizons; never invent missing prices."""
    as_of = signal.get("as_of") or signal.get("timestamp") or signal.get("date")
    signal_id = signal.get("id", signal.get("signal_id"))
    rows: list[dict[str, Any]] = []
    for horizon in horizons:
        actual = (
            forward_return(bars, as_of, horizon)
            if as_of is not None and bars is not None
            else None
        )
        benchmark = (
            benchmark_return(benchmark_bars, as_of, horizon)
            if as_of is not None and benchmark_bars is not None
            else None
        )
        if actual is None:
            status = "missing_data"
        elif benchmark is None:
            status = "missing_benchmark"
        else:
            status = "ok"
        excess = None if status != "ok" else float(actual) - float(benchmark)
        rows.append(
            {
                "signal_id": signal_id,
                "horizon_days": int(horizon),
                "actual_return": actual,
                "benchmark_return": benchmark,
                "excess": excess,
                "status": status,
            }
        )
    return rows
