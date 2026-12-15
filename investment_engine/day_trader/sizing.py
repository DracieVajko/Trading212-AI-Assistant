"""Cash-aware sizing for T212 day-trader tickets.

The vendored ``trader-budget/size.py`` sizes whole shares because its default
broker is Alpaca. T212 accepts fractional quantities for market orders, so a
small real account can take a correctly sized slice; pending orders (the
stop-loss / take-profit legs of a bracket) still take whole shares only.

The formulas are the vendor's, unchanged:
  qty = min(max_loss / risk_per_share,
            budget * max_position_pct / 100 / entry,
            available_cash / entry)
When at least one whole share fits, the ticket is a whole-share bracket
(protected). Otherwise it is a plain fractional market order without legs.

Never places an order. Returns the order dict written to ``trader/orders.json``
or a refusal with a reason.
"""

from __future__ import annotations

from datetime import datetime, timezone
from typing import Any

MIN_QTY = 0.0001
#: T212 rejects more than four decimal places ("invalid quantity precision 4").
QTY_DECIMALS = 4


class SizingRefusal(ValueError):
    """No order can be sized for this plan and cash level."""


def _f(value: Any, default: float = 0.0) -> float:
    try:
        return float(value)
    except (TypeError, ValueError):
        return default


def size_fractional(
    plan: dict[str, Any],
    config: dict[str, Any],
    cash_usd: float,
) -> dict[str, Any]:
    """Size one T212 bracket order from the plan and real cash (whole shares)."""
    entry = _f(plan.get("entry"))
    stop = _f(plan.get("stop"))
    target = _f(plan.get("target"))
    if entry <= 0 or stop <= 0 or target <= 0:
        raise SizingRefusal("plan is missing entry/stop/target")
    if stop >= entry:
        raise SizingRefusal(f"stop {stop} is not below entry {entry}")
    if target <= entry:
        raise SizingRefusal(f"target {target} is not above entry {entry}")

    risk = round(entry - stop, 6)
    reward = round(target - entry, 6)
    min_rr = _f(config.get("min_reward_risk"), 0.0)
    if min_rr and reward / risk < min_rr - 1e-9:
        raise SizingRefusal(
            f"reward:risk {reward / risk:.2f} is under the {min_rr:g} minimum"
        )

    cash = _f(cash_usd)
    if cash <= 0:
        raise SizingRefusal("no free cash on the account")

    buffer_pct = _f(config.get("cash_buffer_pct"), 0.0)
    buffer = round(cash * buffer_pct / 100.0, 2)
    available = max(round(cash - buffer, 2), 0.0)
    if available <= 0:
        raise SizingRefusal(
            f"free cash {cash:.2f} does not clear the {buffer_pct:g}% buffer"
        )

    limits: list[tuple[str, float]] = []
    max_loss = _f(config.get("max_loss_per_trade_usd"))
    if max_loss > 0:
        limits.append(("max loss", max_loss / risk))

    budget = _f(config.get("budget"), cash)
    cap_pct = _f(config.get("max_position_pct"))
    if cap_pct > 0:
        limits.append(("position cap", budget * cap_pct / 100.0 / entry))

    max_order = _f(config.get("max_order_usd"))
    if max_order > 0:
        limits.append(("max order", max_order / entry))

    limits.append(("cash", available / entry))

    bound_name, bound_qty = min(limits, key=lambda item: item[1])
    # T212 pending orders (the stop-loss / take-profit legs) take whole shares
    # only. When at least one whole share fits, the ticket is a whole-share
    # bracket; otherwise it is a plain fractional market order without legs.
    scale = 10 ** QTY_DECIMALS
    qty_frac = int(max(bound_qty, 0.0) * scale) / scale
    if qty_frac < MIN_QTY:
        raise SizingRefusal(f"{bound_name} allows no size at {entry:.2f} per share")
    bracket = qty_frac >= 1
    qty = float(int(qty_frac)) if bracket else qty_frac

    cost = round(qty * entry, 2)
    min_order = _f(config.get("min_order_usd"))
    if min_order and cost < min_order - 0.005:
        raise SizingRefusal(
            f"{qty:g} shares cost {cost:.2f}, under the {min_order:.2f} minimum"
        )

    symbol = str(plan.get("symbol") or "").upper()
    if not symbol:
        raise SizingRefusal("plan has no symbol")

    order: dict[str, Any] = {
        "symbol": symbol,
        "side": "buy",
        "qty": f"{qty:.4f}".rstrip("0").rstrip("."),
        "type": "market",
        "time_in_force": "day",
        "why": (
            f"opening-range breakout on {symbol}: {qty:g} shares, bound by "
            f"{bound_name} ({cost:.2f} of {cash:.2f} free cash)"
            + ("" if bracket else " (fractional: pending orders need whole shares, no bracket)")
        ),
        "plan": {
            "entry": entry,
            "stop": stop,
            "target": target,
            "risk_per_share": risk,
            "reward_risk": round(reward / risk, 2),
            "max_loss": round(qty * risk, 2),
            "cash_usd": round(cash, 2),
            "bracket": bracket,
        },
    }
    if bracket:
        order["order_class"] = "bracket"
        order["take_profit_limit_price"] = f"{target:.2f}"
        order["stop_loss_stop_price"] = f"{stop:.2f}"
    return order


def write_orders(
    plan: dict[str, Any],
    config: dict[str, Any],
    cash_usd: float,
    *,
    path,
) -> dict[str, Any]:
    """Size and write ``trader/orders.json``; the caller runs the risk check."""
    order = size_fractional(plan, config, cash_usd)
    payload = {
        "created_by": "portfolio-assistant-sizing",
        "created_at": datetime.now(timezone.utc).isoformat(),
        "status": "proposed",
        "note": (
            "Whole-share T212 bracket sizing from real free cash. Nothing is "
            "placed until the risk check passes and the execution layer runs."
        ),
        "source": (
            f"trader/plan.json ({order['symbol']} "
            f"{plan.get('setup', '')} {plan.get('date', '')})"
        ),
        "orders": [order],
    }
    import json

    from pathlib import Path

    target = Path(path)
    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_text(json.dumps(payload, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    return payload
