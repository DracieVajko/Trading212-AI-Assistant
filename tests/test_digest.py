"""Tests for the one-page daily digest (offline)."""

from __future__ import annotations

import json
import sqlite3
from pathlib import Path

from investment_engine.reporting import digest


def _analysis() -> dict:
    return {
        "run_id": "run1",
        "brief_metadata": {"recon_status": "PASS", "stance": "- Portfolio stance: **HOLD**"},
        "market_regime": {
            "regime": "NEUTRAL", "confidence": 0.5,
            "implications": {"portfolio_action": "NORMAL_DCA", "message": "Continue DCA"},
        },
        "portfolio_rows": [
            {"display_symbol": "AAPL", "signal": "HOLD", "market_value": 300.0,
             "weight": 60.0, "pnl_pct": 1.2},
            {"display_symbol": "MSFT", "signal": "BUY", "market_value": 200.0,
             "weight": 40.0, "pnl_pct": -0.5},
        ],
        "monitoring_items": [
            {"display": "AAPL", "presentation": "HOLD", "triggers": "weight 60%", "urgency": 70},
        ],
        "earnings_7d": {"in_window": [], "next_after": {"display": "AAPL", "date": "2027-01-28", "status": "estimated"}},
    }


def test_build_digest_sections() -> None:
    result = digest.build_digest(
        _analysis(),
        orders=[{"mode": "live", "symbol": "AAPL", "side": "BUY", "quantity": 1,
                 "status": "PLACED", "broker_order_id": "x"}],
    )
    assert result["run_id"] == "run1"
    assert result["recon_status"] == "PASS"
    assert "HOLD" in result["stance"]
    assert result["holdings"][0]["symbol"] == "AAPL"
    assert result["orders"][0]["status"] == "PLACED"
    text = digest.render_markdown(result)
    assert "Daily digest" in text
    assert "Orders executed" in text
    assert "AAPL" in text


def test_collect_orders_latest_session(tmp_path: Path) -> None:
    db = tmp_path / "audit_live.db"
    conn = sqlite3.connect(db)
    conn.execute(
        "CREATE TABLE order_intents (id INTEGER PRIMARY KEY, session_date TEXT, "
        "symbol TEXT, side TEXT, quantity REAL, order_type TEXT, status TEXT, "
        "broker_order_id TEXT, created_at TEXT)"
    )
    conn.execute(
        "INSERT INTO order_intents (session_date,symbol,side,quantity,order_type,status,created_at) "
        "VALUES ('2026-12-05','AAPL','BUY',1,'MARKET','PLACED','2026-12-05T10:00:00')"
    )
    conn.commit()
    conn.close()
    rows = digest.collect_orders(live_db=db, demo_db=tmp_path / "missing.db")
    assert len(rows) == 1
    assert rows[0]["mode"] == "live"
    assert rows[0]["symbol"] == "AAPL"


def test_write_digest(tmp_path: Path) -> None:
    result = digest.build_digest(_analysis())
    paths = digest.write_digest(result, tmp_path, date="2026-12-05")
    assert paths["markdown"].is_file()
    assert paths["json"].is_file()
    assert json.loads(paths["json"].read_text(encoding="utf-8"))["run_id"] == "run1"


def test_cli_writes_digest(tmp_path: Path) -> None:
    from scripts import digest as cli

    analysis = tmp_path / "analysis.json"
    analysis.write_text(json.dumps(_analysis()), encoding="utf-8")
    out = tmp_path / "digest"
    code = cli.main(["--analysis", str(analysis), "--out", str(out), "--date", "2026-12-05"])
    assert code == 0
    assert (out / "digest_2026-12-05.md").is_file()
