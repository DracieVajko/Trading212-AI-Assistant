"""Tests for the DEGIRO/XTB ledger importers (synthetic fixtures)."""

from __future__ import annotations

import json
from pathlib import Path

import pytest

from investment_engine.brokers import ledger
from investment_engine.brokers.manual import load_holdings

DEGIRO = (
    "Date,Time,Product,ISIN,Reference exchange,Venue,Quantity,Price,,Local value,,"
    "Value EUR,Exchange rate,AutoFX Fee,Transaction and/or third party fees EUR,"
    "Total EUR,Order ID,\n"
    "06-02-2026,10:15,APPLE INC,US0378331005,NSQ,NASDAQ,10,150.00,USD,-1500.00,"
    "USD,-1383.00,1,0,0,-1383.00,ord-1,\n"
    "07-02-2026,11:00,APPLE INC,US0378331005,NSQ,NASDAQ,-4,160.00,USD,640.00,"
    "USD,590.00,1,0,0,590.00,ord-2,\n"
)

XTB = (
    "ID;Type;DateTime;Ticker symbol;Note;Value;Transaction Currency;Date;Time;"
    "Shares;Gross Amount;Currency Gross Amount;Cash Account;Securities Account\n"
    '1;Buy;01.02.2026 10:00:00;AAPL.US;OPEN BUY 5 @ 150.00;-750,00;USD;2026-02-01;'
    "10:00:00;5;750,00;USD;XTB USD;XTB USD\n"
    '2;Sell;02.02.2026 10:00:00;AAPL.US;CLOSE SELL 2 @ 160.00;320,00;USD;2026-02-02;'
    "10:00:00;2;320,00;USD;XTB USD;XTB USD\n"
    "3;Deposit;03.02.2026 09:00:00;;Deposit;1000,00;EUR;2026-02-03;09:00:00;;;;XTB EUR;XTB EUR\n"
)


def _degiro(tmp_path: Path) -> Path:
    path = tmp_path / "Transactions.csv"
    path.write_text(DEGIRO, encoding="utf-8")
    return path


def _xtb(tmp_path: Path) -> Path:
    path = tmp_path / "cash_operations.csv"
    path.write_text(XTB, encoding="utf-8")
    return path


def test_number_parsing() -> None:
    assert ledger.number("1.234,56") == pytest.approx(1234.56)
    assert ledger.number("1,234.56") == pytest.approx(1234.56)
    assert ledger.number("-389,44") == pytest.approx(-389.44)
    assert ledger.number("97,3600") == pytest.approx(97.36)
    assert ledger.number("(12,50)") == pytest.approx(-12.5)
    assert ledger.number("USD") is None
    assert ledger.number("") is None


def test_detect_formats(tmp_path: Path) -> None:
    headers, _ = ledger.read_csv_table(DEGIRO)
    assert ledger.detect_format(headers) == "degiro"
    headers, _ = ledger.read_csv_table(XTB)
    assert ledger.detect_format(headers) == "xtb"
    assert ledger.detect_format(["Ticker", "Qty", "Price"]) == "generic"


def test_degiro_aggregates_net_position(tmp_path: Path) -> None:
    result = ledger.load_ledger(_degiro(tmp_path))
    assert result.fmt == "degiro"
    assert result.rows_used == 2
    assert len(result.holdings) == 1
    holding = result.holdings[0]
    assert holding.symbol == "US0378331005"
    assert holding.quantity == pytest.approx(6.0)
    assert holding.average_price == pytest.approx(150.0)
    assert holding.currency == "USD"
    # The last trade (sell of 4 at 160 USD = 147.5 EUR/share) sets the estimate.
    assert holding.market_value_eur == pytest.approx(6 * 147.5)


def test_xtb_skips_cash_rows_and_uses_comment(tmp_path: Path) -> None:
    result = ledger.load_ledger(_xtb(tmp_path))
    assert result.fmt == "xtb"
    assert result.rows_used == 2
    holding = result.holdings[0]
    assert holding.symbol == "AAPL.US"
    assert holding.quantity == pytest.approx(3.0)
    assert holding.average_price == pytest.approx(150.0)
    # The last observed trade (a sell at 160) sets the valuation estimate.
    assert holding.market_value_eur == pytest.approx(3 * 160 * 0.922)


def test_load_holdings_auto_detects_ledger(tmp_path: Path) -> None:
    holdings = load_holdings(_degiro(tmp_path))
    assert [h.symbol for h in holdings] == ["US0378331005"]


def test_load_holdings_generic_still_works(tmp_path: Path) -> None:
    path = tmp_path / "positions.csv"
    path.write_text("Ticker,Qty,Avg Price,Currency,Price\nAAPL,2,100,USD,150\n", encoding="utf-8")
    holdings = load_holdings(path)
    assert holdings[0].symbol == "AAPL"
    assert holdings[0].market_value_eur == pytest.approx(300.0)


def test_unknown_ledger_raises(tmp_path: Path) -> None:
    path = tmp_path / "weird.csv"
    path.write_text("a,b,c\n1,2,3\n", encoding="utf-8")
    with pytest.raises(ValueError, match="unrecognised ledger"):
        ledger.load_ledger(path)


def test_symbol_map(tmp_path: Path) -> None:
    path = tmp_path / "map.json"
    path.write_text(json.dumps({"US0378331005": "AAPL"}), encoding="utf-8")
    mapping = ledger.load_symbol_map(path)
    holdings = ledger.load_ledger(_degiro(tmp_path)).holdings
    ledger.apply_symbol_map(holdings, mapping)
    assert holdings[0].symbol == "AAPL"


def test_xtb_xlsx_header_on_row_five(tmp_path: Path) -> None:
    pytest.importorskip("openpyxl")
    import pandas as pd

    path = tmp_path / "cash_operations.xlsx"
    header = [
        "ID", "Type", "DateTime", "Ticker symbol", "Note", "Value",
        "Transaction Currency", "Date", "Time", "Shares", "Gross Amount",
        "Currency Gross Amount", "Cash Account", "Securities Account",
    ]
    rows = [
        ["Account", "12345678", "", "", "", "", "", "", "", "", "", "", "", ""],
        ["Period", "2026-01-01", "2026-02-01", "", "", "", "", "", "", "", "", "", "", ""],
        ["", "", "", "", "", "", "", "", "", "", "", "", "", ""],
        ["", "", "", "", "", "", "", "", "", "", "", "", "", ""],
        header,
        [1, "Buy", "01.02.2026 10:00:00", "AAPL.US", "OPEN BUY 5 @ 150.00",
         -750.00, "USD", "2026-02-01", "10:00:00", 5, 750.00, "USD", "XTB USD", "XTB USD"],
        [2, "Sell", "02.02.2026 10:00:00", "AAPL.US", "CLOSE SELL 2 @ 160.00",
         320.00, "USD", "2026-02-02", "10:00:00", 2, 320.00, "USD", "XTB USD", "XTB USD"],
    ]
    pd.DataFrame(rows).to_excel(path, index=False, header=False, sheet_name="Cash Operations")

    result = ledger.load_ledger(path)
    assert result.fmt == "xtb"
    assert result.rows_used == 2
    assert result.holdings[0].quantity == pytest.approx(3.0)


def test_import_cli_records_metadata(tmp_path: Path) -> None:
    from scripts import import_holdings as cli

    out = tmp_path / "normalized.json"
    assert cli.main(["--file", str(_xtb(tmp_path)), "--out", str(out)]) == 0
    payload = json.loads(out.read_text(encoding="utf-8"))
    assert payload["format"] == "xtb"
    assert payload["valuation"] == "last_trade_price"
    assert payload["rows_used"] == 2
    assert payload["holdings"][0]["symbol"] == "AAPL.US"


def test_import_cli_generic_metadata(tmp_path: Path) -> None:
    from scripts import import_holdings as cli

    path = tmp_path / "positions.csv"
    path.write_text("Ticker,Qty,Price\nAAPL,2,150\n", encoding="utf-8")
    out = tmp_path / "out.json"
    assert cli.main(["--file", str(path), "--out", str(out)]) == 0
    payload = json.loads(out.read_text(encoding="utf-8"))
    assert payload["format"] == "generic"
    assert payload["valuation"] == "as_provided"
