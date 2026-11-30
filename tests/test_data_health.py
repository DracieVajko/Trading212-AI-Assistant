"""Tests for the advisory data freshness/gap report (offline)."""

from __future__ import annotations

from pathlib import Path

import pandas as pd
import pytest

from investment_engine.research import data_health, price_store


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


def test_check_symbols_reports_freshness_and_gaps(tmp_path: Path) -> None:
    db = tmp_path / "prices.db"
    price_store.upsert_bars("AAPL", _bars(list(range(10, 13))), db_path=db)
    report = data_health.check_symbols(["AAPL", "MSFT"], db, as_of="2024-01-05")
    assert "AAPL" in report["symbols"]
    assert "MSFT" in report["symbols"]
    assert report["symbols"]["MSFT"]["rows"] == 0
    assert report["symbols"]["AAPL"]["rows"] == 3


def test_render_markdown(tmp_path: Path) -> None:
    db = tmp_path / "prices.db"
    price_store.upsert_bars("AAPL", _bars(list(range(10, 13))), db_path=db)
    report = data_health.check_symbols(["AAPL"], db, as_of="2024-01-05")
    text = data_health.render_markdown(report)
    assert "AAPL" in text
    assert "rows" in text.lower()


def test_failed_tickers_merge(tmp_path: Path) -> None:
    db = tmp_path / "prices.db"
    report = data_health.check_symbols(["AAPL"], db, as_of="2024-01-05", failed_tickers=["AAPL"])
    assert "AAPL" in report["failed_tickers"]


def test_empty_symbol_list(tmp_path: Path) -> None:
    db = tmp_path / "prices.db"
    report = data_health.check_symbols([], db, as_of="2024-01-05")
    assert report["symbols"] == {}
    assert "0" in data_health.render_markdown(report)


def test_offline(tmp_path: Path) -> None:
    db = tmp_path / "prices.db"
    import builtins

    real_import = builtins.__import__

    def blocked(name, *args, **kwargs):
        if name.startswith(("yfinance", "requests")):
            raise AssertionError("network import")
        return real_import(name, *args, **kwargs)

    builtins.__import__ = blocked
    try:
        data_health.check_symbols(["AAPL"], db, as_of="2024-01-05")
    finally:
        builtins.__import__ = real_import
