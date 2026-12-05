"""Tests for the read-only broker shape probe (no numbers leave the process)."""

from __future__ import annotations

import json
from pathlib import Path

import pytest

from investment_engine.brokers.base import BrokerOrderError, BrokerSummary, Holding
from scripts import broker_smoke


class Stub:
    name = "stub"
    verification = "unverified"
    supports_orders = False
    environment = "paper"

    def configured(self) -> bool:
        return True

    def account_summary(self) -> BrokerSummary:
        return BrokerSummary(
            broker="stub",
            environment="paper",
            total_equity_eur=1234.56,
            cash_eur=78.9,
            positions=[Holding(symbol="AAPL", quantity=3, average_price=150.0)],
            notes=["native currency USD", "account 1234567"],
        )

    def positions(self) -> list[Holding]:
        return [Holding(symbol="AAPL", quantity=3, average_price=150.0)]

    def order_history(self, limit: int = 100) -> list[dict]:
        return [
            {
                "id": "o1",
                "symbol": "AAPL",
                "side": "buy",
                "quantity": 3,
                "filled_quantity": None,
                "type": "market",
                "status": "filled",
                "submitted_at": "2026-12-05T10:00:00Z",
            }
        ]


class Broken(Stub):
    def account_summary(self) -> BrokerSummary:
        raise BrokerOrderError("HTTP 401 for account 9876543")

    def positions(self) -> list[Holding]:
        raise BrokerOrderError("HTTP 401 for account 9876543")


def test_probe_reports_shape_not_values() -> None:
    report = broker_smoke.probe(Stub())
    assert report["verification"] == "unverified"
    assert report["configured"] is True
    summary = report["checks"]["account_summary"]
    assert summary["ok"] is True
    assert summary["positions"] == 1
    assert summary["with_average_price"] == 1
    assert summary["currencies"] == ["EUR"]
    assert "total_equity_eur" not in summary

    text = json.dumps(report)
    assert "1234.56" not in text
    assert "78.9" not in text
    assert "AAPL" not in text


def test_probe_can_include_symbols() -> None:
    report = broker_smoke.probe(Stub(), include_symbols=True)
    assert report["checks"]["positions"]["symbols"] == ["AAPL"]


def test_probe_redacts_failures() -> None:
    report = broker_smoke.probe(Broken())
    entry = report["checks"]["account_summary"]
    assert entry["ok"] is False
    assert entry["error"] == "BrokerOrderError"
    assert "9876543" not in entry["message"]
    assert "<n>" in entry["message"]


def test_probe_reports_order_fields() -> None:
    entry = broker_smoke.probe(Stub())["checks"]["order_history"]
    assert entry["count"] == 1
    assert entry["statuses"] == ["filled"]
    assert "filled_quantity" not in entry["fields_present"]
    assert "symbol" in entry["fields_present"]


def test_cli_writes_report_and_exit_code(tmp_path: Path, monkeypatch, capsys) -> None:
    monkeypatch.setattr(broker_smoke, "build_adapter", lambda broker, holdings=None: Stub())
    out = tmp_path / "report.json"
    assert broker_smoke.main(["--broker", "stub", "--out", str(out)]) == 0
    assert json.loads(out.read_text(encoding="utf-8"))["broker"] == "stub"

    monkeypatch.setattr(broker_smoke, "build_adapter", lambda broker, holdings=None: Broken())
    assert broker_smoke.main(["--broker", "stub"]) == 1
    assert "failed checks" in capsys.readouterr().err


def test_cli_handles_construction_error(monkeypatch, capsys) -> None:
    def boom(broker, holdings=None):
        raise BrokerOrderError("token missing for account 1234567")

    monkeypatch.setattr(broker_smoke, "build_adapter", boom)
    assert broker_smoke.main(["--broker", "stub"]) == 1
    err = capsys.readouterr().err
    assert "1234567" not in err


def test_redact_drops_digit_runs() -> None:
    assert broker_smoke._redact("HTTP 401") == "HTTP <n>"
    assert broker_smoke._redact("account 1234567") == "account <n>"
