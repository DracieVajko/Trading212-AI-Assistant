"""Extended-hours opening-range entry for the 23/5 sessions.

The vendored trader-entry tool anchors its range to the 09:30 ET core open
and reports ``waiting`` outside the core session. During the overnight,
early and late sessions there is no opening auction to anchor to, so this
module evaluates the same idea against the current session's own open
(see market_hours.py): the first 15 minutes of the session define the
range, a later closed 5m bar closing above the range high triggers a buy.

The triggered result builds a ticket directly (stop at the range midpoint,
1R target, risk-sized quantity) in the shape execute_demo_tickets accepts,
so the vendor exit/time-machine chain - which assumes core-session bars -
is not involved.
"""

from __future__ import annotations

import logging
from datetime import datetime, timedelta, timezone
from typing import Any

from . import market_hours

logger = logging.getLogger(__name__)


def evaluate_bars(symbol: str, bars: list[dict[str, Any]], info: dict,
                  now_utc: datetime, *, or_minutes: int = 15) -> dict[str, Any]:
    """Pure ORB evaluation over normalised bars ({ts,o,h,l,c,v}, ET-aware)."""
    anchor = info.get("anchor_local") or info.get("anchor_et")
    tz_name = anchor.tzname() if anchor is not None else "ET"
    base = {
        "created_by": "portfolioai-extended-entry",
        "symbol": symbol.upper(),
        "setup": "orb",
        "side": "buy",
        "date": str(info.get("trade_date") or ""),
        "status": "waiting",
        "session": info.get("session", ""),
        "market": info.get("market", "US"),
        "interval": "5m",
        "or_minutes": or_minutes,
        "opening_range": None,
        "source": "yahoo-extended",
        "checked_at": now_utc.astimezone(timezone.utc).isoformat() if now_utc.tzinfo else now_utc.isoformat(),
    }
    if anchor is None:
        return {**base, "status": "no-data", "reason": "not in a trading session"}
    range_end = anchor + timedelta(minutes=or_minutes)
    rows = [b for b in bars if anchor <= b["ts"] < range_end]
    if now_utc.astimezone(anchor.tzinfo) < range_end:
        return {**base, "reason": f"{info.get('session')} range is still forming (sets at {range_end:%H:%M} {tz_name})"}
    if not rows:
        return {**base, "status": "no-data", "reason": "no bars for the session range"}
    high = max(float(b["h"]) for b in rows)
    low = min(float(b["l"]) for b in rows)
    base["opening_range"] = {"high": high, "low": low, "minutes": or_minutes}
    now_local = now_utc.astimezone(anchor.tzinfo)
    for bar in bars:
        if bar["ts"] < range_end:
            continue
        if bar["ts"] + timedelta(minutes=5) > now_local:
            continue  # still forming
        if float(bar["c"]) > high:
            return {
                **base,
                "status": "triggered",
                "time": bar["ts"].strftime("%H:%M"),
                "bar_start": bar["ts"].strftime("%H:%M"),
                "price": float(bar["c"]),
                "level": high,
                "reason": f"closed above the {info.get('session')} range high {high:.2f}",
            }
    return {**base, "reason": f"no close above the {info.get('session')} range high {high:.2f} yet"}


def fetch_bars(symbol: str, tz=None) -> list[dict[str, Any]]:
    """5m Yahoo bars (pre/post included), normalised to market-tz dicts."""
    import yfinance as yf

    frame = yf.Ticker(symbol).history(period="2d", interval="5m", prepost=True, auto_adjust=False)
    bars: list[dict[str, Any]] = []
    if frame is None:
        return bars
    target_tz = tz or market_hours.ET
    for ts, row in frame.iterrows():
        try:
            bars.append({
                "ts": ts.astimezone(target_tz),
                "o": float(row["Open"]), "h": float(row["High"]),
                "l": float(row["Low"]), "c": float(row["Close"]),
                "v": float(row.get("Volume", 0) or 0),
            })
        except (KeyError, TypeError, ValueError):
            continue
    return bars


def evaluate_symbol(symbol: str, now_utc: datetime | None = None) -> dict[str, Any]:
    """Fetch + evaluate one symbol in its market's current session. Never raises."""
    now_utc = now_utc or datetime.now(timezone.utc)
    market = market_hours.market_for_symbol(symbol)
    info = market_hours.session_info(now_utc, market)
    try:
        bars = fetch_bars(symbol, tz=market_hours.market_tz(market))
    except Exception as exc:  # fail soft: no extended entry, vendor path unaffected
        logger.debug("extended entry fetch failed for %s: %s", symbol, type(exc).__name__)
        return {"status": "no-data", "reason": f"fetch failed: {type(exc).__name__}"}
    return evaluate_bars(symbol, bars, info, now_utc)


def build_ticket(entry: dict[str, Any], *, cash_usd: float, max_loss_eur: float,
                 aggressiveness: int = 50) -> dict[str, Any] | None:
    """Risk-sized bracket ticket from a triggered extended entry, or None."""
    price = float(entry.get("price") or 0)
    rng = entry.get("opening_range") or {}
    high = float(rng.get("high") or 0)
    low = float(rng.get("low") or 0)
    if price <= 0 or high <= low:
        return None
    stop = round((high + low) / 2, 2)  # opening-range midpoint, like vendor or-mid
    risk = price - stop
    if risk <= 0:
        return None
    # Aggressiveness 0..100 scales risk budget (0.5x..1.5x) so aggressive
    # profiles take a bit more size on the same setup.
    aggr = max(0, min(100, int(aggressiveness or 50)))
    risk_mult = 0.5 + (aggr / 100.0)
    by_cash = max(float(cash_usd), 0.0) / price
    by_risk = max(float(max_loss_eur) * risk_mult, 0.0) / risk
    qty = int(min(by_cash, by_risk) * 10_000) / 10_000
    if qty <= 0:
        return None
    return {
        "symbol": str(entry.get("symbol") or "").upper(),
        "side": "BUY",
        "quantity": qty,
        "notional": round(qty * price, 2),
        "entry_price": price,
        "stop_price": stop,
        "target_price": round(price + risk, 2),  # 1R, mirroring the vendor planning default
        "reason": f"extended-hours ORB ({entry.get('session')}, aggr {aggr}) triggered at {entry.get('time')}",
        "extended_session": entry.get("session", ""),
    }
