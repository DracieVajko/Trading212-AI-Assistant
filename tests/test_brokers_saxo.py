"""Tests for the Saxo OpenAPI adapter (simulation, no network)."""

from __future__ import annotations

import pytest

from investment_engine.brokers.base import BrokerConfigError, BrokerOrderError
from investment_engine.brokers.saxo import LIVE_ACK, SaxoBrokerAdapter


class FakeHttp:
    def __init__(self) -> None:
        self.calls: list[tuple[str, str, dict | None, object]] = []
        self.routes = {
            ("GET", "/port/v1/accounts/me"): {"Data": [{"AccountKey": "ACC-1"}]},
            ("GET", "/port/v1/balances/me"): {
                "Currency": "EUR",
                "TotalValue": 1000.0,
                "CashBalance": 250.0,
            },
            ("GET", "/port/v1/positions/me"): {
                "Data": [
                    {
                        "PositionBase": {
                            "Amount": 3.0,
                            "Currency": "USD",
                            "AssetType": "Stock",
                        },
                        "PositionView": {
                            "AverageOpenPrice": 100.0,
                            "MarketValue": 330.0,
                        },
                        "DisplayAndFormat": {
                            "Symbol": "AAPL:xnas",
                            "Description": "Apple Inc.",
                        },
                    }
                ]
            },
            ("GET", "/port/v1/orders/me"): {
                "Data": [
                    {
                        "OrderId": "O-1",
                        "OrderView": {
                            "BuySell": "Buy",
                            "Amount": 3,
                            "FilledAmount": 3,
                            "OrderType": "Market",
                            "Status": "Filled",
                        },
                        "DisplayAndFormat": {"Symbol": "AAPL:xnas"},
                    }
                ]
            },
            ("GET", "/ref/v1/instruments"): {
                "Data": [
                    {
                        "Identifier": 211,
                        "AssetType": "Stock",
                        "Symbol": "AAPL:xnas",
                        "Description": "Apple Inc.",
                    }
                ]
            },
            ("POST", "/trade/v2/orders"): {"OrderId": "O-2"},
            ("DELETE", "/trade/v2/orders/O-2"): None,
        }

    def __call__(self, method, path, *, params=None, json_body=None):
        self.calls.append((method, path, params, json_body))
        return self.routes.get((method, path), {})


def _adapter(http: FakeHttp | None = None, paper: bool = True) -> SaxoBrokerAdapter:
    adapter = SaxoBrokerAdapter(access_token="test-token", account_key="ACC-1", paper=paper)
    adapter._request = http or FakeHttp()  # type: ignore[assignment]
    return adapter


def test_hosts_and_environment() -> None:
    assert _adapter(paper=True).base_url.startswith("https://gateway.saxobank.com/sim/")
    assert _adapter(paper=False).base_url.startswith("https://gateway.saxobank.com/openapi")


def test_missing_token_raises_config_error(monkeypatch) -> None:
    monkeypatch.delenv("SAXO_ACCESS_TOKEN", raising=False)
    adapter = SaxoBrokerAdapter(access_token="")
    with pytest.raises(BrokerConfigError, match="SAXO_ACCESS_TOKEN"):
        adapter.account_summary()


def test_account_summary_and_positions() -> None:
    summary = _adapter().account_summary()
    assert summary.total_equity_eur == pytest.approx(1000.0)
    assert summary.cash_eur == pytest.approx(250.0)
    assert len(summary.positions) == 1
    holding = summary.positions[0]
    assert holding.symbol == "AAPL:XNAS"
    assert holding.quantity == pytest.approx(3.0)
    assert holding.market_value_eur == pytest.approx(304.26)


def test_order_history_mapping() -> None:
    rows = _adapter().order_history()
    assert rows[0]["id"] == "O-1"
    assert rows[0]["status"] == "Filled"
    assert rows[0]["quantity"] == 3


def test_market_order_body() -> None:
    http = FakeHttp()
    adapter = _adapter(http=http)
    result = adapter.place_market_order("AAPL", 2, side="buy")
    assert result["OrderId"] == "O-2"
    _, path, _, body = http.calls[-1]
    assert path == "/trade/v2/orders"
    assert body["AccountKey"] == "ACC-1"
    assert body["Uic"] == 211
    assert body["AssetType"] == "Stock"
    assert body["BuySell"] == "Buy"
    assert body["Amount"] == pytest.approx(2.0)
    assert body["OrderType"] == "Market"
    assert body["OrderDuration"]["DurationType"] == "DayOrder"


def test_order_error_info_raises() -> None:
    http = FakeHttp()
    http.routes[("POST", "/trade/v2/orders")] = {"ErrorInfo": "Insufficient funds"}
    with pytest.raises(BrokerOrderError, match="Insufficient funds"):
        _adapter(http=http).place_market_order("AAPL", 1)


def test_live_order_gates(monkeypatch) -> None:
    monkeypatch.delenv("SAXO_LIVE_ORDER_ENABLED", raising=False)
    monkeypatch.delenv("SAXO_LIVE_ACK", raising=False)
    with pytest.raises(BrokerOrderError, match="live Saxo orders disabled"):
        _adapter(paper=False).place_market_order("AAPL", 1)

    monkeypatch.setenv("SAXO_LIVE_ORDER_ENABLED", "1")
    monkeypatch.setenv("SAXO_LIVE_ACK", LIVE_ACK)
    assert _adapter(paper=False).place_market_order("AAPL", 1)["OrderId"] == "O-2"


def test_bracket_is_refused() -> None:
    with pytest.raises(BrokerOrderError, match="bracket orders"):
        _adapter().place_bracket("AAPL", 1, 90, 120)


def test_invalid_side_and_quantity() -> None:
    adapter = _adapter()
    with pytest.raises(BrokerOrderError):
        adapter.place_market_order("AAPL", 1, side="hold")
    with pytest.raises(BrokerOrderError):
        adapter.place_market_order("AAPL", -1)


def test_cancel_sends_account_key() -> None:
    http = FakeHttp()
    assert _adapter(http=http).cancel("O-2") is True
    method, path, params, _ = http.calls[-1]
    assert (method, path) == ("DELETE", "/trade/v2/orders/O-2")
    assert params == {"AccountKey": "ACC-1"}
