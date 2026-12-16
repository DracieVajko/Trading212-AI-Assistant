"""Tests for the lightweight watchdog scheduler (no daemon started)."""

from __future__ import annotations

import json
import os
import sys
import time
from datetime import datetime
from pathlib import Path
from zoneinfo import ZoneInfo

import pytest

from scripts import watchdog


def _config(**overrides):
    cfg = dict(watchdog.DEFAULT_CONFIG)
    cfg.update(overrides)
    return cfg


def _marker_command(marker: Path) -> str:
    """Cross-platform command that writes ``ok`` to ``marker``.

    The path is hex-encoded so quotes, apostrophes and spaces cannot break
    the shell command or the Python literal.
    """
    encoded = str(marker).encode("utf-8").hex()
    code = (
        "from pathlib import Path; "
        f"Path(bytes.fromhex('{encoded}').decode('utf-8')).write_text('ok')"
    )
    return f'"{sys.executable}" -c "{code}"'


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
    workdir = tmp_path / "dir with ' quote and spaces"
    workdir.mkdir()
    marker = workdir / "ran.txt"
    code = watchdog.run_once({"command": _marker_command(marker)})
    assert code == 0
    assert marker.read_text(encoding="utf-8") == "ok"


def test_run_once_propagates_nonzero_exit() -> None:
    command = f'"{sys.executable}" -c "import sys; sys.exit(3)"'
    assert watchdog.run_once({"command": command}) == 3


def test_run_once_times_out() -> None:
    command = f'"{sys.executable}" -c "import time; time.sleep(5)"'
    started = time.monotonic()
    code = watchdog.run_once({"command": command, "run_timeout_seconds": 0.5})
    assert code == 124
    assert time.monotonic() - started < 4


def test_run_once_timeout_kills_child_process(tmp_path: Path) -> None:
    marker = tmp_path / "late.txt"
    encoded = str(marker).encode("utf-8").hex()
    code = (
        "import time; from pathlib import Path; time.sleep(3); "
        f"Path(bytes.fromhex('{encoded}').decode('utf-8')).write_text('late')"
    )
    command = f'"{sys.executable}" -c "{code}"'
    assert watchdog.run_once({"command": command, "run_timeout_seconds": 0.5}) == 124
    time.sleep(3.2)
    assert not marker.exists()


def test_run_timeout_defaults_and_validates() -> None:
    default = watchdog.DEFAULT_CONFIG["run_timeout_seconds"]
    assert watchdog._run_timeout({}) == default
    assert watchdog._run_timeout({"run_timeout_seconds": 12}) == 12
    assert watchdog._run_timeout({"run_timeout_seconds": "bad"}) == default
    assert watchdog._run_timeout({"run_timeout_seconds": 0}) == default


def test_run_once_survives_unwritable_log(tmp_path: Path, monkeypatch) -> None:
    log_path = tmp_path / "log_as_directory"
    log_path.mkdir()
    monkeypatch.setattr(watchdog, "LOG_PATH", log_path)
    command = f'"{sys.executable}" -c "import sys; sys.exit(0)"'
    assert watchdog.run_once({"command": command}) == 0


def test_load_config_rejects_non_string_command(tmp_path: Path) -> None:
    config = tmp_path / "watchdog.json"
    config.write_text(json.dumps({"command": ["run.bat"]}), encoding="utf-8")
    with pytest.raises(ValueError, match="command"):
        watchdog.load_config(config)


@pytest.mark.skipif(os.name != "nt", reason="batch files only run on Windows")
def test_run_once_runs_windows_batch_file(tmp_path: Path) -> None:
    marker = tmp_path / "bat.txt"
    script = tmp_path / "run.bat"
    script.write_text(f'@echo off\r\necho ok> "{marker}"\r\n', encoding="utf-8")
    code = watchdog.run_once({"command": f'"{script}"'})
    assert code == 0
    assert marker.read_text(encoding="utf-8").strip() == "ok"


def test_status_not_running(tmp_path: Path, monkeypatch) -> None:
    monkeypatch.setattr(watchdog, "PID_PATH", tmp_path / "missing.pid")
    monkeypatch.setattr(watchdog, "RUNTIME_DIR", tmp_path)
    config = tmp_path / "watchdog.json"
    config.write_text(json.dumps(_config(runs=["08:00"])), encoding="utf-8")
    assert watchdog.main(["--config", str(config), "status"]) == 0


def test_pid_alive_checks_real_processes() -> None:
    assert watchdog._pid_alive(os.getpid()) is True
    assert watchdog._pid_alive(0) is False
    assert watchdog._pid_alive(999999) is False


def test_acquire_lock_replaces_stale_pid(tmp_path: Path, monkeypatch) -> None:
    pid_file = tmp_path / "watchdog.pid"
    pid_file.write_text("999999", encoding="utf-8")
    monkeypatch.setattr(watchdog, "PID_PATH", pid_file)
    monkeypatch.setattr(watchdog, "RUNTIME_DIR", tmp_path)
    assert watchdog._acquire_lock() is True
    assert pid_file.read_text(encoding="utf-8") == str(os.getpid())


def test_acquire_lock_refuses_second_instance(tmp_path: Path, monkeypatch) -> None:
    pid_file = tmp_path / "watchdog.pid"
    pid_file.write_text(str(os.getpid()), encoding="utf-8")
    monkeypatch.setattr(watchdog, "PID_PATH", pid_file)
    monkeypatch.setattr(watchdog, "RUNTIME_DIR", tmp_path)
    assert watchdog._acquire_lock() is False


def test_menu_add_and_remove_run(tmp_path: Path, monkeypatch) -> None:
    from types import SimpleNamespace

    config_path = tmp_path / "watchdog.json"
    config = _config()
    monkeypatch.setattr(watchdog, "PID_PATH", tmp_path / "missing.pid")
    monkeypatch.setattr("sys.stdin", SimpleNamespace(isatty=lambda: True))
    answers = iter(["1", "07:15", "2", "08:00", "0"])
    monkeypatch.setattr("builtins.input", lambda prompt="": next(answers))
    assert watchdog.menu(config, config_path) == 0
    saved = json.loads(config_path.read_text(encoding="utf-8"))
    assert "07:15" in saved["runs"]
    assert "08:00" not in saved["runs"]


def test_menu_needs_interactive_terminal(tmp_path: Path, monkeypatch) -> None:
    from types import SimpleNamespace

    monkeypatch.setattr("sys.stdin", SimpleNamespace(isatty=lambda: False))
    assert watchdog.menu(_config(), tmp_path / "watchdog.json") == 2
