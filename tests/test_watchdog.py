"""Tests for the lightweight watchdog scheduler (no daemon started)."""

from __future__ import annotations

import json
from datetime import datetime
from pathlib import Path
from zoneinfo import ZoneInfo

from scripts import watchdog


def _config(**overrides):
    cfg = dict(watchdog.DEFAULT_CONFIG)
    cfg.update(overrides)
    return cfg


def test_next_run_same_day() -> None:
    tz = ZoneInfo("Europe/Bratislava")
    now = datetime(2026, 12, 7, 7, 0, tzinfo=tz)  # Monday
    target = watchdog.next_run(now, _config(runs=["08:00", "21:00"]))
    assert target == datetime(2026, 12, 7, 8, 0, tzinfo=tz)


def test_next_run_rolls_to_next_weekday() -> None:
    tz = ZoneInfo("Europe/Bratislava")
    now = datetime(2026, 12, 7, 22, 0, tzinfo=tz)  # Monday after last run
    target = watchdog.next_run(now, _config(runs=["08:00", "21:00"]))
    assert target == datetime(2026, 12, 8, 8, 0, tzinfo=tz)


def test_next_run_skips_weekend() -> None:
    tz = ZoneInfo("Europe/Bratislava")
    now = datetime(2026, 12, 12, 9, 0, tzinfo=tz)  # Saturday
    target = watchdog.next_run(now, _config(runs=["08:00"]))
    assert target == datetime(2026, 12, 14, 8, 0, tzinfo=tz)


def test_next_run_empty() -> None:
    tz = ZoneInfo("Europe/Bratislava")
    assert watchdog.next_run(datetime(2026, 12, 7, 7, 0, tzinfo=tz), _config(runs=[])) is None


def test_cli_add_remove_list(tmp_path: Path, capsys) -> None:
    config = tmp_path / "watchdog.json"
    assert watchdog.main(["--config", str(config), "add", "09:15"]) == 0
    data = json.loads(config.read_text(encoding="utf-8"))
    assert "09:15" in data["runs"]
    assert watchdog.main(["--config", str(config), "remove", "09:15"]) == 0
    data = json.loads(config.read_text(encoding="utf-8"))
    assert "09:15" not in data["runs"]
    assert watchdog.main(["--config", str(config), "list"]) == 0
    assert "runs" in capsys.readouterr().out


def test_run_once_writes_marker(tmp_path: Path) -> None:
    import sys

    marker = tmp_path / "ran.txt"
    # Cross-platform command: a .bat is not executable on the Linux CI runner.
    command = (
        f'"{sys.executable}" -c "from pathlib import Path; '
        f"Path(r'{marker}').write_text('ok')\""
    )
    code = watchdog.run_once({"command": command})
    assert code == 0
    assert marker.is_file()


def test_status_not_running(tmp_path: Path, monkeypatch) -> None:
    monkeypatch.setattr(watchdog, "PID_PATH", tmp_path / "missing.pid")
    monkeypatch.setattr(watchdog, "RUNTIME_DIR", tmp_path)
    config = tmp_path / "watchdog.json"
    config.write_text(json.dumps(_config(runs=["08:00"])), encoding="utf-8")
    assert watchdog.main(["--config", str(config), "status"]) == 0


def test_pid_alive_checks_real_processes() -> None:
    import os

    assert watchdog._pid_alive(os.getpid()) is True
    assert watchdog._pid_alive(0) is False
    assert watchdog._pid_alive(999999) is False


def test_acquire_lock_replaces_stale_pid(tmp_path: Path, monkeypatch) -> None:
    pid_file = tmp_path / "watchdog.pid"
    pid_file.write_text("999999", encoding="utf-8")
    monkeypatch.setattr(watchdog, "PID_PATH", pid_file)
    monkeypatch.setattr(watchdog, "RUNTIME_DIR", tmp_path)
    assert watchdog._acquire_lock() is True
    import os

    assert pid_file.read_text(encoding="utf-8") == str(os.getpid())


def test_acquire_lock_refuses_second_instance(tmp_path: Path, monkeypatch) -> None:
    import os

    pid_file = tmp_path / "watchdog.pid"
    pid_file.write_text(str(os.getpid()), encoding="utf-8")
    monkeypatch.setattr(watchdog, "PID_PATH", pid_file)
    monkeypatch.setattr(watchdog, "RUNTIME_DIR", tmp_path)
    assert watchdog._acquire_lock() is False
