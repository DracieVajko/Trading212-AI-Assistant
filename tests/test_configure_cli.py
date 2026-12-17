"""Tests for the configure CLI and config-driven broker selection."""

from __future__ import annotations

import json
from pathlib import Path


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


def test_set_demo_and_live_toggles(tmp_path: Path, monkeypatch, capsys) -> None:
    config = _config(tmp_path)
    monkeypatch.setattr(configure, "CONFIG_PATH", config)

    assert configure.main(["set", "demo", "off"]) == 0
    assert configure.main(["set", "live", "on"]) == 0
    execution = json.loads(config.read_text(encoding="utf-8"))["settings"]["day_trader"]["execution"]
    assert execution == {"demo_enabled": False, "live_enabled": True}
    assert "T212_LIVE_ORDER_ENABLED" in capsys.readouterr().out
    assert configure.main(["set", "live", "maybe"]) == 1


def test_show_reports_list_watchlist_and_execution(tmp_path: Path, monkeypatch, capsys) -> None:
    config = _config(
        tmp_path,
        {
            "watchlist": ["nvda"],
            "day_trader": {"execution": {"demo_enabled": False, "live_enabled": True}},
        },
    )
    monkeypatch.setattr(configure, "CONFIG_PATH", config)
    monkeypatch.setattr(configure, "WATCHDOG_PATH", tmp_path / "missing.json")
    assert configure.main(["show"]) == 0
    out = capsys.readouterr().out
    assert "watchlist: NVDA" in out
    assert "demo account: off" in out
    assert "live account: on" in out


def test_config_get_set_unset_roundtrip(tmp_path: Path, monkeypatch, capsys) -> None:
    config = _config(tmp_path, {"day_trader": {"execution": {"live_enabled": True}}})
    monkeypatch.setattr(configure, "CONFIG_PATH", config)

    assert configure.main(["config", "get", "settings.day_trader.execution.live_enabled"]) == 0
    assert "true" in capsys.readouterr().out

    assert configure.main(["config", "set", "settings.day_trader.execution.max_order_eur", "250"]) == 0
    assert configure.main(["config", "set", "settings.day_trader.execution.live_allowed_sides", '["BUY"]']) == 0
    data = json.loads(config.read_text(encoding="utf-8"))
    execution = data["settings"]["day_trader"]["execution"]
    assert execution["max_order_eur"] == 250
    assert execution["live_allowed_sides"] == ["BUY"]

    assert configure.main(["config", "unset", "settings.day_trader.execution.live_enabled"]) == 0
    data = json.loads(config.read_text(encoding="utf-8"))
    assert "live_enabled" not in data["settings"]["day_trader"]["execution"]

    capsys.readouterr()
    assert configure.main(["config", "get", "settings.day_trader.execution.live_enabled"]) == 1
    assert configure.main(["config", "unset", "settings.day_trader.execution.live_enabled"]) == 1
    assert "(not set)" in capsys.readouterr().err


def test_config_set_creates_nested_paths(tmp_path: Path, monkeypatch) -> None:
    config = _config(tmp_path)
    monkeypatch.setattr(configure, "CONFIG_PATH", config)
    assert configure.main(["config", "set", "settings.day_trader.execution.max_sell_eur", "75"]) == 0
    data = json.loads(config.read_text(encoding="utf-8"))
    assert data["settings"]["day_trader"]["execution"]["max_sell_eur"] == 75


def test_config_set_keeps_strings_with_colons(tmp_path: Path, monkeypatch) -> None:
    config = _config(tmp_path)
    monkeypatch.setattr(configure, "CONFIG_PATH", config)
    assert configure.main(["config", "set", "settings.watchdog.first_run", "08:30"]) == 0
    data = json.loads(config.read_text(encoding="utf-8"))
    assert data["settings"]["watchdog"]["first_run"] == "08:30"


def test_runs_lists_newest_first(tmp_path: Path, capsys) -> None:
    (tmp_path / "current").mkdir()
    (tmp_path / "current" / "brief.md").write_text("x", encoding="utf-8")
    (tmp_path / "digest").mkdir()
    (tmp_path / "digest" / "digest_2026-12-09.md").write_text("x", encoding="utf-8")
    (tmp_path / "empty").mkdir()

    assert configure.list_runs(limit=5, base=tmp_path) == 0
    out = capsys.readouterr().out
    assert "current" in out and "digest" in out
    assert "empty" not in out
    assert out.index("current") != out.index("digest") or out.count("\n") == 2


def test_runs_empty(tmp_path: Path, capsys) -> None:
    assert configure.list_runs(base=tmp_path / "missing") == 0
    assert "no run outputs" in capsys.readouterr().out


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


def test_provider_management_commands(tmp_path: Path, monkeypatch, capsys) -> None:
    config = _config(tmp_path)
    monkeypatch.setattr(configure, "CONFIG_PATH", config)

    assert configure.main(["provider", "unsloth"]) == 0
    assert configure.main(["model", "decision", "unsloth/NVIDIA-Nemotron-3.5-Bolt-E4B-GGUF"]) == 0
    assert configure.main(["local-model", "unsloth", "huihui-ai/Qwythos-GGUF"]) == 0
    assert configure.main(["priority", "unsloth,ollama"]) == 0
    assert configure.main(["toggle", "lmstudio", "off"]) == 0

    settings = json.loads(config.read_text(encoding="utf-8"))["settings"]
    assert settings["provider"] == "unsloth"
    assert settings["decision_model"] == "unsloth/NVIDIA-Nemotron-3.5-Bolt-E4B-GGUF"
    assert settings["unsloth_model"] == "huihui-ai/Qwythos-GGUF"
    assert settings["provider_priority"] == "unsloth,ollama"
    assert settings["lmstudio_enabled"] is False

    assert configure.main(["priority"]) == 0
    assert "unsloth,ollama" in capsys.readouterr().out


def test_provider_management_rejects_unknown(tmp_path: Path, monkeypatch, capsys) -> None:
    config = _config(tmp_path)
    monkeypatch.setattr(configure, "CONFIG_PATH", config)
    assert configure.main(["provider", "mybank"]) == 1
    assert configure.main(["model", "vibes", "x"]) == 1
    assert configure.main(["local-model", "gemini", "x"]) == 1
    assert configure.main(["priority", "unsloth,mybank"]) == 1
    assert configure.main(["toggle", "gemini", "off"]) == 1
    assert configure.main(["toggle", "ollama", "maybe"]) == 1
    assert "must be one of" in capsys.readouterr().err


def test_providers_lists_endpoints_and_key_presence(tmp_path: Path, monkeypatch, capsys) -> None:
    config = _config(tmp_path, {
        "provider": "unsloth",
        "unsloth_base_url": "http://127.0.0.1:8888/v1",
        "unsloth_model": "unsloth/NVIDIA-Nemotron-3.5-Bolt-E4B-GGUF",
        "provider_priority": "unsloth,ollama",
    })
    monkeypatch.setattr(configure, "CONFIG_PATH", config)
    empty = tmp_path / "api.env"
    empty.write_text("", encoding="utf-8")
    monkeypatch.setenv("PORTFOLIO_SECRETS_FILE", str(empty))
    for key in configure.PROVIDER_KEY_NAMES.values():
        monkeypatch.delenv(key, raising=False)
    monkeypatch.setenv("UNSLOTH_API_KEY", "dummy-value")

    assert configure.main(["providers"]) == 0
    out = capsys.readouterr().out
    assert "primary provider: unsloth" in out
    assert "provider priority: unsloth,ollama" in out
    assert "UNSLOTH_API_KEY: set" in out
    assert "GEMINI_API_KEY: missing" in out
    assert "dummy-value" not in out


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


def test_menu_needs_interactive_terminal(monkeypatch) -> None:
    from types import SimpleNamespace

    monkeypatch.setattr("sys.stdin", SimpleNamespace(isatty=lambda: False))
    assert configure.main(["menu"]) == 2


def test_menu_toggles_demo_account(tmp_path: Path, monkeypatch) -> None:
    from types import SimpleNamespace

    config = _config(tmp_path)
    monkeypatch.setattr(configure, "CONFIG_PATH", config)
    monkeypatch.setattr(configure, "WATCHDOG_PATH", tmp_path / "missing.json")
    monkeypatch.setattr("sys.stdin", SimpleNamespace(isatty=lambda: True))
    answers = iter(["2", "off", "0"])
    monkeypatch.setattr("builtins.input", lambda prompt="": next(answers))
    assert configure.menu() == 0
    data = json.loads(config.read_text(encoding="utf-8"))
    assert data["settings"]["day_trader"]["execution"]["demo_enabled"] is False


def test_training_packs_lists_dirs_and_zips(tmp_path: Path) -> None:
    (tmp_path / "v2026-12-02").mkdir()
    (tmp_path / "training_pack_2026-12-06.zip").write_bytes(b"x")
    (tmp_path / "notes.txt").write_text("ignore", encoding="utf-8")
    assert [version for version, _ in configure._training_packs(tmp_path)] == [
        "2026-12-06", "2026-12-02"]


def test_published_pack_reads_latest_json(tmp_path: Path) -> None:
    (tmp_path / "latest.json").write_text(json.dumps({"version": "2026-12-06"}), encoding="utf-8")
    assert configure._published_pack(tmp_path) == "2026-12-06"
    assert configure._published_pack(tmp_path / "missing") == ""


def test_export_training_pack_uses_training_dir(tmp_path: Path, monkeypatch, capsys) -> None:
    from investment_engine.product import training_pack as pack

    monkeypatch.setattr(configure, "TRAINING_DIR", tmp_path)
    seen: dict = {}

    def fake_export(out_dir, *, pack_version=None, **kwargs):
        seen["dir"] = Path(out_dir)
        seen["version"] = pack_version
        return {"manifest": {"counts": {"signal_outcomes.jsonl": 3}},
                "zip": str(tmp_path / f"training_pack_{pack_version}.zip"),
                "directory": str(out_dir)}

    monkeypatch.setattr(pack, "export_pack", fake_export)
    assert configure.export_training_pack("2026-12-16") == 0
    assert seen == {"dir": tmp_path / "v2026-12-16", "version": "2026-12-16"}
    assert "exported 2026-12-16" in capsys.readouterr().out


def test_publish_training_pack_dry_run(tmp_path: Path, monkeypatch) -> None:
    training = tmp_path / "training_pack"
    training.mkdir()
    (training / "training_pack_2026-12-16.zip").write_bytes(b"pack")
    repo = tmp_path / "pack-repo"
    (repo / ".git").mkdir(parents=True)
    monkeypatch.setattr(configure, "TRAINING_DIR", training)
    monkeypatch.setattr(configure, "PACK_REPO", repo)
    assert configure.publish_training_pack("2026-12-16") == 0
    assert (repo / "packs" / "training_pack_2026-12-16.zip").is_file()
    latest = json.loads((repo / "latest.json").read_text(encoding="utf-8"))
    assert latest["version"] == "2026-12-16"
    assert configure.publish_training_pack("2099-01-01") == 1

def test_set_broker_accepts_trading212_alias(tmp_path: Path, monkeypatch) -> None:
    config = _config(tmp_path)
    monkeypatch.setattr(configure, "CONFIG_PATH", config)
    assert configure.main(["set", "broker", "trading212"]) == 0
    assert json.loads(config.read_text(encoding="utf-8"))["settings"]["broker"] == "t212"


def test_menu_empty_input_reports_no_change(tmp_path: Path, monkeypatch, capsys) -> None:
    from types import SimpleNamespace

    config = _config(tmp_path)
    monkeypatch.setattr(configure, "CONFIG_PATH", config)
    monkeypatch.setattr(configure, "WATCHDOG_PATH", tmp_path / "missing.json")
    monkeypatch.setattr("sys.stdin", SimpleNamespace(isatty=lambda: True))
    answers = iter(["6", "", "", "0"])
    monkeypatch.setattr("builtins.input", lambda prompt="": next(answers))
    assert configure.menu() == 0
    assert "nothing entered" in capsys.readouterr().out


def test_menu_secrets_option_dispatches(tmp_path: Path, monkeypatch) -> None:
    from types import SimpleNamespace

    from scripts import secrets_cli

    config = _config(tmp_path)
    monkeypatch.setattr(configure, "CONFIG_PATH", config)
    monkeypatch.setattr(configure, "WATCHDOG_PATH", tmp_path / "missing.json")
    seen = {}

    def fake_menu(args):
        seen["scope"] = args.scope
        return 0

    monkeypatch.setattr(secrets_cli, "cmd_menu", fake_menu)
    monkeypatch.setattr("sys.stdin", SimpleNamespace(isatty=lambda: True))
    answers = iter(["12", "0"])
    monkeypatch.setattr("builtins.input", lambda prompt="": next(answers))
    assert configure.menu() == 0
    assert seen == {"scope": "auto"}
