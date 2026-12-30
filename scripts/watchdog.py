"""Lightweight local watchdog: run the assistant at configured times.

Runs from PC login until shutdown/manual stop. No Task Scheduler entry is
required. Low RAM: one process, one sleep loop, no threads or polling.

Usage:
  py -3.12 scripts/watchdog.py add 08:00
  py -3.12 scripts/watchdog.py remove 08:00
  py -3.12 scripts/watchdog.py list
  py -3.12 scripts/watchdog.py start
  py -3.12 scripts/watchdog.py stop
  py -3.12 scripts/watchdog.py status
  py -3.12 scripts/watchdog.py run-now
  py -3.12 scripts/watchdog.py menu
"""

from __future__ import annotations

import argparse
import json
import os
import signal
import subprocess
import sys
import time
from datetime import datetime, timedelta
from pathlib import Path
from zoneinfo import ZoneInfo

ROOT = Path(__file__).resolve().parents[1]
if str(ROOT) not in sys.path:
    sys.path.insert(0, str(ROOT))
CONFIG_PATH = ROOT / "watchdog.json"
RUNTIME_DIR = ROOT / "runtime"
PID_PATH = RUNTIME_DIR / "watchdog.pid"
STOP_PATH = RUNTIME_DIR / "watchdog.stop"
LOG_PATH = ROOT / "logs" / "watchdog.log"

DEFAULT_CONFIG = {
    "timezone": "Europe/Bratislava",
    "runs": ["08:00", "14:30", "21:00"],
    "days": ["mon", "tue", "wed", "thu", "fri"],
    "command": "run_automated.bat",
    "run_timeout_seconds": 3600,
    "catch_up": False,
}

_DAY_KEYS = ("mon", "tue", "wed", "thu", "fri", "sat", "sun")


def load_config(path: Path = CONFIG_PATH) -> dict:
    if not path.is_file():
        return dict(DEFAULT_CONFIG)
    data = json.loads(path.read_text(encoding="utf-8"))
    if not isinstance(data, dict):
        raise ValueError("watchdog.json must be an object")
    if data.get("command") is not None and not isinstance(data["command"], str):
        raise ValueError("watchdog.json command must be a string")
    merged = dict(DEFAULT_CONFIG)
    merged.update(data)
    return merged


def save_config(config: dict, path: Path = CONFIG_PATH) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(config, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")


def _parse_time(value: str) -> tuple[int, int]:
    hour, _, minute = str(value).partition(":")
    h, m = int(hour), int(minute or 0)
    if not (0 <= h <= 23 and 0 <= m <= 59):
        raise ValueError(f"invalid time: {value}")
    return h, m


def _days(config: dict) -> set[str]:
    days = [str(d).strip().lower()[:3] for d in config.get("days") or []]
    return {d for d in days if d in _DAY_KEYS} or set(_DAY_KEYS)


def next_run(now: datetime, config: dict) -> datetime | None:
    """Earliest configured run strictly after ``now`` (aware datetime)."""
    times = sorted(_parse_time(str(t)) for t in (config.get("runs") or []))
    if not times:
        return None
    days = _days(config)
    for offset in range(0, 8):
        candidate_day = (now + timedelta(days=offset)).date()
        if _DAY_KEYS[candidate_day.weekday()] not in days:
            continue
        for hour, minute in times:
            candidate = datetime(
                candidate_day.year, candidate_day.month, candidate_day.day,
                hour, minute, tzinfo=now.tzinfo,
            )
            if candidate > now:
                return candidate
    return None


def _log(message: str) -> None:
    try:
        LOG_PATH.parent.mkdir(parents=True, exist_ok=True)
        stamp = datetime.now().astimezone().isoformat(timespec="seconds")
        with LOG_PATH.open("a", encoding="utf-8") as handle:
            handle.write(f"{stamp} {message}\n")
    except OSError:
        # Logging is diagnostic; it must never change the scheduler result.
        pass


def _pid_alive(pid: int) -> bool:
    if pid <= 0:
        return False
    try:
        import psutil
    except ImportError:
        psutil = None
    if psutil is not None:
        return psutil.pid_exists(pid)
    if os.name == "nt":
        try:
            import ctypes

            handle = ctypes.windll.kernel32.OpenProcess(0x1000, False, int(pid))
            if not handle:
                return False
            try:
                code = ctypes.c_ulong()
                if not ctypes.windll.kernel32.GetExitCodeProcess(
                    handle, ctypes.byref(code)
                ):
                    return False
                return code.value == 259  # STILL_ACTIVE
            finally:
                ctypes.windll.kernel32.CloseHandle(handle)
        except Exception:
            return False
    try:
        os.kill(pid, 0)
        return True
    except OSError:
        return False


def _acquire_lock() -> bool:
    RUNTIME_DIR.mkdir(parents=True, exist_ok=True)
    if PID_PATH.is_file():
        try:
            pid = int(PID_PATH.read_text(encoding="utf-8").strip())
        except (ValueError, OSError):
            pid = 0
        if pid and _pid_alive(pid):
            return False
    PID_PATH.write_text(str(os.getpid()), encoding="utf-8")
    return True


def _release_lock() -> None:
    try:
        PID_PATH.unlink(missing_ok=True)
    except OSError:
        pass


def _run_timeout(config: dict) -> float:
    """Positive command timeout in seconds; invalid values use the default."""
    raw = config.get("run_timeout_seconds", DEFAULT_CONFIG["run_timeout_seconds"])
    try:
        timeout = float(raw)
    except (TypeError, ValueError):
        return float(DEFAULT_CONFIG["run_timeout_seconds"])
    if timeout <= 0:
        return float(DEFAULT_CONFIG["run_timeout_seconds"])
    return timeout


def _kill_process_tree(process: subprocess.Popen) -> None:
    """Best-effort kill of the shell and everything it spawned."""
    if os.name == "nt":
        try:
            subprocess.run(
                ["taskkill", "/F", "/T", "/PID", str(process.pid)],
                check=False,
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
                timeout=10,
            )
        except (OSError, subprocess.TimeoutExpired):
            pass
    else:
        try:
            os.killpg(os.getpgid(process.pid), signal.SIGKILL)
        except (ProcessLookupError, PermissionError):
            pass
    try:
        process.wait(timeout=5)
    except subprocess.TimeoutExpired:
        process.kill()
        process.wait()


def _run_command(command: str, timeout: float) -> int:
    """Run through the platform shell and kill the tree on timeout."""
    kwargs: dict = {"cwd": str(ROOT), "shell": True}
    if os.name == "nt":
        kwargs["creationflags"] = subprocess.CREATE_NEW_PROCESS_GROUP
    else:
        kwargs["start_new_session"] = True
    process = subprocess.Popen(command, **kwargs)
    try:
        return process.wait(timeout=timeout)
    except subprocess.TimeoutExpired:
        _kill_process_tree(process)
        raise


def run_once(config: dict) -> int:
    """Run the configured command once and return its exit code.

    ``command`` is trusted local configuration and runs through the platform
    shell (cmd.exe on Windows, /bin/sh elsewhere), which batch files and shell
    built-ins require. Never populate it from untrusted input.

    A command that exceeds ``run_timeout_seconds`` (default 3600) returns 124.
    """
    command = str(config.get("command") or DEFAULT_CONFIG["command"])
    timeout = _run_timeout(config)
    _log(f"run: {command} (timeout={timeout:g}s)")
    try:
        returncode = _run_command(command, timeout)
        _log(f"run exit={returncode}")
        return int(returncode)
    except subprocess.TimeoutExpired:
        _log(f"run timeout after {timeout:g}s")
        return 124
    except Exception as exc:
        _log(f"run failed: {type(exc).__name__}: {exc}")
        return 1


def daemon(config: dict, *, max_wait_seconds: int = 10) -> int:
    if not _acquire_lock():
        # Stale pid files should not block restart forever.
        pid, alive = _read_pid()
        if pid and not alive:
            try:
                PID_PATH.unlink(missing_ok=True)
            except OSError:
                pass
            if not _acquire_lock():
                print("watchdog: already running")
                return 1
        else:
            print("watchdog: already running")
            return 1
    STOP_PATH.unlink(missing_ok=True)
    tz_name = str(config.get("timezone") or DEFAULT_CONFIG["timezone"])
    try:
        tz = ZoneInfo(tz_name)
    except Exception:
        tz = datetime.now().astimezone().tzinfo or ZoneInfo("UTC")
        _log(f"watchdog: bad timezone {tz_name!r}, falling back to local")
    _log("watchdog started")
    try:
        while not STOP_PATH.exists():
            try:
                now = datetime.now(tz)
                target = next_run(now, config)
                if target is None:
                    _log("no runs configured; sleeping 60s")
                    time.sleep(60)
                    continue
                wait = max(1.0, (target - now).total_seconds())
                _log(f"next run: {target.isoformat()}")
                while wait > 0 and not STOP_PATH.exists():
                    chunk = min(wait, max_wait_seconds)
                    time.sleep(chunk)
                    wait -= chunk
                if STOP_PATH.exists():
                    break
                run_once(config)
            except Exception as exc:
                _log(f"watchdog loop error: {type(exc).__name__}: {exc}")
                time.sleep(30)
        _log("watchdog stopped")
        return 0
    finally:
        STOP_PATH.unlink(missing_ok=True)
        _release_lock()


def _menu_ask(prompt: str) -> str | None:
    try:
        return input(prompt).strip()
    except (EOFError, KeyboardInterrupt):
        print()
        return None


def _read_pid() -> tuple[int, bool]:
    """(pid, running) from the pid file; (0, False) when absent or stale."""
    if not PID_PATH.is_file():
        return 0, False
    try:
        pid = int(PID_PATH.read_text(encoding="utf-8").strip() or 0)
    except (ValueError, OSError):
        return 0, False
    return pid, pid > 0 and _pid_alive(pid)


def _spawn_daemon() -> None:
    """Start the scheduler in the background (the menu must not block)."""
    kwargs: dict = {"cwd": str(ROOT)}
    if os.name == "nt":
        kwargs["creationflags"] = subprocess.CREATE_NEW_PROCESS_GROUP | subprocess.DETACHED_PROCESS
    else:
        kwargs["start_new_session"] = True
    subprocess.Popen([sys.executable, str(Path(__file__).resolve()), "start"], **kwargs)
    print("watchdog: start requested (background)")


def menu(config: dict, path: Path = CONFIG_PATH) -> int:
    """Interactive scheduler menu; every change is saved immediately."""
    if not sys.stdin.isatty():
        print("watchdog: menu needs an interactive terminal", file=sys.stderr)
        return 2
    tz = ZoneInfo(str(config.get("timezone") or DEFAULT_CONFIG["timezone"]))
    while True:
        pid, running = _read_pid()
        target = next_run(datetime.now(tz), config)
        print()
        print(f"scheduler: {path}")
        print(f"  timezone {config.get('timezone')}   days {','.join(config.get('days') or [])}")
        print(f"  command  {config.get('command')}")
        print(f"  runs     {', '.join(config.get('runs') or []) or '(none)'}")
        print(f"  daemon   {'running pid=' + str(pid) if running else 'stopped'}")
        print(f"  next     {target.isoformat() if target else 'n/a'}")
        print("  1) add run time      2) remove run time")
        print("  3) set days          4) set command")
        print("  5) start daemon      6) stop daemon")
        print("  7) run now           8) show config")
        print("  0) exit")
        choice = _menu_ask("Choice [0-8]: ")
        if choice is None or choice in ("0", "q", "quit", "exit"):
            return 0
        if choice == "1":
            value = _menu_ask("time HH:MM: ")
            if not value:
                continue
            try:
                _parse_time(value)
            except ValueError as exc:
                print(exc)
                continue
            config["runs"] = sorted({*(config.get("runs") or []), value})
            save_config(config, path)
            print("runs:", ", ".join(config["runs"]))
        elif choice == "2":
            value = _menu_ask("time HH:MM: ")
            if not value:
                continue
            config["runs"] = [t for t in config.get("runs") or [] if t != value]
            save_config(config, path)
            print("runs:", ", ".join(config["runs"]) or "(none)")
        elif choice == "3":
            value = _menu_ask("days (mon,tue,...): ") or ""
            days = [d.strip().lower()[:3] for d in value.split(",") if d.strip()]
            days = [d for d in days if d in _DAY_KEYS]
            if not days:
                print("no valid days (use mon,tue,wed,thu,fri,sat,sun)")
                continue
            config["days"] = days
            save_config(config, path)
            print("days:", ", ".join(days))
        elif choice == "4":
            value = _menu_ask("command: ")
            if value:
                config["command"] = value
                save_config(config, path)
                print("command:", value)
        elif choice == "5":
            _spawn_daemon()
        elif choice == "6":
            RUNTIME_DIR.mkdir(parents=True, exist_ok=True)
            STOP_PATH.write_text("stop", encoding="utf-8")
            print("watchdog: stop requested")
        elif choice == "7":
            if (_menu_ask("Run the full scheduled command now? [y/N]: ") or "").lower() in ("y", "yes"):
                print("running now (this can take a while)...")
                print("exit:", run_once(config))
        elif choice == "8":
            print(json.dumps(config, indent=2, ensure_ascii=False))


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--config", default=str(CONFIG_PATH))
    sub = parser.add_subparsers(dest="command", required=True)
    add = sub.add_parser("add")
    add.add_argument("time")
    remove = sub.add_parser("remove")
    remove.add_argument("time")
    sub.add_parser("list")
    sub.add_parser("start")
    sub.add_parser("ensure")
    sub.add_parser("stop")
    sub.add_parser("status")
    sub.add_parser("run-now")
    sub.add_parser("menu")
    args = parser.parse_args(argv)

    path = Path(args.config)
    try:
        config = load_config(path)
    except (ValueError, OSError) as exc:
        print(f"watchdog: {exc}", file=sys.stderr)
        return 1

    if args.command == "add":
        _parse_time(args.time)
        runs = sorted({*config.get("runs", []), args.time})
        config["runs"] = runs
        save_config(config, path)
        print("runs:", ", ".join(runs))
        return 0
    if args.command == "remove":
        config["runs"] = [t for t in config.get("runs", []) if t != args.time]
        save_config(config, path)
        print("runs:", ", ".join(config["runs"]) or "(none)")
        return 0
    if args.command == "list":
        print(json.dumps(config, indent=2, ensure_ascii=False))
        return 0
    if args.command == "menu":
        return menu(config, path)
    if args.command == "run-now":
        return run_once(config)
    if args.command == "stop":
        RUNTIME_DIR.mkdir(parents=True, exist_ok=True)
        STOP_PATH.write_text("stop", encoding="utf-8")
        print("watchdog: stop requested")
        return 0
    if args.command == "status":
        pid = ""
        running = False
        if PID_PATH.is_file():
            try:
                pid = PID_PATH.read_text(encoding="utf-8").strip()
                running = bool(pid) and _pid_alive(int(pid))
            except (ValueError, OSError):
                pid, running = "", False
        tz = ZoneInfo(str(config.get("timezone") or DEFAULT_CONFIG["timezone"]))
        target = next_run(datetime.now(tz), config)
        print(f"running: {running} pid={pid or '-'}")
        print(f"next: {target.isoformat() if target else 'n/a'}")
        from scripts import startup as startup_entries
        entry_state, entry_path = startup_entries.status()
        if entry_path is None:
            print(f"startup: {entry_state}")
        else:
            print(f"startup: {entry_state} ({entry_path})")
        return 0
    if args.command == "ensure":
        # Idempotent: start only when not already running (cleans stale pid).
        pid, running = _read_pid()
        if running:
            print(f"watchdog: running pid={pid}")
            return 0
        _spawn_daemon()
        return 0
    if args.command == "start":
        return daemon(config)
    return 1


if __name__ == "__main__":
    raise SystemExit(main())
