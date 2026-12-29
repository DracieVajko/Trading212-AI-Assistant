"""Trading sessions for every market this project scans or holds.

US equities trade 23/5 since 2026-12-06 (NYSE Arca + Nasdaq): Sun 21:00 ET
to Fri 20:00 ET with a daily 20:00-21:00 ET pause, across overnight
(21:00-04:00), early (04:00-09:30), core (09:30-16:00) and late
(16:00-20:00) sessions. Other markets keep their regular exchange hours
(Euronext/XETRA 09:00-17:30 local, LSE 08:00-16:30 London, Nasdaq Copenhagen
09:00-17:00, HKEX split session with a lunch break, ...).

All instants are handled in UTC and reported in the market's timezone plus
the user's local timezone (Europe/Bratislava by default), so session
boundaries can be read at a glance. Holidays are not modelled: a weekday
holiday still looks like a trading day here (the core auctions simply will
not run), matching the previous behaviour of the vendored tools.
"""

from __future__ import annotations

from datetime import datetime, time, timedelta, timezone
from zoneinfo import ZoneInfo

ET = ZoneInfo("America/New_York")
USER_TZ = ZoneInfo("Europe/Bratislava")

#: market id -> (timezone, [(session name, open, close), ...] local times)
_GENERIC_MARKETS: dict[str, dict] = {
    "XETRA": {"tz": "Europe/Berlin", "suffixes": (".DE",),
              "sessions": [("main", time(9, 0), time(17, 30))]},
    "EURONEXT_AS": {"tz": "Europe/Amsterdam", "suffixes": (".AS",),
                    "sessions": [("main", time(9, 0), time(17, 30))]},
    "EURONEXT_PA": {"tz": "Europe/Paris", "suffixes": (".PA",),
                    "sessions": [("main", time(9, 0), time(17, 30))]},
    "EURONEXT_MC": {"tz": "Europe/Madrid", "suffixes": (".MC",),
                    "sessions": [("main", time(9, 0), time(17, 30))]},
    "EURONEXT_BR": {"tz": "Europe/Brussels", "suffixes": (".BR",),
                    "sessions": [("main", time(9, 0), time(17, 30))]},
    "NASDAQ_CPH": {"tz": "Europe/Copenhagen", "suffixes": (".CO",),
                   "sessions": [("main", time(9, 0), time(17, 0))]},
    "LSE": {"tz": "Europe/London", "suffixes": (".L",),
            "sessions": [("main", time(8, 0), time(16, 30))]},
    "HKEX": {"tz": "Asia/Hong_Kong", "suffixes": (".HK",),
             "sessions": [("morning", time(9, 30), time(12, 0)),
                          ("afternoon", time(13, 0), time(16, 0))]},
    "TSX": {"tz": "America/Toronto", "suffixes": (".TO",),
            "sessions": [("main", time(9, 30), time(16, 0))]},
    "TSE": {"tz": "Asia/Tokyo", "suffixes": (".T",),
            "sessions": [("morning", time(9, 0), time(11, 30)),
                         ("afternoon", time(12, 30), time(15, 30))]},
    "SIX": {"tz": "Europe/Zurich", "suffixes": (".SW",),
            "sessions": [("main", time(9, 0), time(17, 30))]},
}

_TZ_BY_SUFFIX = {
    suffix: market_id
    for market_id, meta in _GENERIC_MARKETS.items()
    for suffix in meta["suffixes"]
}

MARKET_IDS = ("US", *_GENERIC_MARKETS)


def market_tz(market: str) -> ZoneInfo:
    market_id = str(market or "US").upper()
    if market_id == "US":
        return ET
    return ZoneInfo(_GENERIC_MARKETS[market_id]["tz"])


def market_for_symbol(symbol: str) -> str:
    """Exchange id for a Yahoo-style symbol (suffix) or bare US ticker."""
    text = str(symbol or "").strip().upper()
    if text.startswith("^"):
        return "US"
    for suffix, market_id in _TZ_BY_SUFFIX.items():
        if text.endswith(suffix) and len(text) > len(suffix):
            return market_id
    return "US"


def _aware(now: datetime) -> datetime:
    return now if now.tzinfo else now.replace(tzinfo=timezone.utc)


def _fmt_local(dt: datetime | None) -> str | None:
    return dt.astimezone(USER_TZ).strftime("%Y-%m-%d %H:%M %Z") if dt else None


def _next_business_day(day):
    nxt = day + timedelta(days=1)
    while nxt.weekday() >= 5:
        nxt += timedelta(days=1)
    return nxt


def _next_open_generic(now_utc: datetime, tz: ZoneInfo, sessions: list) -> datetime:
    local = now_utc.astimezone(tz)
    day = local.date()
    for offset in range(0, 8):
        candidate_day = day + timedelta(days=offset)
        if candidate_day.weekday() >= 5:
            continue
        for _name, open_t, _close_t in sessions:
            candidate = datetime.combine(candidate_day, open_t, tzinfo=tz)
            if candidate > local:
                return candidate
    return datetime.combine(day, sessions[0][1], tzinfo=tz)


def _generic_info(now_utc: datetime, market_id: str) -> dict:
    meta = _GENERIC_MARKETS[market_id]
    tz = ZoneInfo(meta["tz"])
    local = now_utc.astimezone(tz)
    day = local.date()
    sessions = meta["sessions"]
    trading = False
    session_name = "closed"
    anchor = None
    if day.weekday() < 5:
        for name, open_t, close_t in sessions:
            if open_t <= local.time() < close_t:
                trading = True
                session_name = name
                anchor = datetime.combine(day, open_t, tzinfo=tz)
                break
        if not trading:
            opens_today = any(local.time() < open_t for _n, open_t, _c in sessions)
            session_name = "break" if opens_today else "closed"
    nxt = _next_open_generic(now_utc, tz, sessions)
    return {
        "market": market_id,
        "session": session_name,
        "trade_date": day if day.weekday() < 5 else _next_business_day(day) if day.weekday() == 4 else day,
        "anchor_et": anchor,
        "anchor_local": anchor,
        "anchor_user_local": _fmt_local(anchor),
        "is_trading": trading,
        "is_core": trading,
        "market_now": local.isoformat(),
        "user_local_now": _fmt_local(local),
        "next_open_market": nxt.isoformat(),
        "next_open_user_local": _fmt_local(nxt),
        "next_open_utc": nxt.astimezone(timezone.utc).isoformat(),
    }


def _us_info(now_utc: datetime) -> dict:
    local = now_utc.astimezone(ET)
    today = local.date()
    t = local.time()

    def _at(day, hhmm: time) -> datetime:
        return datetime.combine(day, hhmm, tzinfo=ET)

    # Weekend closure: Friday 20:00 ET -> Sunday 21:00 ET.
    if today.weekday() == 5 or (today.weekday() == 4 and t >= time(20, 0)) or (today.weekday() == 6 and t < time(21, 0)):
        # Next open: Sunday 21:00 ET (or Monday 21:00 if Friday just closed
        # is handled by scanning forward to the next Sunday).
        day = today
        while True:
            if day.weekday() == 6:
                nxt = _at(day, time(21, 0))
                if nxt > local:
                    break
            day += timedelta(days=1)
        return {"market": "US", "session": "closed", "trade_date": today,
                "anchor_et": None, "anchor_local": None, "anchor_user_local": None,
                "is_trading": False, "is_core": False,
                "market_now": local.isoformat(), "user_local_now": _fmt_local(local),
                "next_open_market": nxt.isoformat(),
                "next_open_user_local": _fmt_local(nxt),
                "next_open_utc": nxt.astimezone(timezone.utc).isoformat()}

    # Daily pause 20:00-21:00 ET (Mon-Thu; Friday handled above).
    if time(20, 0) <= t < time(21, 0):
        nxt = _at(today, time(21, 0))
        return {"market": "US", "session": "pause", "trade_date": today,
                "anchor_et": None, "anchor_local": None, "anchor_user_local": None,
                "is_trading": False, "is_core": False,
                "market_now": local.isoformat(), "user_local_now": _fmt_local(local),
                "next_open_market": nxt.isoformat(),
                "next_open_user_local": _fmt_local(nxt),
                "next_open_utc": nxt.astimezone(timezone.utc).isoformat()}

    if t >= time(21, 0) or t < time(4, 0):
        if t >= time(21, 0):
            trade_date = _next_business_day(today)
            anchor_day = today
        else:
            trade_date = today
            anchor_day = today - timedelta(days=1)
        anchor = _at(anchor_day, time(21, 0))
        session, is_core = "overnight", False
    elif t < time(9, 30):
        trade_date = today
        anchor = _at(today, time(4, 0))
        session, is_core = "early", False
    elif t < time(16, 0):
        trade_date = today
        anchor = _at(today, time(9, 30))
        session, is_core = "core", True
    else:
        trade_date = today
        anchor = _at(today, time(16, 0))
        session, is_core = "late", False

    # Next open after this session closes (same ET day or the 20:00 pause end).
    close_today = _at(today, time(20, 0))
    nxt = _at(today, time(21, 0)) if local < close_today else _next_open_generic(
        now_utc, ET, [("overnight", time(21, 0), time(23, 59))])
    return {"market": "US", "session": session, "trade_date": trade_date,
            "anchor_et": anchor, "anchor_local": anchor,
            "anchor_user_local": _fmt_local(anchor),
            "is_trading": True, "is_core": is_core,
            "market_now": local.isoformat(), "user_local_now": _fmt_local(local),
            "next_open_market": nxt.isoformat(),
            "next_open_user_local": _fmt_local(nxt),
            "next_open_utc": nxt.astimezone(timezone.utc).isoformat()}


def session_info(now_utc: datetime, market: str = "US") -> dict:
    """Session classification for an instant on one market.

    Keys: market, session, trade_date, anchor_et/anchor_local (session open
    in the market timezone), anchor_user_local + user_local_now +
    next_open_user_local (Europe/Bratislava renderings), market_now,
    next_open_market, next_open_utc, is_trading, is_core.
    """
    now_utc = _aware(now_utc)
    market_id = str(market or "US").upper()
    if market_id == "US":
        return _us_info(now_utc)
    if market_id in _GENERIC_MARKETS:
        return _generic_info(now_utc, market_id)
    raise ValueError(f"unknown market {market!r} (choose: {', '.join(MARKET_IDS)})")


def describe(symbol_or_market: str, now_utc: datetime | None = None) -> str:
    """One-line human summary: market time and your local time side by side."""
    now_utc = _aware(now_utc or datetime.now(timezone.utc))
    text = str(symbol_or_market or "").upper()
    market_id = text if text in MARKET_IDS else market_for_symbol(text)
    info = session_info(now_utc, market_id)
    local_now = now_utc.astimezone(USER_TZ)
    state = info["session"]
    if info["is_trading"]:
        return (f"{market_id}: {state} | market {info['market_now']} | "
                f"you {local_now:%Y-%m-%d %H:%M %Z} | "
                f"next open {info['next_open_user_local']}")
    return (f"{market_id}: {state} (next open {info['next_open_market']} = "
            f"{info['next_open_user_local']}; you {local_now:%Y-%m-%d %H:%M %Z})")


def is_trading(now_utc: datetime, market: str = "US") -> bool:
    return bool(session_info(now_utc, market)["is_trading"])


def is_core(now_utc: datetime, market: str = "US") -> bool:
    return bool(session_info(now_utc, market)["is_core"])
