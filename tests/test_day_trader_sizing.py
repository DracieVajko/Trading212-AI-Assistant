"""Fractional cash-aware sizing for T212 tickets."""

from __future__ import annotations

import json
from pathlib import Path

import pytest

from investment_engine.day_trader import sizing


def _plan(**overrides) -> dict:
    plan = {
        "symbol": "CHTR",
        "setup": "orb",
        "date": "2026-12-10",
        "entry": 182.27,
        "stop": 180.56,
        "target": 183.98,
    }
    plan.update(overrides)
    return plan


def _config(**overrides) -> dict:
    config = {
        "budget": 5047.0,
        "cash_buffer_pct": 0.0,
        "max_position_pct": 100.0,
        "max_order_usd": 100.0,
        "min_order_usd": 5,
        "max_loss_per_trade_usd": 5.0,
        "min_reward_risk": 1.0,
    }
    config.update(overrides)
    return config


def test_sizes_whole_shares_for_brackets() -> None:
    plan = _plan(symbol="PCG", entry=14.43, stop=13.90, target=14.96)
    order = sizing.size_fractional(plan, _config(), 100.0)
    qty = float(order["qty"])
    assert qty == 6  # cash bound: 100 / 14.43 = 6.93 -> 6 whole shares
    assert qty * 14.43 <= 100.0
    assert order["order_class"] == "bracket"
    assert order["stop_loss_stop_price"] == "13.90"
    assert order["take_profit_limit_price"] == "14.96"


def test_quantity_is_a_whole_number_string() -> None:
    plan = _plan(symbol="PCG", entry=14.43, stop=13.90, target=14.96)
    order = sizing.size_fractional(plan, _config(), 100.0)
    assert "." not in order["qty"]


def test_fractional_market_order_when_under_one_share() -> None:
    # CHTR at 182.27: 100 cash buys 0.5486 shares. Pending orders need whole
    # shares, so the ticket falls back to a plain fractional market order.
    order = sizing.size_fractional(_plan(), _config(), 100.0)
    assert float(order["qty"]) == pytest.approx(0.5486)
    assert "order_class" not in order
    assert "stop_loss_stop_price" not in order
    assert order["plan"]["bracket"] is False


def test_respects_max_loss_when_cash_is_large() -> None:
    order = sizing.size_fractional(_plan(), _config(max_order_usd=100000), 5000.0)
    qty = float(order["qty"])
    assert qty * 1.71 <= 5.0 + 1e-9


def test_refuses_without_cash() -> None:
    with pytest.raises(sizing.SizingRefusal, match="free cash"):
        sizing.size_fractional(_plan(), _config(), 0.0)


def test_refuses_when_buffer_eats_cash() -> None:
    with pytest.raises(sizing.SizingRefusal, match="buffer"):
        sizing.size_fractional(_plan(), _config(cash_buffer_pct=100.0), 48.88)


def test_refuses_below_minimum_order() -> None:
    plan = _plan(symbol="PCG", entry=14.43, stop=13.90, target=14.96)
    with pytest.raises(sizing.SizingRefusal, match="minimum"):
        sizing.size_fractional(plan, _config(min_order_usd=1000), 20.0)


def test_refuses_bad_plan_geometry() -> None:
    with pytest.raises(sizing.SizingRefusal, match="not below"):
        sizing.size_fractional(_plan(stop=190.0), _config(), 48.88)
    with pytest.raises(sizing.SizingRefusal, match="not above"):
        sizing.size_fractional(_plan(target=170.0), _config(), 48.88)


def test_refuses_low_reward_risk() -> None:
    with pytest.raises(sizing.SizingRefusal, match="reward:risk"):
        sizing.size_fractional(_plan(target=182.5), _config(), 48.88)


def test_write_orders_shape(tmp_path: Path) -> None:
    path = tmp_path / "trader" / "orders.json"
    payload = sizing.write_orders(_plan(), _config(max_order_usd=1000), 500.0, path=path)
    saved = json.loads(path.read_text(encoding="utf-8"))
    assert saved == payload
    assert saved["status"] == "proposed"
    assert saved["created_by"] == "portfolio-assistant-sizing"
    order = saved["orders"][0]
    assert order["symbol"] == "CHTR"
    assert order["side"] == "buy"
    assert order["type"] == "market"
    assert order["time_in_force"] == "day"
    assert order["plan"]["max_loss"] <= 5.0


def test_ticket_keeps_entry_price_and_notional() -> None:
    from investment_engine.day_trader import execute as ex

    ticket = {
        "ticker": "CHTR_US_EQ",
        "side": "BUY",
        "quantity": 0.5,
        "entry_price": 182.0,
        "plan": {"entry": 182.0, "stop": 180.0, "target": 184.0},
    }
    norm = ex.normalize_ticket("CHTR", ticket, {"CHTR": "CHTR_US_EQ"})
    assert norm["entry_price"] == 182.0
    # No explicit notional: qty x plan entry, so the caps see a real value.
    assert norm["notional"] == pytest.approx(91.0)


def test_min_order_guard_blocks_dust() -> None:
    from investment_engine.day_trader.broker.guard import evaluate

    class Exec:
        enabled = True
        environment = "demo"
        auto_approve = True
        max_order_eur = 10000.0
        max_sell_eur = 0.0
        min_order_eur = 5.0
        max_daily_orders = 1000
        allowed_sides = ["BUY", "SELL"]
        unlimited = False

    class Budget:
        max_daily_loss = 1000.0

    class Cfg:
        execution = Exec()
        budget = Budget()

    env = {"T212_DEMO_ORDER_ENABLED": "1", "T212_ORDER_ENV": "demo"}
    dust = evaluate({"symbol": "CHTR", "side": "SELL", "notional": 4.0}, Cfg(), env, "PASS", "EUR")
    assert not dust.allowed
    assert any("below minimum" in reason for reason in dust.reasons)

    ok = evaluate({"symbol": "CHTR", "side": "SELL", "notional": 40.0}, Cfg(), env, "PASS", "EUR")
    assert ok.allowed


def test_sell_cap_zero_means_no_cap() -> None:
    from investment_engine.day_trader.broker.guard import evaluate

    class Exec:
        enabled = True
        environment = "demo"
        auto_approve = True
        max_order_eur = 10000.0
        max_sell_eur = 0.0
        min_order_eur = 5.0
        max_daily_orders = 1000
        allowed_sides = ["BUY", "SELL"]
        unlimited = False

    class Budget:
        max_daily_loss = 1000.0

    class Cfg:
        execution = Exec()
        budget = Budget()

    env = {"T212_DEMO_ORDER_ENABLED": "1", "T212_ORDER_ENV": "demo"}
    decision = evaluate({"symbol": "CHTR", "side": "SELL", "notional": 500.0}, Cfg(), env, "PASS", "EUR")
    assert decision.allowed
