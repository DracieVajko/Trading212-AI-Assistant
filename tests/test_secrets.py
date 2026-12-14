"""Tests for secret file resolution and the secrets CLI (offline, dummy values)."""

from __future__ import annotations

import os

import pytest

from investment_engine import secrets
from scripts import secrets_cli


@pytest.fixture(name="isolated_paths")
def fixture_isolated_paths(monkeypatch, tmp_path):
    project = tmp_path / "project" / "api.env"
    user = tmp_path / "user" / "api.env"
    monkeypatch.setattr(secrets, "PROJECT_SECRETS_PATH", project)
    monkeypatch.setattr(secrets, "USER_SECRETS_PATH", user)
    monkeypatch.delenv("PORTFOLIO_SECRETS_FILE", raising=False)
    return project, user


def _write(path, text: str) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text, encoding="utf-8")


def test_path_override_wins(monkeypatch, tmp_path, isolated_paths) -> None:
    target = tmp_path / "custom.env"
    monkeypatch.setenv("PORTFOLIO_SECRETS_FILE", str(target))
    project, _ = isolated_paths
    _write(project, "A=1\n")
    assert secrets.secrets_path() == target


def test_path_prefers_project_file(isolated_paths) -> None:
    project, user = isolated_paths
    _write(project, "A=1\n")
    _write(user, "B=2\n")
    assert secrets.secrets_path() == project


def test_path_falls_back_to_user_file(isolated_paths) -> None:
    _, user = isolated_paths
    _write(user, "B=2\n")
    assert secrets.secrets_path() == user


def test_path_defaults_to_project_for_creation(isolated_paths) -> None:
    project, _ = isolated_paths
    assert secrets.secrets_path() == project


def test_load_secrets_reads_project_file(isolated_paths) -> None:
    project, _ = isolated_paths
    _write(project, "DUMMY_TEST_SECRET=dummy-value\n")
    os.environ.pop("DUMMY_TEST_SECRET", None)
    try:
        assert secrets.load_secrets() is True
        assert os.environ["DUMMY_TEST_SECRET"] == "dummy-value"
    finally:
        os.environ.pop("DUMMY_TEST_SECRET", None)


def test_update_env_preserves_comments_and_unrelated_lines(tmp_path) -> None:
    path = tmp_path / "api.env"
    path.write_text("# header comment\nFOO=old\nUNRELATED=x\n", encoding="utf-8")
    secrets_cli.update_env(path, {"FOO": "new", "BAR": "b"})
    text = path.read_text(encoding="utf-8")
    assert "# header comment" in text
    assert "FOO=new" in text
    assert "UNRELATED=x" in text
    assert "BAR=b" in text


def test_format_value_quotes_only_when_needed() -> None:
    assert secrets_cli._format_value("plain-key_1") == "plain-key_1"
    assert secrets_cli._format_value("with space") == '"with space"'


def test_read_env_ignores_comments(isolated_paths) -> None:
    project, _ = isolated_paths
    _write(project, "# KEY=commented\nREAL=value\n")
    assert secrets_cli.read_env(project) == {"REAL": "value"}


def test_status_never_prints_values(isolated_paths, capsys) -> None:
    project, _ = isolated_paths
    _write(project, "TRADING212_API_KEY=super-secret-value\n")
    assert secrets_cli.main(["status"]) == 0
    out = capsys.readouterr().out
    assert "super-secret-value" not in out
    assert "TRADING212_API_KEY: set" in out


def test_check_fails_without_broker_keys(isolated_paths, capsys, monkeypatch) -> None:
    for key in secrets_cli.CORE_KEYS:
        monkeypatch.delenv(key, raising=False)
    assert secrets_cli.main(["check"]) == 1
    out = capsys.readouterr().out
    assert "missing" in out


def test_init_creates_project_template(isolated_paths, monkeypatch) -> None:
    project, _ = isolated_paths
    # Enter on every prompt = skip, so no values are written.
    monkeypatch.setattr(secrets_cli.getpass, "getpass", lambda prompt: "")
    assert secrets_cli.main(["init", "--scope", "project"]) == 0
    assert project.is_file()
    text = project.read_text(encoding="utf-8")
    # Template lines are commented out so placeholders never load as real values.
    assert not any(line.strip().startswith("TRADING212_API_KEY=") for line in text.splitlines())
    assert "# TRADING212_API_KEY=" in text


def test_resolve_scope_auto_agent_workspace(isolated_paths, tmp_path) -> None:
    project, user = isolated_paths
    workspace = tmp_path / "workspace"
    workspace.mkdir()
    (workspace / "AGENTS.md").write_text("# rules\n", encoding="utf-8")
    path, why = secrets_cli.resolve_scope("auto", workspace)
    assert path == user
    assert "agent" in why


def test_resolve_scope_auto_plain_directory(isolated_paths, tmp_path) -> None:
    project, _ = isolated_paths
    plain = tmp_path / "plain"
    plain.mkdir()
    path, _ = secrets_cli.resolve_scope("auto", plain)
    assert path == project


def test_resolve_scope_explicit_wins(isolated_paths, tmp_path) -> None:
    project, user = isolated_paths
    workspace = tmp_path / "workspace2"
    workspace.mkdir()
    (workspace / "opencode.json").write_text("{}", encoding="utf-8")
    assert secrets_cli.resolve_scope("project", workspace)[0] == project
    assert secrets_cli.resolve_scope("user", workspace)[0] == user
