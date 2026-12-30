"""Config-driven demo/live execution: the correct branch actually trades."""

from __future__ import annotations

import sqlite3
from dataclasses import dataclass, field
from pathlib import Path

from investment_engine.day_trader import execute as ex


@dataclass
class Exec:
    enabled: bool = True
    environment: str = "demo"
    auto_approve: bool = True
    live_buy_auto_approve: bool = True
    max_order_eur: float = 10000.0
    max_sell_eur: float = 10000.0
    max_daily_orders: int = 1000
    allowed_sides: list = field(default_factory=lambda: ["BUY", "SELL"])
    live_ack: str = "I_UNDERSTAND_LIVE_TRADING"
    unlimited: bool = True
    demo_enabled: bool = True
    live_enabled: bool = True


@dataclass
class Budget:
    account_currency: str = "EUR"
    max_daily_loss: float = 1000.0


@dataclass
class Cfg:
    execution: Exec = field(default_factory=Exec)
    budget: Budget = field(default_factory=Budget)


class FakeClient:
    def __init__(self, environment: str) -> None:
        self.environment = environment
        self.orders: list[tuple] = []
        self.exits: list[tuple] = []

    def place_market_order(self, symbol, qty):
        self.orders.append((symbol, qty))
        return {"id": f"ord-{len(self.orders)}"}

    def place_stop_order(self, symbol, qty, price, **kwargs):
        self.exits.append(("stop", symbol, qty, price))
        return {"id": "stop"}

    def place_limit_order(self, symbol, qty, price, **kwargs):
        self.exits.append(("limit", symbol, qty, price))
        return {"id": "limit"}

    def get_positions(self):
        return {"items": []}


DEMO_ENV = {
    "T212_ORDER_ENV": "demo",
    "T212_DEMO_ORDER_ENABLED": "1",
    "T212_DEMO_ALLOW_UNVERIFIED_RECON": "1",
}
LIVE_ENV = {
    "T212_ORDER_ENV": "live",
    "T212_LIVE_ORDER_ENABLED": "1",
    "T212_LIVE_ACK": "I_UNDERSTAND_LIVE_TRADING",
}

TICKET = {
    "ticker": "AAPL_US_EQ",
    "side": "BUY",
    "quantity": 1,
    "notional": 10.0,
    "reason": "wiring test",
}


def _run(tmp_path: Path, client: FakeClient, env: dict, recon, cfg=None):
    # Match the account-isolation guard: live must not use the demo-named audit DB.
    db_name = "audit_live.db" if client.environment == "live" else "audit.db"
    return ex.execute_demo_plan(
        cfg or Cfg(),
        TICKET,
        client,
        env,
        db_path=str(tmp_path / db_name),
        history_mode=client.environment,
        recon_status=recon,
    )


def test_demo_places_order_even_when_global_env_says_live(tmp_path, monkeypatch) -> None:
    monkeypatch.setenv("T212_ORDER_ENV", "live")
    client = FakeClient("demo")
    result = _run(tmp_path, client, DEMO_ENV, None)
    assert result["status"] == "PLACED"
    assert client.orders == [("AAPL_US_EQ", 1.0)]


def test_live_places_order_with_explicit_env_and_real_recon(tmp_path, monkeypatch) -> None:
    monkeypatch.setenv("T212_ORDER_ENV", "demo")  # global mismatch must not win
    client = FakeClient("live")
    cfg = Cfg(execution=Exec(environment="live"))
    result = _run(tmp_path, client, LIVE_ENV, "PASS", cfg)
    assert result["status"] == "PLACED"
    assert client.orders == [("AAPL_US_EQ", 1.0)]


def test_live_blocks_and_records_reason_when_recon_unknown(tmp_path) -> None:
    client = FakeClient("live")
    cfg = Cfg(execution=Exec(environment="live"))
    result = _run(tmp_path, client, LIVE_ENV, "UNKNOWN", cfg)
    assert result["status"] == "BLOCKED"
    assert "reconciliation UNKNOWN" in result["reasons"]
    assert client.orders == []

    conn = sqlite3.connect(str(tmp_path / "audit_live.db"))
    try:
        events = conn.execute(
            "SELECT event, payload_json FROM order_events"
        ).fetchall()
    finally:
        conn.close()
    assert events and events[-1][0] == "blocked"
    assert "reconciliation UNKNOWN" in events[-1][1]


def test_live_blocks_when_kill_switch_env_missing(tmp_path) -> None:
    client = FakeClient("live")
    cfg = Cfg(execution=Exec(environment="live"))
    env = {"T212_ORDER_ENV": "live", "T212_LIVE_ORDER_ENABLED": "0", "T212_LIVE_ACK": ""}
    result = _run(tmp_path, client, env, "PASS", cfg)
    assert result["status"] == "BLOCKED"
    assert client.orders == []


def test_client_mismatch_is_a_visible_block(tmp_path) -> None:
    client = FakeClient("live")
    result = ex.execute_demo_plan(
        Cfg(), TICKET, client, DEMO_ENV,
        db_path=str(tmp_path / "audit.db"), history_mode="demo",
    )
    assert result["status"] == "BLOCKED"
    assert "client is not demo" in result["reasons"]
    assert client.orders == []


def test_branch_execution_enabled_matrix(monkeypatch) -> None:
    monkeypatch.setenv("T212_LIVE_ORDER_ENABLED", "1")
    monkeypatch.setenv("T212_LIVE_ACK", "I_UNDERSTAND_LIVE_TRADING")
    cfg = Cfg()

    assert ex.branch_execution_enabled("both", cfg, "demo", True) is True
    assert ex.branch_execution_enabled("both", cfg, "live", True) is True
    assert ex.branch_execution_enabled("demo", cfg, "live", True) is False
    assert ex.branch_execution_enabled("live", cfg, "demo", True) is False
    assert ex.branch_execution_enabled("both", cfg, "demo", False) is False

    cfg.execution.demo_enabled = False
    assert ex.branch_execution_enabled("both", cfg, "demo", True) is False
    assert ex.branch_execution_enabled("both", cfg, "live", True) is True

    cfg.execution.live_enabled = False
    assert ex.branch_execution_enabled("both", cfg, "live", True) is False


def test_live_preflight_recon_uses_canonical_function(monkeypatch) -> None:
    from investment_engine import fetching
    from investment_engine.portfolio import broker_first

    monkeypatch.setattr(fetching, "fetch_t212_data", lambda settings: {"status": "ok"})
    monkeypatch.setattr(
        broker_first, "reconcile_from_t212_data", lambda data, **kwargs: "PASS"
    )
    assert ex.live_preflight_recon() == "PASS"


def test_live_preflight_recon_is_fail_closed(monkeypatch) -> None:
    from investment_engine import fetching

    monkeypatch.setattr(fetching, "fetch_t212_data", lambda settings: {"status": "failed"})
    assert ex.live_preflight_recon() == "UNKNOWN"
