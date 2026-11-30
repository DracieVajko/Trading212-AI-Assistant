"""Tests for the demo rebalance gate (offline, no broker)."""

from __future__ import annotations

import os

import pytest

from investment_engine.portfolio import rebalance


def _delta(symbol="AAPL", side="BUY", status="ok", delta=1):
    return {"symbol": symbol, "side": side, "status": status, "delta": delta, "delta_value_eur": 50.0}


def test_demo_disabled_by_default(monkeypatch) -> None:
    monkeypatch.delenv("T212_REBALANCE_DEMO", raising=False)
    called: list = []
    results = rebalance.execute_demo([_delta()], order_fn=lambda *a, **k: called.append(a) or {"ok": True})
    assert called == []
    assert results[0]["executed"] is False
    assert results[0]["reason"] == "demo_disabled"


def test_demo_enabled_calls_order_fn(monkeypatch) -> None:
    monkeypatch.setenv("T212_REBALANCE_DEMO", "1")
    called: list = []

    def order_fn(symbol, side, quantity, price):
        called.append((symbol, side, quantity))
        return {"ok": True, "reason": "placed"}

    results = rebalance.execute_demo([_delta()], order_fn=order_fn)
    assert called == [("AAPL", "BUY", 1)]
    assert results[0]["executed"] is True
    assert results[0]["reason"] == "placed"


def test_demo_skips_non_ok(monkeypatch) -> None:
    monkeypatch.setenv("T212_REBALANCE_DEMO", "1")
    called: list = []
    results = rebalance.execute_demo([_delta(status="skip_band")], order_fn=lambda *a, **k: called.append(a) or {"ok": True})
    assert called == []
    assert results[0]["executed"] is False
    assert results[0]["reason"] == "not_ok"


def test_demo_records_failure(monkeypatch) -> None:
    monkeypatch.setenv("T212_REBALANCE_DEMO", "1")
    results = rebalance.execute_demo([_delta()], order_fn=lambda *a, **k: {"ok": False, "reason": "guard_blocked"})
    assert results[0]["executed"] is False
    assert results[0]["reason"] == "guard_blocked"


def test_demo_no_broker_import() -> None:
    import inspect

    src = inspect.getsource(rebalance)
    imports = [line for line in src.splitlines() if line.strip().startswith(("import ", "from "))]
    joined = "\n".join(imports)
    assert "order_ledger" not in joined
    assert "t212_orders" not in joined
    assert "broker" not in joined
    assert "secrets" not in joined
