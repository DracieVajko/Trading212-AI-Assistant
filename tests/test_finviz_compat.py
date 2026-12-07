"""finvizfinance compatibility: None / empty DataFrame / [] results.

1.7.0 changed the empty-result contract (screener -> empty DataFrame, Ticker
-> []), and several Ticker methods still return None on failure. These tests
pin the normalization so a vendor change degrades instead of raising.
"""

from __future__ import annotations

import pandas as pd
import pytest

from investment_engine.research import technical_analysis as ta


def test_finviz_records_normalizes_every_shape() -> None:
    frame = pd.DataFrame([{"a": 1}, {"a": 2}, {"a": 3}])
    assert ta._finviz_records(None, 10) == []
    assert ta._finviz_records(pd.DataFrame(), 10) == []
    assert ta._finviz_records([], 10) == []
    assert ta._finviz_records([{"a": 1}, {"a": 2}], 1) == [{"a": 1}]
    assert ta._finviz_records(frame, 2) == [{"a": 1}, {"a": 2}]
    assert ta._finviz_records("unexpected", 10) == []


@pytest.fixture()
def finviz_on(monkeypatch):
    if not ta.HAS_FINVIZ:
        pytest.skip("finvizfinance not installed")
    saved = ta._FINVIZ_DISABLED
    ta._FINVIZ_DISABLED = False
    yield
    ta._FINVIZ_DISABLED = saved


class _Ticker:
    """Mimics 1.7.x: empty containers for some methods, None for others."""

    def __init__(self, symbol: str) -> None:
        self.symbol = symbol

    def ticker_fundament(self):
        return pd.DataFrame()

    def ticker_description(self):
        return ""

    def ticker_news(self):
        return None

    def ticker_inside_trader(self):
        return pd.DataFrame()

    def ticker_peer(self):
        return []

    def ticker_etf_holders(self):
        return []

    def ticker_outer_ratings(self):
        return None


def test_get_quote_data_survives_empty_ticker(finviz_on, monkeypatch) -> None:
    monkeypatch.setattr(ta, "finvizfinance", _Ticker)
    data = ta.FinVizEnrichment().get_quote_data("AAPL")
    assert data["news"] == [] and data["insider"] == []
    assert data["peers"] == [] and data["etf_holders"] == []
    assert data["outer_ratings"] == []
    assert data["fundamentals"].empty


class _News:
    def get_news(self):
        return None


def test_market_news_survives_none(finviz_on, monkeypatch) -> None:
    monkeypatch.setattr(ta, "FinvizNews", _News)
    assert ta.FinVizEnrichment().get_market_news() == {"news": [], "blogs": []}


class _Insider:
    def __init__(self, option: str = "latest") -> None:
        self.option = option

    def get_insider(self):
        return None


def test_insider_survives_none(finviz_on, monkeypatch) -> None:
    monkeypatch.setattr(ta, "FinvizInsider", _Insider)
    assert ta.FinVizEnrichment().get_insider_activity() == []


class _Overview:
    payload = None

    def set_filter(self, filters_dict=None):
        self.filters = filters_dict

    def screener_view(self):
        return self.payload


def test_screen_stocks_normalizes_none_and_empty(finviz_on, monkeypatch) -> None:
    monkeypatch.setattr(ta, "FinvizOverview", _Overview)
    enrichment = ta.FinVizEnrichment()

    _Overview.payload = None  # pre-1.7 behavior
    result = enrichment.screen_stocks({"Sector": "Technology"})
    assert isinstance(result, pd.DataFrame) and result.empty

    _Overview.payload = pd.DataFrame()  # 1.7+ behavior
    result = enrichment.screen_stocks({"Sector": "Technology"})
    assert isinstance(result, pd.DataFrame) and result.empty
