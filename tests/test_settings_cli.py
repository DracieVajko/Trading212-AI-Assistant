"""Manage CLI: menu guard, dispatch and destructive-operation confirmation."""

from __future__ import annotations

import os
from types import SimpleNamespace

import pytest

from scripts import settings_cli


def test_menu_needs_interactive_terminal(monkeypatch):
    monkeypatch.setattr("sys.stdin", SimpleNamespace(isatty=lambda: False))
    assert settings_cli.menu() == 2


def test_cleanup_dispatch(monkeypatch):
    calls = []
    monkeypatch.setattr(settings_cli, "_run", lambda cmd: calls.append(cmd) or 0)
    assert settings_cli.cleanup(apply=True) == 0
    assert calls == [[settings_cli.PY, "-m", "scripts.cleanup_outputs", "--apply"]]
    settings_cli.cleanup()
    assert calls[-1][-1] == "--dry-run"


def test_purge_requires_exact_confirmation(monkeypatch):
    calls = []
    monkeypatch.setattr(settings_cli, "_run", lambda cmd: calls.append(cmd) or 0)
    answers = iter(["nope"])
    monkeypatch.setattr("builtins.input", lambda prompt="": next(answers))
    assert settings_cli.purge() == 1
    assert calls == []
    assert settings_cli.purge("PURGE") == 0
    assert calls[-1] == [settings_cli.PY, "-m", "scripts.purge_outputs", "--confirm", "PURGE"]


def test_configure_dispatches_to_configure_menu(monkeypatch):
    from scripts import configure
    monkeypatch.setattr(configure, "menu", lambda: 0)
    assert settings_cli.configure_menu() == 0


def test_secrets_dispatches_to_secrets_menu(monkeypatch):
    from scripts import secrets_cli
    seen = {}

    def fake_menu(args):
        seen["scope"] = args.scope
        return 0

    monkeypatch.setattr(secrets_cli, "cmd_menu", fake_menu)
    assert settings_cli.secrets() == 0
    assert seen == {"scope": "auto"}


def test_startup_uninstall_removes_entry(tmp_path, monkeypatch):
    entry = tmp_path / "portfolio-ai-watchdog.desktop"
    entry.write_text("x", encoding="utf-8")
    from scripts import startup

    monkeypatch.setattr(startup, "entry_path", lambda *args, **kwargs: entry)
    monkeypatch.setattr(settings_cli, "_stop_watchdog", lambda: None)
    assert settings_cli.startup_uninstall() == 0
    assert not entry.exists()
    assert settings_cli.startup_uninstall() == 0


def test_training_publish_exports_then_publishes(monkeypatch):
    from scripts import configure
    calls = []
    monkeypatch.setattr(configure, "export_training_pack",
                        lambda version: calls.append(("export", version)) or 0)
    monkeypatch.setattr(configure, "publish_training_pack",
                        lambda version, yes=False: calls.append(("publish", version, yes)) or 0)
    assert settings_cli.training_publish(yes=True) == 0
    assert [c[0] for c in calls] == ["export", "publish"]
    assert calls[1][2] is True


def test_training_publish_stops_on_export_failure(monkeypatch):
    from scripts import configure
    calls = []
    monkeypatch.setattr(configure, "export_training_pack", lambda version: 1)
    monkeypatch.setattr(configure, "publish_training_pack",
                        lambda version, yes=False: calls.append(version) or 0)
    assert settings_cli.training_publish() == 1
    assert calls == []
