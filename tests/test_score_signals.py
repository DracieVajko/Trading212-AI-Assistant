"""Tests for the idempotent signal outcome scoring CLI (offline)."""

from __future__ import annotations

import sqlite3
from pathlib import Path

import pandas as pd
import pytest

from investment_engine.research import price_store
from investment_engine import storage
from scripts import score_signals


def _bars(values: list[float]) -> pd.DataFrame:
    dates = pd.bdate_range("2024-01-01", periods=len(values))
    return pd.DataFrame(
        {
            "open": [float(v) for v in values],
            "high": [float(v) + 1 for v in values],
            "low": [float(v) - 1 for v in values],
            "close": [float(v) + 0.5 for v in values],
            "volume": [100.0] * len(values),
        },
        index=dates,
    )


def _setup(signals_db: Path, prices_db: Path, count: int = 1) -> None:
    conn = storage._connect(str(signals_db))
    for i in range(count):
        conn.execute(
            "INSERT INTO trade_signals (run_id,ticker,signal_type,timestamp) "
            "VALUES (?,?,?,?)",
            (f"run-{i}", "AAPL", "test", "2024-01-02T10:00:00"),
        )
    conn.commit()
    conn.close()
    price_store.upsert_bars("AAPL", _bars(list(range(10, 20))), db_path=prices_db)
    price_store.upsert_bars("SPY", _bars(list(range(10, 20))), db_path=prices_db)


def _outcomes(db: Path) -> list[sqlite3.Row]:
    with sqlite3.connect(db) as conn:
        conn.row_factory = sqlite3.Row
        return conn.execute("SELECT * FROM signal_outcomes ORDER BY id").fetchall()


def _run(tmp_path: Path, extra: list[str] | None = None) -> tuple[int, Path]:
    signals_db = tmp_path / "signals.db"
    prices_db = tmp_path / "prices.db"
    _setup(signals_db, prices_db)
    args = [
        "--signals-db", str(signals_db),
        "--prices-db", str(prices_db),
        "--benchmark", "SPY",
        "--horizons", "1,2",
    ] + (extra or [])
    code = score_signals.main(args)
    return code, signals_db


def test_score_one_signal(tmp_path: Path) -> None:
    code, db = _run(tmp_path)
    assert code == 0
    rows = _outcomes(db)
    assert len(rows) == 2
    assert rows[0]["status"] == "ok"
    assert rows[0]["actual_return"] is not None
    assert rows[0]["excess_return"] is not None


def test_idempotent(tmp_path: Path) -> None:
    code, db = _run(tmp_path)
    assert code == 0
    first = len(_outcomes(db))
    signals_db = tmp_path / "signals.db"
    prices_db = tmp_path / "prices.db"
    code2 = score_signals.main([
        "--signals-db", str(signals_db), "--prices-db", str(prices_db),
        "--benchmark", "SPY", "--horizons", "1,2",
    ])
    assert code2 == 0
    assert len(_outcomes(db)) == first


def test_missing_data(tmp_path: Path) -> None:
    signals_db = tmp_path / "signals.db"
    prices_db = tmp_path / "prices.db"
    _setup(signals_db, prices_db)
    # Remove the ticker bars, keep only the benchmark.
    with sqlite3.connect(prices_db) as conn:
        conn.execute("DELETE FROM bars WHERE symbol = 'AAPL'")
    code = score_signals.main([
        "--signals-db", str(signals_db), "--prices-db", str(prices_db),
        "--benchmark", "SPY", "--horizons", "1,2",
    ])
    assert code == 0
    rows = _outcomes(signals_db)
    assert len(rows) == 2
    assert all(r["status"] == "missing_data" for r in rows)
    assert all(r["actual_return"] is None for r in rows)


def test_dry_run(tmp_path: Path) -> None:
    code, db = _run(tmp_path, extra=["--dry-run"])
    assert code == 0
    assert _outcomes(db) == []


def test_limit(tmp_path: Path) -> None:
    signals_db = tmp_path / "signals.db"
    prices_db = tmp_path / "prices.db"
    _setup(signals_db, prices_db, count=3)
    code = score_signals.main([
        "--signals-db", str(signals_db), "--prices-db", str(prices_db),
        "--benchmark", "SPY", "--horizons", "1,2", "--limit", "1",
    ])
    assert code == 0
    assert len(_outcomes(signals_db)) == 2


def test_limit_batches_unscored_signals(tmp_path: Path) -> None:
    signals_db = tmp_path / "signals.db"
    prices_db = tmp_path / "prices.db"
    _setup(signals_db, prices_db, count=3)
    first = score_signals.main([
        "--signals-db", str(signals_db), "--prices-db", str(prices_db),
        "--benchmark", "SPY", "--horizons", "1,2", "--limit", "1",
    ])
    assert first == 0
    assert len(_outcomes(signals_db)) == 2
    second = score_signals.main([
        "--signals-db", str(signals_db), "--prices-db", str(prices_db),
        "--benchmark", "SPY", "--horizons", "1,2", "--limit", "1",
    ])
    assert second == 0
    assert len(_outcomes(signals_db)) == 4


def test_retry_missing_after_backfill(tmp_path: Path) -> None:
    signals_db = tmp_path / "signals.db"
    prices_db = tmp_path / "prices.db"
    _setup(signals_db, prices_db)
    with sqlite3.connect(prices_db) as conn:
        conn.execute("DELETE FROM bars WHERE symbol = 'AAPL'")
    first = score_signals.main([
        "--signals-db", str(signals_db), "--prices-db", str(prices_db),
        "--benchmark", "SPY", "--horizons", "1,2",
    ])
    assert first == 0
    assert all(r["status"] == "missing_data" for r in _outcomes(signals_db))

    price_store.upsert_bars("AAPL", _bars(list(range(10, 20))), db_path=prices_db)
    second = score_signals.main([
        "--signals-db", str(signals_db), "--prices-db", str(prices_db),
        "--benchmark", "SPY", "--horizons", "1,2", "--retry-missing",
    ])
    assert second == 0
    rows = _outcomes(signals_db)
    assert len(rows) == 2
    assert all(r["status"] == "ok" for r in rows)
    assert all(r["actual_return"] is not None for r in rows)


def test_offline(tmp_path: Path) -> None:
    signals_db = tmp_path / "signals.db"
    prices_db = tmp_path / "prices.db"
    _setup(signals_db, prices_db)
    import builtins

    real_import = builtins.__import__

    def blocked(name, *args, **kwargs):
        if name.startswith(("yfinance", "requests")):
            raise AssertionError("network import in scoring path")
        return real_import(name, *args, **kwargs)

    builtins.__import__ = blocked
    try:
        code = score_signals.main([
            "--signals-db", str(signals_db), "--prices-db", str(prices_db),
            "--benchmark", "SPY", "--horizons", "1,2",
        ])
    finally:
        builtins.__import__ = real_import
    assert code == 0
