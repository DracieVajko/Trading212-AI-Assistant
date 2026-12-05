"""Desktop toast tests: no PowerShell is ever started for real."""

from __future__ import annotations

from types import SimpleNamespace

from investment_engine import notifications


def test_desktop_disabled_by_default(monkeypatch) -> None:
    monkeypatch.delenv("NOTIFY_DESKTOP", raising=False)

    def boom(*args, **kwargs):  # pragma: no cover - must not run
        raise AssertionError("subprocess must not start")

    monkeypatch.setattr(notifications.subprocess, "run", boom)
    assert notifications.send_desktop("t", "b") is False


def test_desktop_skips_non_windows(monkeypatch) -> None:
    monkeypatch.setenv("NOTIFY_DESKTOP", "1")
    monkeypatch.setattr(notifications, "_is_windows", lambda: False)
    assert notifications.send_desktop("t", "b") is False


def test_toast_xml_escapes_and_truncates() -> None:
    xml = notifications._toast_xml("A & B", "<script>alert(1)</script>" + "x" * 500)
    assert "A &amp; B" in xml
    assert "&lt;script&gt;" in xml
    assert "x" * 401 not in xml


def test_desktop_success_and_failure(monkeypatch) -> None:
    monkeypatch.setenv("NOTIFY_DESKTOP", "1")
    monkeypatch.setattr(notifications, "_is_windows", lambda: True)

    seen: list[list[str]] = []

    def fake_run(cmd, **kwargs):
        seen.append(cmd)
        return SimpleNamespace(returncode=0)

    monkeypatch.setattr(notifications.subprocess, "run", fake_run)
    assert notifications.send_desktop("Title", "Body") is True
    assert seen and seen[0][0] == "powershell"
    assert "-File" in seen[0]

    monkeypatch.setattr(
        notifications.subprocess, "run", lambda *a, **k: SimpleNamespace(returncode=1)
    )
    assert notifications.send_desktop("Title", "Body") is False


def test_desktop_failure_never_raises(monkeypatch) -> None:
    monkeypatch.setenv("NOTIFY_DESKTOP", "1")
    monkeypatch.setattr(notifications, "_is_windows", lambda: True)

    def boom(*args, **kwargs):
        raise OSError("no powershell")

    monkeypatch.setattr(notifications.subprocess, "run", boom)
    assert notifications.send_desktop("Title", "Body") is False


def test_summary_sends_email_and_desktop(monkeypatch) -> None:
    calls: list[str] = []
    monkeypatch.setenv("NOTIFY_ON_COMPLETE", "1")
    monkeypatch.setattr(notifications, "send_email", lambda *a, **k: calls.append("email") or True)
    monkeypatch.setattr(notifications, "send_desktop", lambda *a, **k: calls.append("desktop") or True)
    notifications.notify_summary("subject", "body")
    assert calls == ["email", "desktop"]


def test_urgent_respects_fail_switch(monkeypatch) -> None:
    calls: list[str] = []
    monkeypatch.setenv("NOTIFY_ON_FAIL", "0")
    monkeypatch.setattr(notifications, "send_email", lambda *a, **k: calls.append("email"))
    monkeypatch.setattr(notifications, "send_ntfy", lambda *a, **k: calls.append("ntfy"))
    monkeypatch.setattr(notifications, "send_desktop", lambda *a, **k: calls.append("desktop"))
    notifications.notify_urgent("subject", "body")
    assert calls == []
