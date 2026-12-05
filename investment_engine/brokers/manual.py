"""Manual holdings adapter: Excel/CSV/JSON input, no broker, no orders.

Useful for the broker-less general assistant and for users who only have a
broker statement export. Never sends an order and never reads secrets.
"""

from __future__ import annotations

import json
import re
from pathlib import Path
from typing import Any, Iterable

from investment_engine.brokers.base import (
    BrokerOrderError,
    BrokerSummary,
    Holding,
)

_ALIASES = {
    "symbol": ("symbol", "ticker", "instrument", "broker_symbol", "yahoo_symbol"),
    "quantity": ("quantity", "qty", "shares", "units", "amount"),
    "average_price": ("average_price", "avg_price", "averageprice", "avg_cost", "cost"),
    "currency": ("currency", "ccy", "instrument_currency"),
    "name": ("name", "company", "instrument_name"),
    "group": ("group", "sleeve", "pie", "bucket"),
    "price": ("price", "current_price", "last_price", "market_price"),
    "market_value": ("market_value", "value", "value_eur", "market_value_eur"),
}


def _norm_key(value: Any) -> str:
    return re.sub(r"[^a-z0-9]", "", str(value).lower())


def _pick(row: dict[str, Any], field: str) -> Any:
    targets = {_norm_key(key) for key in _ALIASES[field]}
    for candidate, value in row.items():
        if _norm_key(candidate) in targets:
            return value
    return None


def _to_float(value: Any) -> float | None:
    if value is None or value == "":
        return None
    try:
        return float(str(value).replace(",", "").strip())
    except (TypeError, ValueError):
        return None


def _normalize(rows: Iterable[dict[str, Any]]) -> list[Holding]:
    holdings: list[Holding] = []
    for row in rows:
        if not isinstance(row, dict):
            continue
        symbol = str(_pick(row, "symbol") or "").strip().upper()
        if not symbol:
            continue
        quantity = _to_float(_pick(row, "quantity")) or 0.0
        average_price = _to_float(_pick(row, "average_price"))
        price = _to_float(_pick(row, "price"))
        market_value = _to_float(_pick(row, "market_value"))
        if market_value is None and price is not None:
            market_value = price * quantity
        holdings.append(
            Holding(
                symbol=symbol,
                quantity=quantity,
                average_price=average_price,
                currency=str(_pick(row, "currency") or "EUR").strip().upper(),
                market_value_eur=market_value,
                name=str(_pick(row, "name") or ""),
                group=str(_pick(row, "group") or ""),
            )
        )
    return holdings


def load_holdings(path: str | Path, fmt: str = "auto") -> list[Holding]:
    """Load holdings from CSV, JSON or XLSX (XLSX needs openpyxl).

    ``fmt`` selects the parser: ``auto`` detects DEGIRO/XTB ledgers and falls
    back to the generic alias mapping; ``generic`` forces the alias mapping;
    ``degiro`` / ``xtb`` force the ledger parser.
    """
    source = Path(path)
    if not source.is_file():
        raise FileNotFoundError(f"holdings file not found: {source}")
    suffix = source.suffix.lower()
    if fmt in ("degiro", "xtb"):
        from investment_engine.brokers import ledger

        return ledger.load_ledger(source, fmt=fmt).holdings
    if suffix == ".json":
        payload = json.loads(source.read_text(encoding="utf-8"))
        rows = payload.get("holdings") if isinstance(payload, dict) else payload
        return _normalize(rows or [])
    if suffix == ".csv":
        from investment_engine.brokers import ledger

        text = source.read_text(encoding="utf-8-sig", errors="replace")
        headers, rows = ledger.read_csv_table(text)
        if not headers:
            return []
        detected = ledger.detect_format(headers) if fmt == "auto" else "generic"
        if detected in ("degiro", "xtb"):
            return ledger.load_ledger(source, fmt=detected).holdings
        records = [
            {header: row[index] for index, header in enumerate(headers) if index < len(row)}
            for row in rows
        ]
        return _normalize(records)
    if suffix in (".xlsx", ".xls"):
        try:
            import pandas as pd
        except ImportError as exc:  # pragma: no cover - pandas is core
            raise ValueError("pandas is required for Excel holdings") from exc
        from investment_engine.brokers import ledger

        try:
            headers, _ = ledger.read_xlsx_table(source)
        except Exception:
            headers = []
        detected = ledger.detect_format(headers) if headers else "generic"
        if fmt in ("degiro", "xtb"):
            detected = fmt
        if detected in ("degiro", "xtb"):
            return ledger.load_ledger(source, fmt=detected).holdings
        try:
            frame = pd.read_excel(source)
        except ImportError as exc:
            raise ValueError(
                "Excel holdings need openpyxl: py -3.12 -m pip install openpyxl"
            ) from exc
        return _normalize(frame.to_dict("records"))
    raise ValueError(f"unsupported holdings format: {source.suffix}")


class ManualBrokerAdapter:
    """Read-only adapter backed by a local holdings export."""

    name = "manual"
    supports_orders = False
    verification = "in-use"

    def __init__(
        self,
        holdings_path: str | Path | None = None,
        *,
        holdings: list[Holding] | None = None,
        cash_eur: float = 0.0,
    ) -> None:
        self._holdings = list(holdings or [])
        if holdings_path is not None:
            self._holdings = load_holdings(holdings_path)
        self._cash_eur = float(cash_eur or 0.0)

    def account_summary(self) -> BrokerSummary:
        invested = sum(h.market_value_eur or 0.0 for h in self._holdings)
        return BrokerSummary(
            broker=self.name,
            environment="manual",
            total_equity_eur=round(invested + self._cash_eur, 2),
            cash_eur=round(self._cash_eur, 2),
            positions=list(self._holdings),
            notes=["manual holdings; no broker connection, no order path"],
        )

    def positions(self) -> list[Holding]:
        return list(self._holdings)

    def order_history(self, limit: int = 100) -> list[dict[str, Any]]:
        return []

    def place_market_order(self, symbol: str, quantity: float, **kwargs: Any) -> dict[str, Any]:
        raise BrokerOrderError("manual adapter does not place orders")

    def place_bracket(
        self, symbol: str, quantity: float, stop: float, target: float, **kwargs: Any
    ) -> dict[str, Any]:
        raise BrokerOrderError("manual adapter does not place orders")

    def cancel(self, order_id: str) -> bool:
        raise BrokerOrderError("manual adapter does not place orders")
