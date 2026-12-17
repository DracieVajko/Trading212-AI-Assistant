"""Interactive secrets menu: hidden values, persistence, no echo.

resolve_scope is redirected to tmp_path so the real api.env is never touched.
"""

from __future__ import annotations

from types import SimpleNamespace

from scripts import secrets_cli


def _args(scope: str = "auto"):
    return SimpleNamespace(scope=scope)


def _terminal(monkeypatch, answers, secret: str = "unit-test-value"):
    monkeypatch.setattr("sys.stdin", SimpleNamespace(isatty=lambda: True))
    iterator = iter(answers)
    monkeypatch.setattr("builtins.input", lambda prompt="": next(iterator))
    monkeypatch.setattr(secrets_cli.getpass, "getpass", lambda prompt="": secret)


def _scope(monkeypatch, target):
    monkeypatch.setattr(secrets_cli, "resolve_scope",
                        lambda scope, directory=None: (target, "test"))


def test_menu_adds_key_without_echo(tmp_path, monkeypatch, capsys):
    target = tmp_path / "api.env"
    _scope(monkeypatch, target)
    _terminal(monkeypatch, ["1", "a", "0"])
    assert secrets_cli.cmd_menu(_args()) == 0
    assert "unit-test-value" not in capsys.readouterr().out
    assert "TRADING212_API_KEY=unit-test-value" in target.read_text(encoding="utf-8")


def test_menu_deletes_key_and_keeps_others(tmp_path, monkeypatch, capsys):
    target = tmp_path / "api.env"
    target.write_text("TRADING212_API_KEY=old-value\nOTHER=keep\n", encoding="utf-8")
    _scope(monkeypatch, target)
    _terminal(monkeypatch, ["1", "d", "0"])
    assert secrets_cli.cmd_menu(_args()) == 0
    text = target.read_text(encoding="utf-8")
    assert "TRADING212_API_KEY" not in text
    assert "OTHER=keep" in text
    assert "old-value" not in capsys.readouterr().out


def test_menu_custom_key(tmp_path, monkeypatch):
    target = tmp_path / "api.env"
    _scope(monkeypatch, target)
    _terminal(monkeypatch, ["c", "alpaca_api_key", "a", "0"], secret="abc123")
    assert secrets_cli.cmd_menu(_args()) == 0
    assert "ALPACA_API_KEY=abc123" in target.read_text(encoding="utf-8")


def test_menu_needs_interactive_terminal(monkeypatch):
    monkeypatch.setattr("sys.stdin", SimpleNamespace(isatty=lambda: False))
    assert secrets_cli.cmd_menu(_args()) == 2
