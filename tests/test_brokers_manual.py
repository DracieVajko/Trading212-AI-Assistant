"""Tests for the broker-less manual adapter, watchlist and general brief."""

from __future__ import annotations

import json
from pathlib import Path

import pytest

from investment_engine.brokers import ManualBrokerAdapter, load_holdings
from investment_engine.brokers.base import BrokerOrderError


def _csv(tmp_path: Path) -> Path:
    path = tmp_path / "holdings.csv"
    path.write_text(
        "Ticker,Qty,Avg Price,Currency,Price,Name\n"
        "AAPL,2,100,USD,150,Apple\n"
        "MSFT,1,200,EUR,250,Microsoft\n",
        encoding="utf-8",
    )
    return path


def test_csv_normalization(tmp_path: Path) -> None:
    holdings = load_holdings(_csv(tmp_path))
    assert [h.symbol for h in holdings] == ["AAPL", "MSFT"]
    assert holdings[0].quantity == 2
    assert holdings[0].average_price == pytest.approx(100.0)
    assert holdings[0].currency == "USD"
    assert holdings[0].market_value_eur == pytest.approx(300.0)
    assert holdings[1].name == "Microsoft"


def test_json_normalization(tmp_path: Path) -> None:
    path = tmp_path / "holdings.json"
    path.write_text(json.dumps([{"symbol": "NEE", "quantity": 3, "price": 50}]), encoding="utf-8")
    holdings = load_holdings(path)
    assert holdings[0].symbol == "NEE"
    assert holdings[0].market_value_eur == pytest.approx(150.0)


def test_xlsx_optional(tmp_path: Path) -> None:
    pytest.importorskip("openpyxl")
    import pandas as pd

    path = tmp_path / "holdings.xlsx"
    pd.DataFrame([{"symbol": "BTC-USD", "quantity": 0.5, "price": 1000}]).to_excel(path, index=False)
    holdings = load_holdings(path)
    assert holdings[0].symbol == "BTC-USD"
    assert holdings[0].market_value_eur == pytest.approx(500.0)


def test_missing_and_unknown_format(tmp_path: Path) -> None:
    with pytest.raises(FileNotFoundError):
        load_holdings(tmp_path / "missing.csv")
    bad = tmp_path / "holdings.txt"
    bad.write_text("x", encoding="utf-8")
    with pytest.raises(ValueError):
        load_holdings(bad)


def test_manual_adapter_is_read_only(tmp_path: Path) -> None:
    adapter = ManualBrokerAdapter(_csv(tmp_path), cash_eur=50.0)
    summary = adapter.account_summary()
    assert adapter.supports_orders is False
    assert summary.total_equity_eur == pytest.approx(600.0)
    assert len(summary.positions) == 2
    assert adapter.order_history() == []
    with pytest.raises(BrokerOrderError):
        adapter.place_market_order("AAPL", 1)
    with pytest.raises(BrokerOrderError):
        adapter.place_bracket("AAPL", 1, 90, 120)
    with pytest.raises(BrokerOrderError):
        adapter.cancel("x")


def test_import_cli(tmp_path: Path) -> None:
    from scripts import import_holdings as cli

    out = tmp_path / "normalized.json"
    code = cli.main(["--file", str(_csv(tmp_path)), "--out", str(out)])
    assert code == 0
    payload = json.loads(out.read_text(encoding="utf-8"))
    assert [r["symbol"] for r in payload["holdings"]] == ["AAPL", "MSFT"]


def test_watch_cli_roundtrip(tmp_path: Path) -> None:
    from scripts import watch as cli

    config = tmp_path / "portfolio_config.json"
    config.write_text(json.dumps({"settings": {}}), encoding="utf-8")
    assert cli.main(["--config", str(config), "add", "aapl", "msft"]) == 0
    assert cli.main(["--config", str(config), "remove", "MSFT"]) == 0
    data = json.loads(config.read_text(encoding="utf-8"))
    assert data["settings"]["watchlist"] == ["AAPL"]


def test_watch_cli_keeps_list_shape(tmp_path: Path) -> None:
    from scripts import watch as cli

    config = tmp_path / "portfolio_config.json"
    config.write_text(
        json.dumps({"settings": {"watchlist": ["nvda", "tsla"]}}), encoding="utf-8"
    )
    assert cli.main(["--config", str(config), "add", "AAPL"]) == 0
    data = json.loads(config.read_text(encoding="utf-8"))
    assert data["settings"]["watchlist"] == ["NVDA", "TSLA", "AAPL"]


def test_watch_cli_keeps_object_shape(tmp_path: Path) -> None:
    from scripts import watch as cli

    config = tmp_path / "portfolio_config.json"
    config.write_text(
        json.dumps({"settings": {"watchlist": {"manual_tickers": ["MSFT"]}}}),
        encoding="utf-8",
    )
    assert cli.main(["--config", str(config), "add", "AAPL"]) == 0
    data = json.loads(config.read_text(encoding="utf-8"))
    assert data["settings"]["watchlist"]["manual_tickers"] == ["MSFT", "AAPL"]


def test_watch_cli_malformed_config(tmp_path: Path) -> None:
    from scripts import watch as cli

    config = tmp_path / "portfolio_config.json"
    config.write_text("{not json", encoding="utf-8")
    assert cli.main(["--config", str(config), "list"]) == 1


def test_general_assistant_reads_list_watchlist(tmp_path: Path) -> None:
    import general_assistant as cli

    config = tmp_path / "portfolio_config.json"
    config.write_text(
        json.dumps(
            {
                "settings": {
                    "watchlist": ["aapl"],
                    "discovery2": {"manual_tickers": ["msft"]},
                }
            }
        ),
        encoding="utf-8",
    )
    assert cli._config_tickers(config) == ["AAPL", "MSFT"]


def test_general_assistant_writes_brief(tmp_path: Path) -> None:
    import general_assistant as cli

    config = tmp_path / "portfolio_config.json"
    config.write_text(
        json.dumps({"settings": {"watchlist": {"manual_tickers": ["NVDA"]}}}),
        encoding="utf-8",
    )
    holdings = _csv(tmp_path)
    out = tmp_path / "reports"
    code = cli.main([
        "--config", str(config), "--holdings", str(holdings),
        "--watch", "TSLA", "--output", str(out),
    ])
    assert code == 0
    reports = list(out.glob("general_brief_*.md"))
    assert len(reports) == 1
    text = reports[0].read_text(encoding="utf-8")
    assert "AAPL" in text and "NVDA" in text and "TSLA" in text
    assert "No orders" in text
    payload = json.loads(reports[0].with_suffix(".json").read_text(encoding="utf-8"))
    assert payload["total_equity_eur"] == pytest.approx(550.0)
    assert payload["watchlist"] == ["NVDA", "TSLA"]
    assert [h["symbol"] for h in payload["holdings"]] == ["AAPL", "MSFT"]
