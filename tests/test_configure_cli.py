"""Tests for the configure CLI and config-driven broker selection."""

from __future__ import annotations

import json
from pathlib import Path

import pytest

from scripts import configure


def _config(tmp_path: Path, settings: dict | None = None) -> Path:
    path = tmp_path / "portfolio_config.json"
    path.write_text(json.dumps({"settings": settings or {}}), encoding="utf-8")
    return path


def test_show_reports_non_secret_settings(tmp_path: Path, monkeypatch, capsys) -> None:
    config = _config(
        tmp_path,
        {"broker": "manual", "watchlist": {"manual_tickers": ["aapl", "msft"]}},
    )
    watchdog = tmp_path / "watchdog.json"
    watchdog.write_text(json.dumps({"runs": ["08:00", "21:00"]}), encoding="utf-8")
    monkeypatch.setattr(configure, "CONFIG_PATH", config)
    monkeypatch.setattr(configure, "WATCHDOG_PATH", watchdog)

    assert configure.main(["show"]) == 0
    out = capsys.readouterr().out
    assert "broker: manual" in out
    assert "watchlist: AAPL, MSFT" in out
    assert "watchdog runs: 08:00, 21:00" in out


def test_set_broker_and_environment(tmp_path: Path, monkeypatch, capsys) -> None:
    config = _config(tmp_path)
    monkeypatch.setattr(configure, "CONFIG_PATH", config)

    assert configure.main(["set", "broker", "Alpaca"]) == 0
    data = json.loads(config.read_text(encoding="utf-8"))
    assert data["settings"]["broker"] == "alpaca"

    assert configure.main(["set", "environment", "live"]) == 0
    data = json.loads(config.read_text(encoding="utf-8"))
    assert data["settings"]["broker_environment"] == "live"
    assert "ALPACA_LIVE_ORDER_ENABLED" in capsys.readouterr().out


def test_set_rejects_unknown_values(tmp_path: Path, monkeypatch, capsys) -> None:
    config = _config(tmp_path)
    monkeypatch.setattr(configure, "CONFIG_PATH", config)
    assert configure.main(["set", "broker", "robinhood"]) == 1
    assert configure.main(["set", "environment", "moon"]) == 1
    assert configure.main(["set", "colour", "blue"]) == 1
    assert "broker must be one of" in capsys.readouterr().err


def test_check_reports_presence_only(tmp_path: Path, monkeypatch, capsys) -> None:
    secrets = tmp_path / "api.env"
    secrets.write_text("ALPACA_API_KEY_ID=super-secret-value\n", encoding="utf-8")
    monkeypatch.setenv("PORTFOLIO_SECRETS_FILE", str(secrets))
    monkeypatch.delenv("ALPACA_API_KEY_ID", raising=False)
    monkeypatch.delenv("TRADING212_API_KEY", raising=False)

    assert configure.main(["check"]) == 0
    out = capsys.readouterr().out
    assert "ALPACA_API_KEY_ID: set" in out
    assert "TRADING212_API_KEY: missing" in out
    assert "super-secret-value" not in out


def test_broker_cli_uses_config_default(tmp_path: Path, monkeypatch) -> None:
    from scripts import broker as cli

    config = _config(tmp_path, {"broker": "manual"})
    monkeypatch.setattr(cli, "CONFIG_PATH", config)
    captured: dict = {}

    class Stub:
        name = "manual"

        def positions(self):
            return []

    def fake_get_broker(name, **kwargs):
        captured["name"] = name
        return Stub()

    monkeypatch.setattr(cli, "get_broker", fake_get_broker)
    assert cli.main(["positions"]) == 0
    assert captured["name"] == "manual"


def test_broker_cli_live_config_switches_host(tmp_path: Path, monkeypatch) -> None:
    from scripts import broker as cli

    config = _config(tmp_path, {"broker": "alpaca", "broker_environment": "live"})
    monkeypatch.setattr(cli, "CONFIG_PATH", config)
    monkeypatch.delenv("ALPACA_PAPER", raising=False)
    captured: dict = {}

    class Stub:
        name = "alpaca"

        def account_summary(self):
            from types import SimpleNamespace

            return SimpleNamespace(
                broker="alpaca",
                environment="live",
                total_equity_eur=0.0,
                cash_eur=0.0,
                positions=[],
                notes=[],
            )

    def fake_get_broker(name, **kwargs):
        captured.update(kwargs)
        return Stub()

    monkeypatch.setattr(cli, "get_broker", fake_get_broker)
    assert cli.main(["status"]) == 0
    assert captured.get("paper") is False
