"""Profit-taking trim tickets.

Builds SELL tickets for held positions whose unrealized profit exceeds a
threshold: trim a share of the position, capped in EUR per order. The proceeds
stay as cash, so the next buy (this run or a later one) can use them. This is
pure planning - the guarded execution layer decides whether anything is placed.

Rows are the shape of ``branches.demo_position_rows``: symbol, quantity,
value_eur, pnl_eur.
"""

from __future__ import annotations

from typing import Any


def _f(value: Any, default: float = 0.0) -> float:
    try:
        return float(value)
    except (TypeError, ValueError):
        return default


def build_trim_tickets(
    rows: list[dict[str, Any]],
    *,
    profit_pct: float = 10.0,
    trim_pct: float = 30.0,
    max_order_eur: float = 150.0,
    min_order_eur: float = 10.0,
) -> dict[str, dict[str, Any]]:
    """Return {base_symbol: SELL ticket} for positions worth trimming.

    Rows of the same symbol are aggregated first (several lots of one stock are
    one position for this purpose). A position is trimmed only when its
    unrealized profit is at least ``profit_pct``; the sold value is
    ``trim_pct`` of it, capped at ``max_order_eur`` and skipped below
    ``min_order_eur``.
    """
    totals: dict[str, dict[str, float]] = {}
    for row in rows or []:
        if not isinstance(row, dict):
            continue
        symbol = str(row.get("symbol") or "").strip().upper()
        qty = _f(row.get("quantity"))
        value = _f(row.get("value_eur"))
        pnl = _f(row.get("pnl_eur"))
        if not symbol or qty <= 0 or value <= 0:
            continue
        agg = totals.setdefault(symbol, {"quantity": 0.0, "value_eur": 0.0, "pnl_eur": 0.0})
        agg["quantity"] += qty
        agg["value_eur"] += value
        agg["pnl_eur"] += pnl

    tickets: dict[str, dict[str, Any]] = {}
    for symbol, agg in totals.items():
        qty = agg["quantity"]
        value = agg["value_eur"]
        pnl = agg["pnl_eur"]
        cost = value - pnl
        if cost <= 0:
            continue
        gain_pct = pnl / cost * 100.0
        if gain_pct < profit_pct:
            continue
        price = value / qty
        if price <= 0:
            continue
        sell_value = min(value * trim_pct / 100.0, max_order_eur)
        if sell_value < min_order_eur:
            continue
        sell_qty = min(qty, sell_value / price)
        if sell_qty <= 0:
            continue
        tickets[symbol] = {
            "ticker": symbol,
            "side": "SELL",
            "quantity": round(sell_qty, 8),
            "entry_price": round(price, 6),
            "reason": (
                f"profit trim: +{gain_pct:.1f}% >= {profit_pct:g}%; "
                f"trim {trim_pct:g}% capped at {max_order_eur:g} EUR per order"
            ),
        }
    return tickets
