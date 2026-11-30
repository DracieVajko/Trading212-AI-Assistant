"""Tests for the local OHLCV price store (no network, tmp DB)."""

from __future__ import annotations

import sqlite3
from pathlib import Path

import pandas as pd
import pytest

from investment_engine.research import price_store


def _df() -> pd.DataFrame:
    return pd.DataFrame(
        {
            "open": [1.0, 2.0, 3.0],
            "high": [1.5, 2.5, 3.5],
            "low": [0.5, 1.5, 2.5],
            "close": [1.2, 2.2, 3.2],
            "volume": [100.0, 200.0, 300.0],
        },
        index=pd.to_datetime(["2024-01-02", "2024-01-03", "2024-01-04"]),
    )


def test_upsert_idempotent(tmp_path: Path) -> None:
    db = tmp_path / "prices.db"
    first = price_store.upsert_bars("AAPL", _df(), db_path=db)
    second = price_store.upsert_bars("AAPL", _df(), db_path=db)
    assert first == 3
    assert second == 3
    with sqlite3.connect(db) as conn:
        assert conn.execute("SELECT COUNT(*) FROM bars").fetchone()[0] == 3


def test_get_bars_order(tmp_path: Path) -> None:
    db = tmp_path / "prices.db"
    price_store.upsert_bars("AAPL", _df(), db_path=db)
    bars = price_store.get_bars("AAPL", db_path=db)
    assert list(bars.columns) == ["open", "high", "low", "close", "volume"]
    assert bars.index.is_monotonic_increasing
    assert bars.index[0] == pd.Timestamp("2024-01-02")


def test_missing_ranges_gap(tmp_path: Path) -> None:
    db = tmp_path / "prices.db"
    df = _df().drop(pd.Timestamp("2024-01-03"))
    price_store.upsert_bars("AAPL", df, db_path=db)
    gaps = price_store.missing_ranges("AAPL", "2024-01-02", "2024-01-04", db_path=db)
    assert gaps == [("2024-01-03", "2024-01-03")]


def test_missing_ranges_empty(tmp_path: Path) -> None:
    db = tmp_path / "prices.db"
    price_store.upsert_bars("AAPL", _df(), db_path=db)
    assert price_store.missing_ranges("AAPL", "2024-01-02", "2024-01-04", db_path=db) == []


def test_freshness_empty(tmp_path: Path) -> None:
    db = tmp_path / "prices.db"
    info = price_store.freshness("AAPL", db_path=db)
    assert info["rows"] == 0
    assert info["symbol"] == "AAPL"
    assert info["first_date"] is None
    assert info["last_date"] is None


def test_adjusted_flag_preserved(tmp_path: Path) -> None:
    db = tmp_path / "prices.db"
    price_store.upsert_bars("AAPL", _df(), adjusted=False, db_path=db)
    with sqlite3.connect(db) as conn:
        value = conn.execute("SELECT adjusted FROM bars LIMIT 1").fetchone()[0]
    assert value == 0


def test_no_network() -> None:
    assert not hasattr(price_store, "yfinance")
    assert not hasattr(price_store, "requests")
