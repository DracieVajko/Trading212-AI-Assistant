"""Tests for the IBKR Client Portal adapter (no gateway, no network)."""

from __future__ import annotations

import pytest

from investment_engine.brokers.base import BrokerConfigError, BrokerOrderError
from investment_engine.brokers.ibkr import LIVE_ACK, IBKRBrokerAdapter


class FakeHttp:
    def __init__(self, account: str = "DU1234567") -> None:
        self.account = account
        self.calls: list[tuple[str, str, dict | None, object]] = []
        self.routes = {
            ("GET", "/portfolio/accounts"): [{"accountId": account, "currency": "USD"}],
            ("GET", f"/portfolio/{account}/positions/0"): [
                {
                    "conid": 265598,
                    "contractDesc": "AAPL",
                    "position": 2.0,
                    "avgPrice": 150.0,
                    "mktValue": 320.0,
                    "currency": "USD",
                    "group": "Technology",
                }
            ],
            ("GET", f"/portfolio/{account}/positions/1"): [],
            ("GET", f"/portfolio/{account}/summary"): {
                "currency": "USD",
                "netliquidation": {"amount": 1000.0},
                "totalcashvalue": {"amount": 100.0},
            },
            ("GET", "/iserver/secdef/search"): [
                {"conid": 265598, "secType": "STK", "symbol": "AAPL"}
            ],
            ("GET", "/iserver/account/orders"): {
                "orders": [
                    {
                        "orderId": "11",
                        "ticker": "AAPL",
                        "side": "BUY",
                        "totalSize": 2,
                        "orderType": "MKT",
                        "status": "Filled",
                    }
                ]
            },
            ("GET", "/iserver/auth/status"): {
                "authenticated": True,
                "connected": True,
                "competing": False,
            },
            ("POST", f"/iserver/account/{account}/orders"): [
                {"order_id": "99", "order_status": "Submitted"}
            ],
            ("DELETE", f"/iserver/account/{account}/order/99"): None,
        }

    def __call__(self, method, path, *, params=None, json_body=None):
        self.calls.append((method, path, params, json_body))
        return self.routes.get((method, path), [])


def _adapter(account: str = "DU1234567", http: FakeHttp | None = None) -> IBKRBrokerAdapter:
    adapter = IBKRBrokerAdapter(account_id=account, base_url="https://localhost:5000/v1/api")
    adapter._request = http or FakeHttp(account)  # type: ignore[assignment]
    return adapter


def test_paper_detection_from_account_id(monkeypatch) -> None:
    monkeypatch.delenv("IBKR_PAPER", raising=False)
    assert _adapter("DU1234567").environment == "paper"
    assert _adapter("U7654321").environment == "live"


def test_paper_env_override(monkeypatch) -> None:
    monkeypatch.setenv("IBKR_PAPER", "1")
    assert _adapter("U7654321").environment == "paper"
    monkeypatch.setenv("IBKR_PAPER", "0")
    assert _adapter("DU1234567").environment == "live"


def test_account_summary_uses_summary_fields() -> None:
    summary = _adapter().account_summary()
    assert summary.total_equity_eur == pytest.approx(922.0)
    assert summary.cash_eur == pytest.approx(92.2)
    assert len(summary.positions) == 1
    assert summary.positions[0].symbol == "AAPL"
    assert summary.positions[0].market_value_eur == pytest.approx(295.04)
    assert any("DU1234567" in note for note in summary.notes)


def test_positions_stops_after_short_page() -> None:
    http = FakeHttp()
    positions = _adapter(http=http).positions()
    assert len(positions) == 1
    paths = [c[1] for c in http.calls if "/positions/" in c[1]]
    assert paths == ["/portfolio/DU1234567/positions/0"]


def test_positions_pages_until_short_page() -> None:
    http = FakeHttp()
    full_page = http.routes[("GET", "/portfolio/DU1234567/positions/0")] * 100
    http.routes[("GET", "/portfolio/DU1234567/positions/0")] = full_page
    http.routes[("GET", "/portfolio/DU1234567/positions/1")] = [
        {"conid": 1, "contractDesc": "MSFT", "position": 1, "mktValue": 10}
    ]
    positions = _adapter(http=http).positions()
    assert len(positions) == 101
    paths = [c[1] for c in http.calls if "/positions/" in c[1]]
    assert paths == [
        "/portfolio/DU1234567/positions/0",
        "/portfolio/DU1234567/positions/1",
    ]


def test_order_history_mapping() -> None:
    rows = _adapter().order_history()
    assert rows[0]["id"] == "11"
    assert rows[0]["symbol"] == "AAPL"
    assert rows[0]["status"] == "Filled"


def test_contract_search_prefers_stock() -> None:
    contract = _adapter().search_contract("aapl")
    assert contract["conid"] == 265598


def test_market_order_paper_is_allowed() -> None:
    http = FakeHttp()
    adapter = _adapter(http=http)
    result = adapter.place_market_order("aapl", 1, side="buy")
    assert result[0]["order_id"] == "99"
    _, path, _, body = http.calls[-1]
    assert path == "/iserver/account/DU1234567/orders"
    assert body["orders"][0]["conid"] == 265598
    assert body["orders"][0]["side"] == "BUY"
    assert body["orders"][0]["orderType"] == "MKT"
    assert body["orders"][0]["quantity"] == pytest.approx(1.0)


def test_live_order_blocked_without_switches(monkeypatch) -> None:
    monkeypatch.delenv("IBKR_LIVE_ORDER_ENABLED", raising=False)
    monkeypatch.delenv("IBKR_LIVE_ACK", raising=False)
    adapter = _adapter("U7654321")
    with pytest.raises(BrokerOrderError, match="live IBKR orders disabled"):
        adapter.place_market_order("AAPL", 1)


def test_live_order_with_both_switches(monkeypatch) -> None:
    monkeypatch.setenv("IBKR_LIVE_ORDER_ENABLED", "1")
    monkeypatch.setenv("IBKR_LIVE_ACK", LIVE_ACK)
    http = FakeHttp("U7654321")
    adapter = _adapter("U7654321", http=http)
    assert adapter.place_market_order("AAPL", 1)[0]["order_id"] == "99"


def test_bracket_links_children_to_parent() -> None:
    http = FakeHttp()
    adapter = _adapter(http=http)
    adapter.place_bracket("AAPL", 2, 90, 120, side="buy")
    _, _, _, body = http.calls[-1]
    parent, take_profit, stop_loss = body["orders"]
    assert parent["orderType"] == "MKT"
    assert parent["cOID"]
    assert take_profit["parentId"] == parent["cOID"]
    assert stop_loss["parentId"] == parent["cOID"]
    assert "cOID" not in take_profit and "cOID" not in stop_loss
    assert take_profit["orderType"] == "LMT" and take_profit["price"] == pytest.approx(120)
    assert stop_loss["orderType"] == "STP" and stop_loss["price"] == pytest.approx(90)
    assert take_profit["side"] == "SELL" and stop_loss["side"] == "SELL"


def test_cancel() -> None:
    http = FakeHttp()
    adapter = _adapter(http=http)
    assert adapter.cancel("99") is True
    assert http.calls[-1][:2] == ("DELETE", "/iserver/account/DU1234567/order/99")


def test_auth_status() -> None:
    assert _adapter().auth_status()["authenticated"] is True


def test_missing_account_raises_config_error() -> None:
    adapter = IBKRBrokerAdapter(account_id="", base_url="https://localhost:5000/v1/api")
    adapter._request = lambda *a, **k: []  # type: ignore[assignment]
    with pytest.raises(BrokerConfigError, match="no portfolio accounts"):
        adapter.account_id()


def test_invalid_side_and_quantity() -> None:
    adapter = _adapter()
    with pytest.raises(BrokerOrderError):
        adapter.place_market_order("AAPL", 1, side="hold")
    with pytest.raises(BrokerOrderError):
        adapter.place_market_order("AAPL", 0)
