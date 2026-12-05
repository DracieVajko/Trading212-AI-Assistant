"""Ledger importers: rebuild positions from broker transaction exports.

Some EU brokers expose no API, only a CSV/XLSX ledger. This module reads the
documented exports and aggregates net positions and average cost:

- DEGIRO ``Transactions.csv`` (English 2023+ header). Quantity is signed:
  positive buys, negative sells.
- XTB ``Cash operations`` CSV or XLSX (header on row 5). Trade rows carry a
  comment like ``OPEN BUY 6 @ 301.50``; deposits and dividends are skipped.

Nothing here is a live valuation: the last traded price is used as an estimate
and the caller is told so. Formats are vendor-specific and can change; every
import reports which rows were used so a wrong parse is visible.
"""

from __future__ import annotations

import csv
import io
import json
import re
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any, Iterable

from investment_engine.brokers.base import Holding

_STATIC_FX_TO_EUR = {
    "EUR": 1.0,
    "USD": 0.922,
    "GBP": 1.183,
    "CHF": 1.04,
    "CAD": 0.67,
    "AUD": 0.60,
    "JPY": 0.0062,
    "HKD": 0.118,
    "SGD": 0.69,
    "NOK": 0.086,
    "SEK": 0.087,
    "DKK": 0.134,
    "PLN": 0.23,
    "CZK": 0.040,
}

_XTB_TRADE = re.compile(
    r"(?:OPEN|CLOSE)?\s*(BUY|SELL)\s+([\d.,]+)(?:/([\d.,]+))?\s*@\s*([\d.,]+)",
    re.IGNORECASE,
)


@dataclass
class LedgerResult:
    holdings: list[Holding]
    fmt: str
    rows_read: int = 0
    rows_used: int = 0
    notes: list[str] = field(default_factory=list)


def _norm(value: Any) -> str:
    return re.sub(r"[^a-z0-9]", "", str(value).lower())


def number(value: Any) -> float | None:
    """Parse ``1.234,56``, ``1,234.56``, ``-389,44`` and ``97,3600``."""
    text = str(value or "").strip().replace("\u00a0", "").replace(" ", "")
    if not text:
        return None
    negative = text.startswith("(") and text.endswith(")")
    if negative:
        text = text[1:-1]
    text = re.sub(r"[A-Za-z%+]", "", text)
    if not text or text in ("-", ".", ","):
        return None
    if "," in text and "." in text:
        if text.rfind(",") > text.rfind("."):
            text = text.replace(".", "").replace(",", ".")
        else:
            text = text.replace(",", "")
    elif "," in text:
        head, _, tail = text.rpartition(",")
        if len(tail) == 3 and head and len(head.lstrip("-")) > 3:
            text = text.replace(",", "")
        else:
            text = text.replace(",", ".")
    try:
        result = float(text)
    except ValueError:
        return None
    return -result if negative else result


def read_csv_table(text: str) -> tuple[list[str], list[list[str]]]:
    """Read a semicolon- or comma-separated table with a header row."""
    sample = text[:4096]
    delimiter = ","
    if sample.count(";") > sample.count(","):
        delimiter = ";"
    reader = csv.reader(io.StringIO(text), delimiter=delimiter)
    rows = [row for row in reader if any(str(cell).strip() for cell in row)]
    if not rows:
        return [], []
    return rows[0], rows[1:]


def detect_format(headers: Iterable[Any]) -> str:
    keys = {_norm(h) for h in headers}
    if {"referenceexchange", "quantity", "orderid"} <= keys:
        return "degiro"
    if {"tickersymbol", "note", "type"} <= keys or {"ticker", "comment", "type"} <= keys:
        return "xtb"
    return "generic"


def _index(headers: list[Any], *aliases: str, required: bool = False) -> int | None:
    targets = {_norm(a) for a in aliases}
    for index, header in enumerate(headers):
        if _norm(header) in targets:
            return index
    if required:
        raise ValueError(f"missing column: {'/'.join(aliases)}")
    return None


def _cell(row: list[Any], index: int | None) -> Any:
    if index is None or index >= len(row):
        return None
    return row[index]


def _currency_at(row: list[Any], headers: list[Any], index: int | None) -> str:
    """DEGIRO leaves the currency in an unnamed column right after the price."""
    if index is None:
        return "EUR"
    for candidate in (index + 1, index + 2):
        if candidate >= len(row):
            continue
        value = str(row[candidate] or "").strip().upper()
        if len(value) == 3 and value.isalpha() and value in _STATIC_FX_TO_EUR:
            return value
    return "EUR"


def _aggregate(transactions: list[dict[str, Any]]) -> list[Holding]:
    positions: dict[str, dict[str, Any]] = {}
    for trade in transactions:
        symbol = str(trade.get("symbol") or "").strip().upper()
        quantity = trade.get("quantity")
        if not symbol or quantity is None or quantity == 0:
            continue
        state = positions.setdefault(
            symbol,
            {
                "quantity": 0.0,
                "cost_native": 0.0,
                "currency": trade.get("currency") or "EUR",
                "name": trade.get("name") or symbol,
                "last_price_eur": None,
                "last_price_native": None,
            },
        )
        price = trade.get("price_native")
        price_eur = trade.get("price_eur")
        if quantity > 0:
            state["quantity"] += quantity
            if price:
                state["cost_native"] += quantity * price
            if price_eur:
                state["last_price_eur"] = price_eur
            if price:
                state["last_price_native"] = price
        else:
            sell = min(abs(quantity), state["quantity"])
            if state["quantity"] > 0:
                state["cost_native"] *= (state["quantity"] - sell) / state["quantity"]
            state["quantity"] -= sell
            if price_eur:
                state["last_price_eur"] = price_eur
            if price:
                state["last_price_native"] = price

    holdings: list[Holding] = []
    for symbol, state in positions.items():
        quantity = round(state["quantity"], 6)
        if quantity <= 0:
            continue
        average = (
            state["cost_native"] / quantity if quantity and state["cost_native"] else None
        )
        last_eur = state["last_price_eur"]
        holdings.append(
            Holding(
                symbol=symbol,
                quantity=quantity,
                average_price=average,
                currency=str(state["currency"]).upper(),
                market_value_eur=(
                    round(quantity * last_eur, 2) if last_eur else None
                ),
                name=str(state["name"]),
                group="imported",
            )
        )
    holdings.sort(key=lambda h: (h.market_value_eur or 0.0), reverse=True)
    return holdings


def parse_degiro(headers: list[Any], rows: list[list[Any]]) -> LedgerResult:
    i_date = _index(headers, "date")
    i_product = _index(headers, "product")
    i_isin = _index(headers, "isin")
    i_qty = _index(headers, "quantity", required=True)
    i_price = _index(headers, "price", required=True)
    i_value_eur = _index(headers, "value eur", "valueeur", "value")
    transactions: list[dict[str, Any]] = []
    used = 0
    for row in rows:
        quantity = number(_cell(row, i_qty))
        price = number(_cell(row, i_price))
        if not quantity or price is None:
            continue
        symbol = str(_cell(row, i_isin) or "").strip().upper()
        name = str(_cell(row, i_product) or "").strip()
        if not symbol:
            symbol = _norm(name).upper()[:32]
        value_eur = number(_cell(row, i_value_eur))
        price_eur = None
        if value_eur and quantity:
            price_eur = abs(value_eur) / abs(quantity)
        transactions.append(
            {
                "symbol": symbol,
                "name": name,
                "quantity": quantity,
                "price_native": price,
                "price_eur": price_eur,
                "currency": _currency_at(row, headers, i_price),
                "date": _cell(row, i_date),
            }
        )
        used += 1
    holdings = _aggregate(transactions)
    notes = [
        "DEGIRO exports no ticker; symbols are ISINs (apply a symbol map if needed)",
        "valuation is the last traded price, not a live quote",
    ]
    return LedgerResult(
        holdings=holdings,
        fmt="degiro",
        rows_read=len(rows),
        rows_used=used,
        notes=notes,
    )


def parse_xtb(headers: list[Any], rows: list[list[Any]]) -> LedgerResult:
    i_type = _index(headers, "type", required=True)
    i_ticker = _index(headers, "ticker symbol", "ticker", required=True)
    i_note = _index(headers, "note", "comment")
    i_value = _index(headers, "value", "amount")
    i_shares = _index(headers, "shares", "volume")
    i_gross = _index(headers, "gross amount")
    i_ccy = _index(headers, "transaction currency", "currency")
    transactions: list[dict[str, Any]] = []
    used = 0
    for row in rows:
        kind = str(_cell(row, i_type) or "").strip().lower()
        if "buy" in kind or "purchase" in kind:
            direction = 1
        elif "sell" in kind or "sale" in kind:
            direction = -1
        else:
            continue
        note = str(_cell(row, i_note) or "")
        match = _XTB_TRADE.search(note)
        quantity = number(_cell(row, i_shares))
        if match and (quantity is None or quantity == 0):
            quantity = number(match.group(2))
        if match and match.group(3) and quantity and "/" not in str(_cell(row, i_shares)):
            quantity = quantity  # numerator already; denominator is the parent order
        price = number(match.group(4)) if match else None
        if price is None and quantity:
            gross = number(_cell(row, i_gross))
            cash = number(_cell(row, i_value))
            price = (abs(gross or cash or 0.0) / quantity) or None
        if not quantity or quantity <= 0 or price is None:
            continue
        currency = str(_cell(row, i_ccy) or "EUR").strip().upper()
        rate = _STATIC_FX_TO_EUR.get(currency, 1.0)
        transactions.append(
            {
                "symbol": str(_cell(row, i_ticker) or "").strip().upper(),
                "name": str(_cell(row, i_ticker) or ""),
                "quantity": direction * quantity,
                "price_native": price,
                "price_eur": price * rate,
                "currency": currency,
                "date": _cell(row, 0),
            }
        )
        used += 1
    holdings = _aggregate(transactions)
    notes = [
        "XTB trades come from Cash operations comments (OPEN/CLOSE BUY/SELL)",
        "valuation is the last traded price, not a live quote",
    ]
    return LedgerResult(
        holdings=holdings,
        fmt="xtb",
        rows_read=len(rows),
        rows_used=used,
        notes=notes,
    )


def read_xlsx_table(path: Path) -> tuple[list[Any], list[list[Any]]]:
    import pandas as pd

    try:
        sheets = pd.read_excel(path, sheet_name=None, header=None)
    except ImportError as exc:
        raise ValueError(
            "Excel ledgers need openpyxl: py -3.12 -m pip install openpyxl"
        ) from exc
    if not sheets:
        return [], []
    chosen = next(
        (frame for name, frame in sheets.items() if "cash" in str(name).lower()),
        next(iter(sheets.values())),
    )
    raw = chosen.fillna("").values.tolist()
    # XTB puts four metadata rows above the header; find the header line.
    header_row = 0
    for index, row in enumerate(raw[:12]):
        keys = {_norm(cell) for cell in row}
        if {"type", "tickersymbol"} <= keys or {"type", "ticker"} <= keys:
            header_row = index
            break
    if header_row >= len(raw):
        return [], []
    return list(raw[header_row]), [list(r) for r in raw[header_row + 1 :]]


def load_ledger(path: str | Path, fmt: str = "auto") -> LedgerResult:
    """Parse a DEGIRO/XTB ledger file. Raises ValueError on an unknown shape."""
    source = Path(path)
    suffix = source.suffix.lower()
    if suffix in (".xlsx", ".xls"):
        headers, rows = read_xlsx_table(source)
        detected = "xtb" if fmt == "auto" else fmt
    elif suffix in (".csv", ".txt"):
        text = source.read_text(encoding="utf-8-sig", errors="replace")
        headers, rows = read_csv_table(text)
        detected = detect_format(headers) if fmt == "auto" else fmt
    else:
        raise ValueError(f"unsupported ledger format: {source.suffix}")

    if not headers:
        raise ValueError("empty ledger: no header row found")
    if detected == "degiro":
        return parse_degiro(headers, rows)
    if detected == "xtb":
        return parse_xtb(headers, rows)
    raise ValueError(
        "unrecognised ledger: use the generic loader or pass --format degiro|xtb"
    )


def load_symbol_map(path: str | Path | None) -> dict[str, str]:
    if not path:
        return {}
    data = json.loads(Path(path).read_text(encoding="utf-8"))
    if not isinstance(data, dict):
        raise ValueError("symbol map must be a JSON object")
    return {str(k).strip().upper(): str(v).strip().upper() for k, v in data.items()}


def apply_symbol_map(holdings: list[Holding], mapping: dict[str, str]) -> list[Holding]:
    if not mapping:
        return holdings
    for holding in holdings:
        mapped = mapping.get(holding.symbol.upper())
        if mapped:
            holding.symbol = mapped
    return holdings
