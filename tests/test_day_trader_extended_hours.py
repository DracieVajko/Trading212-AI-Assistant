"""23/5 trading sessions + extended-hours entry (overnight/early/late)."""

from __future__ import annotations

from datetime import datetime, time, timedelta, timezone
from zoneinfo import ZoneInfo

import pytest

from investment_engine.day_trader import extended_entry, market_hours, planning
from investment_engine.day_trader.state import write_json

ET = ZoneInfo("America/New_York")


def _utc(y, mo, d, h, mi=0):
    return datetime(y, mo, d, h, mi, tzinfo=timezone.utc)


def test_overnight_sunday_evening_carries_monday_trade_date():
    info = market_hours.session_info(_utc(2026, 12, 7, 2, 0))  # Sun 21:00 EST
    assert info["session"] == "overnight"
    assert info["is_trading"] and not info["is_core"]
    assert str(info["trade_date"]) == "2026-12-07"
    assert info["anchor_et"] == datetime(2026, 12, 6, 21, 0, tzinfo=ET)


def test_overnight_after_midnight_same_trade_date():
    info = market_hours.session_info(_utc(2026, 12, 7, 7, 0))  # Mon 02:00 EST
    assert info["session"] == "overnight"
    assert str(info["trade_date"]) == "2026-12-07"
    assert info["anchor_et"] == datetime(2026, 12, 6, 21, 0, tzinfo=ET)


def test_evening_pause_and_weekend_closure():
    pause = market_hours.session_info(_utc(2026, 12, 8, 1, 0))  # Mon 20:00 EST
    assert pause["session"] == "pause" and not pause["is_trading"]
    weekend = market_hours.session_info(_utc(2026, 12, 12, 1, 0))  # Fri 20:00 EST
    assert weekend["session"] == "closed" and not weekend["is_trading"]
    sunday_day = market_hours.session_info(_utc(2026, 12, 13, 18, 0))  # Sun 13:00 EST
    assert sunday_day["session"] == "closed"


def test_core_and_early_sessions():
    core = market_hours.session_info(_utc(2026, 12, 7, 15, 0))  # Mon 10:00 EST
    assert core["session"] == "core" and core["is_core"]
    assert core["anchor_et"] == datetime(2026, 12, 7, 9, 30, tzinfo=ET)
    early = market_hours.session_info(_utc(2026, 12, 7, 12, 0))  # Mon 07:00 EST
    assert early["session"] == "early" and early["is_trading"] and not early["is_core"]


def _bar(hh, mm, c, day=6):
    return {"ts": datetime(2026, 12, day, hh, mm, tzinfo=ET),
            "o": c, "h": c + 1, "l": c - 1, "c": c, "v": 1000}


def test_extended_entry_triggers_on_range_breakout():
    info = market_hours.session_info(_utc(2026, 12, 7, 2, 25))  # Sun 21:25 EST
    bars = [_bar(21, 0, 100), _bar(21, 5, 100), _bar(21, 10, 100), _bar(21, 15, 102)]
    out = extended_entry.evaluate_bars("TEST", bars, info, _utc(2026, 12, 7, 2, 25))
    assert out["status"] == "triggered"
    assert out["opening_range"]["high"] == 101.0
    assert out["price"] == 102.0


def test_extended_entry_waits_while_range_forms():
    info = market_hours.session_info(_utc(2026, 12, 7, 2, 10))  # Sun 21:10 EST
    out = extended_entry.evaluate_bars("TEST", [_bar(21, 0, 100)], info, _utc(2026, 12, 7, 2, 10))
    assert out["status"] == "waiting"


def test_extended_ticket_is_risk_sized():
    entry = {"symbol": "TEST", "status": "triggered", "session": "overnight",
             "time": "21:15", "price": 102.0,
             "opening_range": {"high": 101.0, "low": 99.0, "minutes": 15}}
    ticket = extended_entry.build_ticket(entry, cash_usd=10_000, max_loss_eur=5.0)
    assert ticket is not None
    # stop = midpoint 100, risk/share = 2 -> risk qty 2.5 (< cash qty 98.03)
    assert ticket["quantity"] == 2.5
    assert ticket["stop_price"] == 100.0
    assert ticket["target_price"] == 104.0


def test_planning_uses_extended_entry_outside_core(tmp_path, monkeypatch):
    from investment_engine.day_trader.config import DayTraderConfig
    from investment_engine.day_trader.runner import ToolResult

    state = tmp_path / "state"
    trader = state / "trader"
    trader.mkdir(parents=True)
    write_json(trader / "watchlist.json", {"hits": [{"symbol": "TEST"}]})

    def fake_runner(path, args, *a, **k):
        return ToolResult(ok=True, exit_code=0,
                          payload={"status": "waiting", "symbol": "TEST"})

    monkeypatch.setattr(market_hours, "session_info", lambda now, *a: {
        "market": "US", "session": "overnight", "trade_date": "2026-12-07",
        "anchor_et": datetime(2026, 12, 6, 21, 0, tzinfo=ET),
        "is_trading": True, "is_core": False})
    monkeypatch.setattr(extended_entry, "evaluate_symbol", lambda sym: {
        "symbol": "TEST", "status": "triggered", "session": "overnight",
        "time": "21:15", "price": 102.0,
        "opening_range": {"high": 101.0, "low": 99.0, "minutes": 15}})

    cfg = DayTraderConfig()
    cfg.budget.max_loss_per_trade = 5.0
    payload = planning.run_planning(
        cfg, runner=fake_runner, state_root=state, cash_usd=10_000.0)
    assert payload["plan_status"] == "PLANNED"
    assert payload["plan_symbol"] == "TEST"
    assert payload["tickets"]["TEST"]["quantity"] == 2.5

def test_market_for_symbol_suffixes():
    assert market_hours.market_for_symbol("AAPL") == "US"
    assert market_hours.market_for_symbol("^GSPC") == "US"
    assert market_hours.market_for_symbol("SAP.DE") == "XETRA"
    assert market_hours.market_for_symbol("ASML.AS") == "EURONEXT_AS"
    assert market_hours.market_for_symbol("MC.PA") == "EURONEXT_PA"
    assert market_hours.market_for_symbol("IBE.MC") == "EURONEXT_MC"
    assert market_hours.market_for_symbol("VWS.CO") == "NASDAQ_CPH"
    assert market_hours.market_for_symbol("VOD.L") == "LSE"
    assert market_hours.market_for_symbol("0700.HK") == "HKEX"


def test_xetra_lse_copenhagen_boundaries_winter():
    # Monday 2026-12-07, CET = UTC+1, London = GMT.
    assert market_hours.session_info(_utc(2026, 12, 7, 8, 0), "XETRA")["is_trading"]
    assert not market_hours.session_info(_utc(2026, 12, 7, 7, 59), "XETRA")["is_trading"]
    assert market_hours.session_info(_utc(2026, 12, 7, 8, 0), "LSE")["is_trading"]
    cph_close = market_hours.session_info(_utc(2026, 12, 7, 16, 0), "NASDAQ_CPH")
    assert not cph_close["is_trading"]  # 17:00 CET close (exclusive)


def test_hkex_lunch_break():
    assert market_hours.session_info(_utc(2026, 12, 7, 1, 30), "HKEX")["session"] == "morning"
    midday = market_hours.session_info(_utc(2026, 12, 7, 4, 30), "HKEX")
    assert midday["session"] == "break" and not midday["is_trading"]
    assert market_hours.session_info(_utc(2026, 12, 7, 5, 0), "HKEX")["session"] == "afternoon"


def test_next_open_converts_to_user_local_time():
    info = market_hours.session_info(_utc(2026, 12, 12, 12, 0), "XETRA")  # Saturday
    assert "2026-12-14T09:00" in info["next_open_market"]
    assert "2026-12-14 09:00" in info["next_open_user_local"]  # CET == Berlin offset


def test_describe_shows_market_and_bratislava_times():
    line = market_hours.describe("0700.HK", _utc(2026, 12, 7, 1, 30))
    assert "HKEX" in line
    assert "09:30" in line  # Hong Kong open
    assert "02:30" in line  # same instant in Bratislava (CET)


def test_us_session_info_keeps_anchor_et_compat():
    info = market_hours.session_info(_utc(2026, 12, 7, 15, 0))
    assert info["market"] == "US" and info["is_core"]
    assert info["anchor_et"] == datetime(2026, 12, 7, 9, 30, tzinfo=ET)
    assert info["anchor_local"] == info["anchor_et"]
