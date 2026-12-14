"""Tests for the advisory signal outcome scorecard (offline)."""

from __future__ import annotations

import sqlite3

import pytest

from investment_engine import storage
from investment_engine.research import signal_scorecard


def _db(tmp_path, rows: list[tuple]) -> str:
    db = tmp_path / "signals.db"
    conn = storage._connect(str(db))
    for signal_id, sig_type, source, score, ticker in rows:
        conn.execute(
            "INSERT INTO trade_signals (id,run_id,ticker,signal_type,score,source,timestamp) "
            "VALUES (?,?,?,?,?,?,?)",
            (signal_id, "run", ticker, sig_type, score, source, "2024-01-02T10:00:00"),
        )
    conn.commit()
    conn.close()
    return str(db)


def add_outcomes(db: str, values: list[tuple]) -> None:
    conn = sqlite3.connect(db)
    for signal_id, horizon, actual, benchmark, excess in values:
        conn.execute(
            "INSERT INTO signal_outcomes (signal_id,horizon_days,actual_return,"
            "benchmark_return,excess_return,status) VALUES (?,?,?,?,?,'ok')",
            (signal_id, horizon, actual, benchmark, excess),
        )
    conn.commit()
    conn.close()


def test_compute_scorecard_basic(tmp_path) -> None:
    db = _db(tmp_path, [(1, "momentum", "engine", 0.8, "AAPL"), (2, "momentum", "engine", 0.2, "MSFT")])
    add_outcomes(db, [(1, 1, 0.02, 0.01, 0.01), (2, 1, -0.02, 0.01, -0.03)])
    card = signal_scorecard.compute_scorecard(db_path=db, horizons=(1,))
    assert card["total_signals"] == 2
    assert card["horizons"]["1"]["count"] == 2
    assert card["horizons"]["1"]["hit_rate"] == 0.5


def test_grouping_and_ic(tmp_path) -> None:
    db = _db(tmp_path, [(1, "momentum", "engine", 1.0, "AAPL"), (2, "value", "engine", 0.0, "MSFT")])
    add_outcomes(db, [(1, 1, 0.05, 0.0, 0.05), (2, 1, 0.0, 0.0, 0.0)])
    card = signal_scorecard.compute_scorecard(db_path=db, horizons=(1,))
    assert "momentum" in card["by_signal_type"]
    assert "value" in card["by_signal_type"]
    assert isinstance(card["horizons"]["1"]["ic"], float)


def test_missing_outcomes(tmp_path) -> None:
    db = _db(tmp_path, [(1, "momentum", "engine", 0.5, "AAPL")])
    card = signal_scorecard.compute_scorecard(db_path=db, horizons=(1, 5))
    assert card["horizons"]["1"]["count"] == 0
    assert card["horizons"]["1"]["hit_rate"] is None
    assert card["horizons"]["1"]["t_stat"] is None


def test_t_stat_and_score_spread(tmp_path) -> None:
    rows = [(i + 1, "momentum", "engine", float(i), f"T{i}") for i in range(8)]
    db = _db(tmp_path, rows)
    # Excess return grows with the score: 0.01 .. 0.08.
    add_outcomes(db, [(i + 1, 1, 0.01 * (i + 1), 0.0, 0.01 * (i + 1)) for i in range(8)])
    card = signal_scorecard.compute_scorecard(db_path=db, horizons=(1,))
    stats = card["horizons"]["1"]
    # mean 0.045, sample std 0.01*sqrt(6), n=8 -> t = 5.196...
    assert stats["t_stat"] == pytest.approx(0.045 / (0.01 * 6 ** 0.5 / 8 ** 0.5), rel=1e-9)
    spread = card["score_spread"]
    assert spread["low_bucket"] == "Q1"
    assert spread["high_bucket"] == "Q4"
    # Q1 = mean(0.01, 0.02), Q4 = mean(0.07, 0.08)
    assert spread["mean_excess_spread"] == pytest.approx(0.06)
    markdown = signal_scorecard.render_markdown(card)
    assert "t-stat" in markdown
    assert "Score spread" in markdown


def test_t_stat_none_when_undefined(tmp_path) -> None:
    db = _db(tmp_path, [(1, "momentum", "engine", 0.5, "AAPL"), (2, "momentum", "engine", 0.4, "MSFT")])
    add_outcomes(db, [(1, 1, 0.01, 0.0, 0.01), (2, 1, 0.01, 0.0, 0.01)])
    card = signal_scorecard.compute_scorecard(db_path=db, horizons=(1,))
    # Zero variance: a t-stat would be a division by zero, so it is None.
    assert card["horizons"]["1"]["t_stat"] is None


def test_empty(tmp_path) -> None:
    db = _db(tmp_path, [])
    card = signal_scorecard.compute_scorecard(db_path=db)
    assert card["total_signals"] == 0
    assert "0" in signal_scorecard.render_markdown(card)


def test_offline(tmp_path) -> None:
    db = _db(tmp_path, [])
    import builtins

    real_import = builtins.__import__

    def blocked(name, *args, **kwargs):
        if name.startswith(("yfinance", "requests")):
            raise AssertionError("network import")
        return real_import(name, *args, **kwargs)

    builtins.__import__ = blocked
    try:
        assert signal_scorecard.compute_scorecard(db_path=db)["total_signals"] == 0
    finally:
        builtins.__import__ = real_import
