"""US equity trading sessions under the 23/5 schedule (from 2026-12-06).

NYSE Arca and Nasdaq now trade nearly continuously, Sunday 21:00 ET to
Friday 20:00 ET, with a one-hour pause (20:00-21:00 ET) each weekday evening:

===================  ======================  ==========================
session              ET hours                opens with
===================  ======================  ==========================
overnight            21:00-04:00             continuous (no auction)
early                04:00-09:30             Early Open Auction (04:00)
core                 09:30-16:00             Core Open Auction (09:30)
late                 16:00-20:00             continuous
===================  ======================  ==========================

Trade-date rule (both venues): trades from 21:00 ET to midnight carry the
*next* business day's trade date; after midnight they carry the current date.
The core session keeps the official 09:30 open / 16:00 close auctions, so a
core-anchored opening range remains meaningful; extended sessions have no
auction, so their range anchor is the session open itself.

Weekends: trading ends Friday 20:00 ET and resumes Sunday 21:00 ET.
US holidays are not modelled here - on a holiday between Mon-Thu the
overnight session still starts at 21:00 ET that evening, which this module
treats as the next business day.
"""

from __future__ import annotations

from datetime import datetime, time, timedelta, timezone
from zoneinfo import ZoneInfo

ET = ZoneInfo("America/New_York")

SESSIONS = ("overnight", "early", "core", "late")


def _next_business_day(day) -> "datetime.date":
    nxt = day + timedelta(days=1)
    while nxt.weekday() >= 5:
        nxt += timedelta(days=1)
    return nxt


def session_info(now_utc: datetime) -> dict:
    """Session classification for an instant (aware UTC or ET).

    Returns {session, trade_date, anchor_et, is_trading, is_core} where
    ``anchor_et`` is the aware ET datetime of the current session's open
    (None when not trading) and ``trade_date`` follows the 23/5 rule.
    """
    local = now_utc.astimezone(ET) if now_utc.tzinfo else now_utc.replace(tzinfo=ET)
    today = local.date()
    t = local.time()
    weekday = today.weekday()  # Mon=0 .. Sun=6

    def _at(day, hhmm: time) -> datetime:
        return datetime.combine(day, hhmm, tzinfo=ET)

    # Weekend closure: Friday 20:00 ET -> Sunday 21:00 ET.
    if weekday == 5 or (weekday == 4 and t >= time(20, 0)) or (weekday == 6 and t < time(21, 0)):
        return {"session": "closed", "trade_date": today, "anchor_et": None,
                "is_trading": False, "is_core": False}

    # Daily pause 20:00-21:00 ET (Mon-Thu; Friday is the weekend closure).
    if time(20, 0) <= t < time(21, 0):
        return {"session": "pause", "trade_date": today, "anchor_et": None,
                "is_trading": False, "is_core": False}

    # Overnight 21:00-04:00. Before midnight the trade date is the next
    # business day; after midnight it is the current day.
    if t >= time(21, 0) or t < time(4, 0):
        if t >= time(21, 0):
            trade_date = _next_business_day(today)
            anchor_day = today
        else:
            trade_date = today
            anchor_day = today - timedelta(days=1)
        return {"session": "overnight", "trade_date": trade_date,
                "anchor_et": _at(anchor_day, time(21, 0)),
                "is_trading": True, "is_core": False}

    if t < time(9, 30):
        return {"session": "early", "trade_date": today,
                "anchor_et": _at(today, time(4, 0)), "is_trading": True, "is_core": False}
    if t < time(16, 0):
        return {"session": "core", "trade_date": today,
                "anchor_et": _at(today, time(9, 30)), "is_trading": True, "is_core": True}
    return {"session": "late", "trade_date": today,
            "anchor_et": _at(today, time(16, 0)), "is_trading": True, "is_core": False}


def is_trading(now_utc: datetime) -> bool:
    return bool(session_info(now_utc)["is_trading"])


def is_core(now_utc: datetime) -> bool:
    return bool(session_info(now_utc)["is_core"])
