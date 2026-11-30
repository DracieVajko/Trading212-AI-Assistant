"""Tests for the live rebalance gate (offline, no broker)."""

from __future__ import annotations

import os

import pytest

from investment_engine.portfolio import rebalance


def _delta(symbol="AAPL", side="BUY", status="ok", delta=1):
    return {"symbol": symbol, "side": side, "status": status, "delta": delta, "delta_value_eur": 50.0}


def test_live_disabled_by_default(monkeypatch) -> None:
    for var in ("T212_LIVE_ORDER_ENABLED", "T212_LIVE_ACK", "T212_LIVE_BUY_AUTO_APPROVE"):
        monkeypatch.delenv(var, raising=False)
    called: list = []
    results = rebalance.execute_live([_delta()], order_fn=lambda *a, **k: called.append(a) or {"ok": True})
    assert called == []
    assert results[0]["executed"] is False
    assert results[0]["reason"] == "live_disabled"


def test_live_partial_env_refuses(monkeypatch) -> None:
    monkeypatch.setenv("T212_LIVE_ORDER_ENABLED", "1")
    monkeypatch.delenv("T212_LIVE_ACK", raising=False)
    monkeypatch.delenv("T212_LIVE_BUY_AUTO_APPROVE", raising=False)
    called: list = []
    results = rebalance.execute_live([_delta()], order_fn=lambda *a, **k: called.append(a) or {"ok": True})
    assert called == []
    assert results[0]["reason"] == "live_disabled"


def test_live_enabled_calls_order_fn(monkeypatch) -> None:
    monkeypatch.setenv("T212_LIVE_ORDER_ENABLED", "1")
    monkeypatch.setenv("T212_LIVE_ACK", "I_UNDERSTAND_LIVE_TRADING")
    monkeypatch.setenv("T212_LIVE_BUY_AUTO_APPROVE", "1")
    called: list = []

    def order_fn(symbol, side, quantity, price):
        called.append((symbol, side, quantity))
        return {"ok": True, "reason": "placed"}

    results = rebalance.execute_live([_delta()], order_fn=order_fn)
    assert called == [("AAPL", "BUY", 1)]
    assert results[0]["executed"] is True
    assert results[0]["reason"] == "placed"


def test_live_skips_non_ok(monkeypatch) -> None:
    monkeypatch.setenv("T212_LIVE_ORDER_ENABLED", "1")
    monkeypatch.setenv("T212_LIVE_ACK", "I_UNDERSTAND_LIVE_TRADING")
    monkeypatch.setenv("T212_LIVE_BUY_AUTO_APPROVE", "1")
    called: list = []
    results = rebalance.execute_live([_delta(status="skip_band")], order_fn=lambda *a, **k: called.append(a) or {"ok": True})
    assert called == []
    assert results[0]["reason"] == "not_ok"


def test_live_no_broker_import() -> None:
    import inspect

    src = inspect.getsource(rebalance)
    imports = [line for line in src.splitlines() if line.strip().startswith(("import ", "from "))]
    joined = "\n".join(imports)
    for forbidden in ("order_ledger", "t212_orders", "broker", "secrets"):
        assert forbidden not in joined
