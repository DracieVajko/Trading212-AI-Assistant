"""Tests for the yfinance fetch adapter (network is mocked)."""

from __future__ import annotations

import pandas as pd

from investment_engine.research import price_store


class _FakeTicker:
    def __init__(self, symbol: str) -> None:
        self.symbol = symbol

    def history(self, start=None, end=None, auto_adjust=None):
        assert auto_adjust is False
        return pd.DataFrame(
            {
                "Open": [1.0, 2.0],
                "High": [2.0, 3.0],
                "Low": [0.5, 1.0],
                "Close": [1.5, 2.5],
                "Adj Close": [1.4, 2.4],
                "Volume": [10.0, 20.0],
            },
            index=pd.to_datetime(["2024-01-02", "2024-01-03"]),
        )


class _EmptyTicker(_FakeTicker):
    def history(self, start=None, end=None, auto_adjust=None):
        return pd.DataFrame()


class _FailingTicker(_FakeTicker):
    def history(self, start=None, end=None, auto_adjust=None):
        raise RuntimeError("offline")


def test_fetch_bars_mocked(monkeypatch) -> None:
    monkeypatch.setattr("yfinance.Ticker", _FakeTicker)
    df = price_store.fetch_bars("AAPL", "2024-01-01", "2024-01-05")
    assert list(df.columns) == ["open", "high", "low", "close", "volume"]
    assert df["close"].iloc[0] == 1.5
    assert df.attrs["adjusted"] is False


def test_fetch_bars_empty(monkeypatch) -> None:
    monkeypatch.setattr("yfinance.Ticker", _EmptyTicker)
    df = price_store.fetch_bars("AAPL", "2024-01-01")
    assert df.empty
    assert list(df.columns) == ["open", "high", "low", "close", "volume"]


def test_fetch_bars_exception(monkeypatch) -> None:
    monkeypatch.setattr("yfinance.Ticker", _FailingTicker)
    df = price_store.fetch_bars("AAPL", "2024-01-01")
    assert df.empty
