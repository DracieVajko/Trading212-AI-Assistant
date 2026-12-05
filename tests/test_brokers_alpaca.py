"""Tests for the Alpaca adapter and broker registry (no network)."""

from __future__ import annotations

import pytest

from investment_engine.brokers import get_broker
from investment_engine.brokers.alpaca import LIVE_ACK, AlpacaBrokerAdapter
from investment_engine.brokers.base import BrokerConfigError, BrokerOrderError

ACCOUNT = {
    "equity": "1000.00",
    "cash": "100.00",
    "currency": "USD",
    "status": "ACTIVE",
}

POSITIONS = [
    {
        "symbol": "AAPL",
        "qty": "2",
        "avg_entry_price": "150.00",
        "market_value": "320.00",
        "currency": "USD",
    }
]

ORDERS = [
    {
        "id": "o1",
        "symbol": "AAPL",
        "side": "buy",
        "qty": "2",
        "filled_qty": "2",
        "type": "market",
        "status": "filled",
        "submitted_at": "2026-12-05T14:30:00Z",
        "filled_avg_price": "160.00",
    }
]


class FakeHttp:
    def __init__(self) -> None:
        self.calls: list[tuple[str, str, dict | None, dict | None]] = []
        self.routes = {
            ("GET", "/v2/account"): ACCOUNT,
            ("GET", "/v2/positions"): POSITIONS,
            ("GET", "/v2/orders"): ORDERS,
            ("POST", "/v2/orders"): {"id": "new-order", "status": "accepted"},
            ("DELETE", "/v2/orders/o1"): None,
        }

    def __call__(self, method, path, *, params=None, json_body=None):
        self.calls.append((method, path, params, json_body))
        return self.routes.get((method, path), {})


def _adapter(paper: bool = True, http: FakeHttp | None = None) -> AlpacaBrokerAdapter:
    adapter = AlpacaBrokerAdapter(api_key="test-key", api_secret="test-secret", paper=paper)
    adapter._request = http or FakeHttp()  # type: ignore[assignment]
    return adapter


def test_paper_is_default(monkeypatch) -> None:
    monkeypatch.delenv("ALPACA_PAPER", raising=False)
    adapter = AlpacaBrokerAdapter(api_key="k", api_secret="s")
    assert adapter.paper is True
    assert adapter.base_url.startswith("https://paper-api.")
    assert adapter.environment == "paper"


def test_live_host_when_paper_disabled() -> None:
    adapter = _adapter(paper=False)
    assert adapter.base_url == "https://api.alpaca.markets"
    assert adapter.environment == "live"


def test_missing_credentials_raise_without_leaking(monkeypatch) -> None:
    monkeypatch.delenv("ALPACA_API_KEY_ID", raising=False)
    monkeypatch.delenv("ALPACA_API_SECRET_KEY", raising=False)
    adapter = AlpacaBrokerAdapter(api_key="", api_secret="")
    with pytest.raises(BrokerConfigError) as excinfo:
        adapter.account_summary()
    message = str(excinfo.value)
    assert "ALPACA_API_KEY_ID" in message
    assert "secret" in message.lower()


def test_account_summary_converts_to_eur() -> None:
    adapter = _adapter()
    summary = adapter.account_summary()
    assert summary.total_equity_eur == pytest.approx(922.0)
    assert summary.cash_eur == pytest.approx(92.2)
    assert len(summary.positions) == 1
    assert any("USD->EUR" in note for note in summary.notes)


def test_positions_mapping() -> None:
    holdings = _adapter().positions()
    assert holdings[0].symbol == "AAPL"
    assert holdings[0].quantity == pytest.approx(2.0)
    assert holdings[0].average_price == pytest.approx(150.0)
    assert holdings[0].market_value_eur == pytest.approx(295.04)


def test_order_history_mapping() -> None:
    rows = _adapter().order_history(limit=10)
    assert rows[0]["symbol"] == "AAPL"
    assert rows[0]["status"] == "filled"
    assert rows[0]["filled_quantity"] == "2"


def test_paper_market_order_is_allowed() -> None:
    http = FakeHttp()
    adapter = _adapter(paper=True, http=http)
    result = adapter.place_market_order("aapl", 1, side="buy")
    assert result["id"] == "new-order"
    method, path, _, body = http.calls[-1]
    assert (method, path) == ("POST", "/v2/orders")
    assert body["symbol"] == "AAPL"
    assert body["side"] == "buy"
    assert body["type"] == "market"


def test_live_order_blocked_without_switches(monkeypatch) -> None:
    monkeypatch.delenv("ALPACA_LIVE_ORDER_ENABLED", raising=False)
    monkeypatch.delenv("ALPACA_LIVE_ACK", raising=False)
    adapter = _adapter(paper=False)
    with pytest.raises(BrokerOrderError, match="live orders disabled"):
        adapter.place_market_order("AAPL", 1)


def test_live_order_needs_both_switches(monkeypatch) -> None:
    monkeypatch.setenv("ALPACA_LIVE_ORDER_ENABLED", "1")
    monkeypatch.delenv("ALPACA_LIVE_ACK", raising=False)
    adapter = _adapter(paper=False)
    with pytest.raises(BrokerOrderError, match="ALPACA_LIVE_ACK"):
        adapter.place_market_order("AAPL", 1)

    monkeypatch.setenv("ALPACA_LIVE_ACK", LIVE_ACK)
    http = FakeHttp()
    adapter = _adapter(paper=False, http=http)
    assert adapter.place_market_order("AAPL", 1)["id"] == "new-order"


def test_bracket_body() -> None:
    http = FakeHttp()
    adapter = _adapter(http=http)
    adapter.place_bracket("AAPL", 2, 90, 120, side="buy")
    _, _, _, body = http.calls[-1]
    assert body["order_class"] == "bracket"
    assert body["take_profit"]["limit_price"] == "120.0000"
    assert body["stop_loss"]["stop_price"] == "90.0000"
    assert body["time_in_force"] == "gtc"


def test_invalid_side_and_quantity() -> None:
    adapter = _adapter()
    with pytest.raises(BrokerOrderError):
        adapter.place_market_order("AAPL", 1, side="hold")
    with pytest.raises(BrokerOrderError):
        adapter.place_market_order("AAPL", 0)


def test_cancel() -> None:
    http = FakeHttp()
    adapter = _adapter(http=http)
    assert adapter.cancel("o1") is True
    assert http.calls[-1][:2] == ("DELETE", "/v2/orders/o1")


def test_registry() -> None:
    assert get_broker("manual").supports_orders is False
    assert get_broker("alpaca", api_key="k", api_secret="s").name == "alpaca"
    with pytest.raises(BrokerConfigError):
        get_broker("t212")
    with pytest.raises(BrokerConfigError):
        get_broker("nope")


def test_cli_preview_does_not_order(monkeypatch, capsys) -> None:
    from scripts import broker as cli

    class Stub:
        name = "alpaca"
        supports_orders = True

        def place_market_order(self, *a, **k):  # pragma: no cover - must not run
            raise AssertionError("order must not be placed without --confirm")

    monkeypatch.setattr(cli, "get_broker", lambda name, **kwargs: Stub())
    code = cli.main(["order", "--broker", "alpaca", "--symbol", "aapl", "--qty", "1"])
    assert code == 0
    out = capsys.readouterr().out
    assert "PREVIEW" in out
    assert "AAPL" in out


def test_cli_unverified_warning(monkeypatch, capsys) -> None:
    from scripts import broker as cli

    class Stub:
        name = "alpaca"
        verification = "unverified"
        environment = "paper"

        def account_summary(self):
            from types import SimpleNamespace

            return SimpleNamespace(
                broker="alpaca",
                environment="paper",
                total_equity_eur=0.0,
                cash_eur=0.0,
                positions=[],
                notes=[],
            )

    monkeypatch.setattr(cli, "get_broker", lambda name, **kwargs: Stub())
    assert cli.main(["status", "--broker", "alpaca"]) == 0
    captured = capsys.readouterr()
    assert "implemented from vendor docs" in captured.err
    assert "verification: unverified" in captured.out


def test_cli_list_and_bad_broker(capsys) -> None:
    from scripts import broker as cli

    assert cli.main(["list"]) == 0
    assert "alpaca" in capsys.readouterr().out
    assert cli.main(["status", "--broker", "nope"]) == 1
    assert "unknown broker" in capsys.readouterr().err
