"""Run CLI: menu guard, command construction, weekend/preflight gates.

No network and no real runs: subprocess.run is always recorded.
"""

from __future__ import annotations

from types import SimpleNamespace

from scripts import run_cli


def _terminal(monkeypatch, answers):
    monkeypatch.setattr("sys.stdin", SimpleNamespace(isatty=lambda: True))
    iterator = iter(answers)
    monkeypatch.setattr("builtins.input", lambda prompt="": next(iterator))


def _record(monkeypatch, returncode=0):
    calls = []

    def fake_run(cmd, cwd=None, env=None, **kwargs):
        calls.append({"cmd": cmd, "env": env})
        return SimpleNamespace(returncode=returncode)

    monkeypatch.setattr(run_cli.subprocess, "run", fake_run)
    return calls


def test_menu_needs_interactive_terminal(monkeypatch):
    monkeypatch.setattr("sys.stdin", SimpleNamespace(isatty=lambda: False))
    assert run_cli.menu() == 2


def test_menu_runs_selected_option(monkeypatch, capsys):
    _terminal(monkeypatch, ["1", "0"])
    monkeypatch.setattr(run_cli, "_OPTIONS", (("1", "test action", lambda: 7),))
    assert run_cli.menu() == 0
    assert "(exit 7)" in capsys.readouterr().out


def test_automated_skips_weekend(monkeypatch):
    calls = _record(monkeypatch)
    monkeypatch.setattr(run_cli, "_is_weekend", lambda: True)
    assert run_cli.run_automated("auto") == 0
    assert calls == []


def test_automated_stops_when_preflight_fails(monkeypatch):
    calls = _record(monkeypatch)
    monkeypatch.setattr(run_cli, "_is_weekend", lambda: False)
    monkeypatch.setattr(run_cli, "preflight", lambda: 2)
    assert run_cli.run_automated("auto") == 2
    assert calls == []


def test_automated_builds_pipeline_command(monkeypatch):
    calls = _record(monkeypatch)
    monkeypatch.setattr(run_cli, "_is_weekend", lambda: False)
    monkeypatch.setattr(run_cli, "preflight", lambda: 0)
    monkeypatch.delenv("AUTO_UPDATE", raising=False)
    monkeypatch.delenv("T212_LIVE_ORDER_ENABLED", raising=False)
    monkeypatch.delenv("RUN_DEADLINE_SECONDS", raising=False)
    assert run_cli.run_automated("public") == 0
    pipeline = calls[0]
    args = pipeline["cmd"]
    assert args[1] == "portfolio_ai_assistant.py"
    assert args[args.index("--execution-mode") + 1] == "public"
    assert "--day-trader-allow-orders" in args
    assert "--auto-update" in args
    env = pipeline["env"]
    assert env["T212_LIVE_ORDER_ENABLED"] == "1"
    assert env["RUN_DEADLINE_SECONDS"] == "1800"
    assert any("score_decisions" in str(c["cmd"]) for c in calls[1:])


def test_automated_respects_auto_update_off(monkeypatch):
    calls = _record(monkeypatch)
    monkeypatch.setattr(run_cli, "_is_weekend", lambda: False)
    monkeypatch.setattr(run_cli, "preflight", lambda: 0)
    monkeypatch.setenv("AUTO_UPDATE", "0")
    run_cli.run_automated("auto")
    assert "--auto-update" not in calls[0]["cmd"]


def test_live_forces_flags_over_external_off(monkeypatch):
    calls = _record(monkeypatch)
    monkeypatch.setattr(run_cli, "_is_weekend", lambda: False)
    monkeypatch.setattr(run_cli, "preflight", lambda: 0)
    monkeypatch.setenv("T212_LIVE_ORDER_ENABLED", "0")
    run_cli.run_automated("auto", live=True)
    assert calls[0]["env"]["T212_LIVE_ORDER_ENABLED"] == "1"


def test_full_sets_deadline_defaults(monkeypatch):
    calls = _record(monkeypatch)
    monkeypatch.setattr(run_cli, "preflight", lambda: 0)
    monkeypatch.delenv("RUN_DEADLINE_SECONDS", raising=False)
    monkeypatch.delenv("RUN_WATCHDOG_SECONDS", raising=False)
    assert run_cli.run_full() == 0
    env = calls[0]["env"]
    assert env["RUN_DEADLINE_SECONDS"] == "1800"
    assert env["RUN_WATCHDOG_SECONDS"] == "2100"
    assert calls[0]["cmd"][-1] == "--generate-full-report"


def test_t212_export_targets_reports_json(monkeypatch):
    calls = _record(monkeypatch)
    run_cli.t212_export()
    args = calls[0]["cmd"]
    assert "--export" in args
    assert args[args.index("--export") + 1].replace("\\", "/").endswith("reports/t212_portfolio.json")
