"""Advisory target-position rebalance computation.

This module never places orders, never imports a broker, the order ledger or
secrets. It only computes deltas and renders a report.
"""

from __future__ import annotations

from typing import Any


def compute_deltas(
    target_weights: dict[str, float],
    positions: dict[str, dict[str, Any]],
    prices: dict[str, float],
    cash_eur: float,
    total_equity_eur: float,
    config: dict[str, Any] | None = None,
) -> list[dict[str, Any]]:
    config = config or {}
    band_pct = float(config.get("band_pct", 1.0))
    min_ticket = float(config.get("min_ticket_eur", 1.0))
    cash_reserve_pct = float(config.get("cash_reserve_pct", 5.0))
    max_position_pct = float(config.get("max_position_pct", 50.0))
    sell_cap = float(config.get("sell_cap_eur", 100.0))

    results: list[dict[str, Any]] = []
    reserved_cash = total_equity_eur * cash_reserve_pct / 100.0
    available_cash = max(0.0, cash_eur - reserved_cash)
    spent = 0.0

    for symbol, target_weight in target_weights.items():
        symbol = str(symbol).upper()
        price = prices.get(symbol)
        if price is None or price <= 0:
            results.append({"symbol": symbol, "status": "skip_no_price", "delta": 0})
            continue
        current_qty = float((positions.get(symbol) or {}).get("quantity", 0.0))
        current_value = current_qty * price
        current_weight = (current_value / total_equity_eur * 100.0) if total_equity_eur else 0.0
        target_qty = int(round(float(target_weight) * total_equity_eur / price))
        delta = target_qty - int(current_qty)
        delta_value = abs(delta) * price

        if abs(float(target_weight) * 100.0 - current_weight) < band_pct:
            results.append({"symbol": symbol, "status": "skip_band", "delta": delta,
                            "current_qty": current_qty, "target_qty": target_qty})
            continue
        if delta_value < min_ticket:
            results.append({"symbol": symbol, "status": "skip_min_ticket", "delta": delta,
                            "current_qty": current_qty, "target_qty": target_qty})
            continue
        if delta < 0 and delta_value > sell_cap:
            results.append({"symbol": symbol, "status": "skip_sell_cap", "delta": delta,
                            "current_qty": current_qty, "target_qty": target_qty})
            continue
        if delta > 0 and (delta * price + spent) > available_cash:
            results.append({"symbol": symbol, "status": "skip_no_cash", "delta": delta,
                            "current_qty": current_qty, "target_qty": target_qty})
            continue
        if target_qty * price / total_equity_eur * 100.0 > max_position_pct and total_equity_eur:
            results.append({"symbol": symbol, "status": "skip_max_position", "delta": delta,
                            "current_qty": current_qty, "target_qty": target_qty})
            continue
        if delta > 0:
            spent += delta * price
        results.append(
            {
                "symbol": symbol,
                "status": "ok",
                "delta": delta,
                "current_qty": current_qty,
                "target_qty": target_qty,
                "delta_value_eur": delta_value,
                "side": "BUY" if delta > 0 else ("SELL" if delta < 0 else "HOLD"),
            }
        )
    return results


def render_markdown(deltas: list[dict[str, Any]]) -> str:
    lines = [
        "# Target-position rebalance (advisory)",
        "",
        "| Symbol | Current | Target | Delta | Side | Status |",
        "|---|---|---|---|---|---|",
    ]
    for row in deltas:
        lines.append(
            f"| {row['symbol']} | {row.get('current_qty', 0)} | {row.get('target_qty', 0)} | "
            f"{row.get('delta', 0)} | {row.get('side', '-')} | {row['status']} |"
        )
    lines.extend(["", "_Advisory only — never executed._"])
    return "\n".join(lines)


def demo_enabled() -> bool:
    import os

    return os.getenv("T212_REBALANCE_DEMO", "").strip() == "1"


def execute_demo(
    deltas: list[dict[str, Any]],
    order_fn,
) -> list[dict[str, Any]]:
    """Execute ok deltas via an injected order function.

    Contract: ``order_fn(symbol, side, quantity, price)`` MUST enforce the
    existing order guard, ledger, 100 EUR sell cap, one-order-per-symbol+side/day
    and GTC exits before any broker call. This module never imports a broker
    and cannot verify that contract itself; callers are responsible.

    Returns a copy of ``deltas`` annotated with ``executed`` and ``reason``.
    """
    out: list[dict[str, Any]] = []
    if not demo_enabled():
        for row in deltas:
            annotated = dict(row)
            annotated["executed"] = False
            annotated["reason"] = "demo_disabled"
            out.append(annotated)
        return out
    for row in deltas:
        annotated = dict(row)
        if row.get("status") != "ok":
            annotated["executed"] = False
            annotated["reason"] = "not_ok"
            out.append(annotated)
            continue
        side = row.get("side", "HOLD")
        quantity = int(row.get("delta", 0))
        price = float(row.get("delta_value_eur", 0.0)) / max(abs(quantity), 1)
        try:
            result = order_fn(row["symbol"], side, quantity, price)
        except Exception as exc:
            result = {"ok": False, "reason": type(exc).__name__}
        annotated["executed"] = bool(result.get("ok", False))
        annotated["reason"] = str(result.get("reason", "unknown"))
        out.append(annotated)
    return out


def live_enabled() -> bool:
    import os

    return (
        os.getenv("T212_LIVE_ORDER_ENABLED", "").strip() == "1"
        and os.getenv("T212_LIVE_ACK", "").strip() == "I_UNDERSTAND_LIVE_TRADING"
        and os.getenv("T212_LIVE_BUY_AUTO_APPROVE", "").strip() == "1"
    )


def execute_live(
    deltas: list[dict[str, Any]],
    order_fn,
) -> list[dict[str, Any]]:
    """Execute ok deltas via an injected order function on the LIVE account.

    Contract: ``order_fn(symbol, side, quantity, price)`` MUST enforce the
    existing order guard, ledger, 100 EUR sell cap, one-order-per-symbol+side/day
    and GTC exits before any broker call. This module never imports a broker
    and cannot verify that contract itself; callers are responsible.

    Live is gated by three env flags (T212_LIVE_ORDER_ENABLED=1,
    T212_LIVE_ACK=I_UNDERSTAND_LIVE_TRADING,
    T212_LIVE_BUY_AUTO_APPROVE=1). Without all three, nothing executes.
    """
    out: list[dict[str, Any]] = []
    if not live_enabled():
        for row in deltas:
            annotated = dict(row)
            annotated["executed"] = False
            annotated["reason"] = "live_disabled"
            out.append(annotated)
        return out
    for row in deltas:
        annotated = dict(row)
        if row.get("status") != "ok":
            annotated["executed"] = False
            annotated["reason"] = "not_ok"
            out.append(annotated)
            continue
        side = row.get("side", "HOLD")
        quantity = int(row.get("delta", 0))
        price = float(row.get("delta_value_eur", 0.0)) / max(abs(quantity), 1)
        try:
            result = order_fn(row["symbol"], side, quantity, price)
        except Exception as exc:
            result = {"ok": False, "reason": type(exc).__name__}
        annotated["executed"] = bool(result.get("ok", False))
        annotated["reason"] = str(result.get("reason", "unknown"))
        out.append(annotated)
    return out
