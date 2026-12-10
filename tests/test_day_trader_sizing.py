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
        "cash_buffer_pct": 10.0,
        "max_position_pct": 20.0,
        "max_order_usd": 48.88,
        "min_order_usd": 5,
        "max_loss_per_trade_usd": 5.0,
        "min_reward_risk": 1.0,
    }
    config.update(overrides)
    return config


def test_sizes_fractional_to_real_cash() -> None:
    order = sizing.size_fractional(_plan(), _config(), 48.88)
    qty = float(order["qty"])
    assert 0.2 < qty < 0.3
    assert qty * 182.27 <= 48.88
    assert order["order_class"] == "bracket"
    assert order["stop_loss_stop_price"] == "180.56"
    assert order["take_profit_limit_price"] == "183.98"


def test_respects_max_loss_when_cash_is_large() -> None:
    order = sizing.size_fractional(_plan(), _config(max_order_usd=100000), 5000.0)
    qty = float(order["qty"])
    # max loss 5 / risk 1.71 = 2.92 shares is the binding limit here
    assert qty * 1.71 <= 5.0 + 1e-9


def test_refuses_without_cash() -> None:
    with pytest.raises(sizing.SizingRefusal, match="free cash"):
        sizing.size_fractional(_plan(), _config(), 0.0)


def test_refuses_when_buffer_eats_cash() -> None:
    with pytest.raises(sizing.SizingRefusal, match="buffer"):
        sizing.size_fractional(_plan(), _config(cash_buffer_pct=100.0), 48.88)


def test_refuses_below_minimum_order() -> None:
    with pytest.raises(sizing.SizingRefusal, match="minimum"):
        sizing.size_fractional(_plan(), _config(min_order_usd=1000), 48.88)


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
    payload = sizing.write_orders(_plan(), _config(), 48.88, path=path)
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
