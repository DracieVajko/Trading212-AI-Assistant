"""Execution guard for day-trader orders."""

from __future__ import annotations

from dataclasses import dataclass, field
from pathlib import Path
from typing import Any

KILL_SWITCH = "KILL_SWITCH"


@dataclass
class GuardDecision:
    allowed: bool
    reasons: list[str] = field(default_factory=list)


def evaluate(
    intent: dict[str, Any],
    config: Any,
    env: dict[str, str],
    recon_status: str = "UNKNOWN",
    account_currency: str = "EUR",
    kill_switch_path: str | Path | None = None,
    daily_orders: int = 0,
    daily_loss: float = 0.0,
    allowed_symbols: set[str] | None = None,
) -> GuardDecision:
    reasons: list[str] = []
    exec_cfg = getattr(config, "execution", None)
    if exec_cfg is None:
        return GuardDecision(False, ["no execution config"])

    if not getattr(exec_cfg, "enabled", False):
        reasons.append("execution disabled in config")
    env_name = getattr(exec_cfg, "environment", "demo")
    side = str(intent.get("side", "")).upper()
    if env_name == "demo":
        if env.get("T212_DEMO_ORDER_ENABLED") != "1" and env.get("T212_ORDER_ENABLED") != "1":
            reasons.append("T212_DEMO_ORDER_ENABLED not set")
    else:
        if env.get("T212_LIVE_ORDER_ENABLED") != "1":
            reasons.append("T212_LIVE_ORDER_ENABLED not set")
    if env.get("T212_ORDER_ENV", "") != env_name:
        reasons.append("environment mismatch")
    if env_name == "live":
        if env.get("T212_LIVE_ACK") != "I_UNDERSTAND_LIVE_TRADING":
            reasons.append("live ack env missing")
        if env.get("T212_LIVE_ACK") != getattr(exec_cfg, "live_ack", ""):
            reasons.append("live ack mismatch")
        live_buy_auto = bool(getattr(exec_cfg, "live_buy_auto_approve", False))
        if side == "SELL" and getattr(exec_cfg, "auto_approve", False) and not live_buy_auto:
            reasons.append("auto_approve forbidden in live mode")
        if side == "BUY" and getattr(exec_cfg, "auto_approve", False) and not live_buy_auto:
            reasons.append("live buy auto-approve not enabled")
    if getattr(exec_cfg, "auto_approve", False) is False and not bool(intent.get("manual_approval")):
        # Unattended runs must not place orders unless explicitly auto-approved.
        # Live trades may be auto-approved when live_buy_auto_approve is set.
        if not (env_name == "live" and getattr(exec_cfg, "live_buy_auto_approve", False)):
            reasons.append("auto_approve is false and no manual approval")

    ks = Path(kill_switch_path) if kill_switch_path else None
    if ks is not None and ks.exists():
        reasons.append("kill switch present")

    if str(recon_status).upper() != "PASS":
        reasons.append(f"reconciliation {recon_status}")

    if account_currency.upper() != "EUR":
        reasons.append(f"account currency {account_currency} not supported")

    if side not in [s.upper() for s in getattr(exec_cfg, "allowed_sides", [])]:
        reasons.append(f"side {side} not allowed")

    unlimited = bool(getattr(exec_cfg, "unlimited", False)) and env_name == "demo"

    try:
        notional = float(intent.get("notional", 0) or 0)
    except (TypeError, ValueError):
        notional = 0.0
    if not unlimited and notional > float(getattr(exec_cfg, "max_order_eur", 0) or 0):
        reasons.append(f"order notional {notional:.2f} exceeds cap")
    sell_cap = float(getattr(exec_cfg, "max_sell_eur", 100.0) or 0.0)
    # 0 disables the extra sell cap: the position itself is the limit.
    if side == "SELL" and sell_cap > 0 and notional > sell_cap:
        reasons.append(f"sell notional {notional:.2f} exceeds sell cap {sell_cap:.2f}")

    # Dust guard: a tiny order costs more in spread than it earns. Financial
    # minimum, so a percentage trim cannot degenerate into a 5 EUR ticket.
    min_order = float(getattr(exec_cfg, "min_order_eur", 0.0) or 0.0)
    if not unlimited and min_order > 0 and 0 < notional < min_order - 0.005:
        reasons.append(f"order notional {notional:.2f} below minimum {min_order:.2f}")

    if not unlimited and daily_orders >= int(getattr(exec_cfg, "max_daily_orders", 0) or 0):
        reasons.append("daily order limit reached")
    if not unlimited and daily_loss >= float(getattr(config.budget, "max_daily_loss", 0) or 0):
        reasons.append("daily loss limit reached")

    symbol = str(intent.get("symbol", "")).upper()
    if allowed_symbols is not None and symbol not in {s.upper() for s in allowed_symbols}:
        reasons.append(f"symbol {symbol} not in allowed set")

    # Deduplicate reasons while preserving order.
    seen: set[str] = set()
    unique: list[str] = []
    for r in reasons:
        if r not in seen:
            seen.add(r)
            unique.append(r)
    return GuardDecision(allowed=not unique, reasons=unique)
