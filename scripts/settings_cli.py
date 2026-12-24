"""Settings CLI: install/uninstall, cleanup/purge, settings, secrets, scheduler.

Usage:
  py -3.12 scripts/settings_cli.py              # interactive menu
  py -3.12 scripts/settings_cli.py install [--dev]
  py -3.12 scripts/settings_cli.py uninstall
  py -3.12 scripts/settings_cli.py cleanup [--apply]
  py -3.12 scripts/settings_cli.py purge [--confirm PURGE]
  py -3.12 scripts/settings_cli.py configure
  py -3.12 scripts/settings_cli.py secrets
  py -3.12 scripts/settings_cli.py scheduler
  py -3.12 scripts/settings_cli.py startup-install
  py -3.12 scripts/settings_cli.py startup-uninstall
  py -3.12 scripts/settings_cli.py training-publish [--yes]
  py -3.12 scripts/settings_cli.py status

The cmd/sh wrappers (settings.bat, settings.sh) just call this file.
"""

from __future__ import annotations

import argparse
import os
import subprocess
import sys
from datetime import datetime
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
if str(ROOT) not in sys.path:
    sys.path.insert(0, str(ROOT))
PY = sys.executable

from scripts import startup  # noqa: E402  (ROOT must be on sys.path first)


def _run(cmd: list[str]) -> int:
    return subprocess.run(cmd, cwd=str(ROOT)).returncode


def install(dev: bool = False) -> int:
    """pip install (+ playwright browser) and verify the environment."""
    _run([PY, "-m", "pip", "install", "--upgrade", "pip"])
    requirements = "requirements-dev.txt" if dev else "requirements.txt"
    code = _run([PY, "-m", "pip", "install", "-r", requirements])
    if code != 0:
        print(f"[ERROR] pip install -r {requirements} failed.", file=sys.stderr)
        return code
    _run([PY, "-m", "pip", "check"])
    _run([PY, "-m", "playwright", "install", "chromium"])
    return _run([PY, str(ROOT / "scripts" / "verify_environment.py")])


def _stop_watchdog() -> None:
    try:
        from scripts import watchdog
        watchdog.RUNTIME_DIR.mkdir(parents=True, exist_ok=True)
        watchdog.STOP_PATH.write_text("stop", encoding="utf-8")
        print("watchdog: stop requested")
    except Exception as exc:
        print(f"watchdog stop skipped: {type(exc).__name__}")


def uninstall() -> int:
    """Stop the scheduler and remove the startup entry (packages stay)."""
    _stop_watchdog()
    try:
        removed, path = startup.remove_entry()
        if path is None:
            print("no startup entry on this platform")
        elif removed:
            print(f"removed: {path}")
        else:
            print(f"no startup entry at {path}")
    except OSError as exc:
        print(f"could not remove startup entry: {exc}")
    print("Python packages were left installed (remove them with pip if you want).")
    return 0


def startup_install() -> int:
    try:
        path = startup.install_entry(ROOT)
    except Exception as exc:
        print(f"could not install startup entry: {exc}", file=sys.stderr)
        return 1
    print(f"installed: {path}")
    return 0


def startup_uninstall() -> int:
    _stop_watchdog()
    try:
        removed, path = startup.remove_entry()
    except OSError as exc:
        print(f"could not remove startup entry: {exc}")
        return 1
    if path is None:
        print("startup entry is not available on this platform")
        return 0
    print(f"removed: {path}" if removed else f"no startup entry at {path}")
    return 0


def cleanup(apply: bool = False) -> int:
    """Retention-based cleanup of reports/logs (dry-run by default)."""
    mode = "--apply" if apply else "--dry-run"
    return _run([PY, "-m", "scripts.cleanup_outputs", mode])


def purge(confirm: str | None = None) -> int:
    """Irreversible purge of reports/ and logs/; needs the word PURGE."""
    if (confirm or "").strip() != "PURGE":
        try:
            confirm = input("Type exactly PURGE to confirm: ").strip()
        except (EOFError, KeyboardInterrupt):
            print()
            return 1
    if confirm != "PURGE":
        print("Aborted - confirmation did not match 'PURGE'.")
        return 1
    return _run([PY, "-m", "scripts.purge_outputs", "--confirm", "PURGE"])


def configure_menu() -> int:
    from scripts import configure
    return configure.menu()


def secrets() -> int:
    from scripts import secrets_cli
    return secrets_cli.cmd_menu(argparse.Namespace(scope="auto"))


def scheduler() -> int:
    from scripts import watchdog
    return watchdog.menu(watchdog.load_config(), watchdog.CONFIG_PATH)


def training_publish(yes: bool = False) -> int:
    from scripts import configure
    version = datetime.now().strftime("%Y-%m-%d")
    code = configure.export_training_pack(version)
    if code:
        return code
    return configure.publish_training_pack(version, yes=yes)


def status() -> int:
    print(f"python:  {sys.version.split()[0]}  ({PY})")
    print(f"project: {ROOT}")
    try:
        from scripts import watchdog
        pid, running = watchdog._read_pid()
        print(f"watchdog: {'running pid=' + str(pid) if running else 'stopped'}")
    except Exception as exc:
        print(f"watchdog: unavailable ({type(exc).__name__})")
    try:
        state, path = startup.status()
        print(f"startup: {state}" + (f" ({path})" if path else ""))
    except Exception as exc:
        print(f"startup: unavailable ({type(exc).__name__})")
    try:
        from scripts import configure
        configure.show()
    except Exception as exc:
        print(f"config: unavailable ({type(exc).__name__})")
    return 0


_OPTIONS = (
    ("1", "install (pip + playwright + verify)", install),
    ("2", "install --dev (test dependencies too)", lambda: install(dev=True)),
    ("3", "uninstall (stop watchdog + startup entry)", uninstall),
    ("4", "cleanup (dry-run)", cleanup),
    ("5", "cleanup --apply (retention policy)", lambda: cleanup(apply=True)),
    ("6", "purge outputs (typed confirmation)", purge),
    ("7", "configure menu (all non-secret settings)", configure_menu),
    ("8", "secrets menu (API keys, hidden input)", secrets),
    ("9", "scheduler menu (watchdog runs)", scheduler),
    ("10", "startup entry install", startup_install),
    ("11", "startup entry remove", startup_uninstall),
    ("12", "training pack export + publish", training_publish),
    ("13", "status", status),
)


def menu() -> int:
    """Interactive admin menu. Exits cleanly when stdin ends."""
    if not sys.stdin.isatty():
        print("settings menu needs an interactive terminal (use a subcommand instead)",
              file=sys.stderr)
        return 2
    while True:
        print()
        print("=== Settings menu ===")
        for key, label, _ in _OPTIONS:
            print(f"  {key:>2}) {label}")
        print("   0) exit")
        try:
            choice = input("Choice: ").strip().lower()
        except (EOFError, KeyboardInterrupt):
            print()
            return 0
        if choice in ("0", "q", "quit", "exit"):
            return 0
        action = next((fn for key, _, fn in _OPTIONS if key == choice), None)
        if action is None:
            print("unknown choice")
            continue
        try:
            code = action()
        except (ValueError, OSError) as exc:
            print(f"settings: {exc}", file=sys.stderr)
            code = 1
        print(f"(exit {code})")


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = parser.add_subparsers(dest="command")
    sub.add_parser("menu", help="Interactive menu (default).")
    install_cmd = sub.add_parser("install", help="pip install + playwright + verify.")
    install_cmd.add_argument("--dev", action="store_true", help="Use requirements-dev.txt.")
    sub.add_parser("uninstall", help="Stop the watchdog and remove the startup entry.")
    cleanup_cmd = sub.add_parser("cleanup", help="Retention cleanup (dry-run by default).")
    cleanup_cmd.add_argument("--apply", action="store_true", help="Apply the retention policy.")
    purge_cmd = sub.add_parser("purge", help="Irreversibly purge reports/ and logs/.")
    purge_cmd.add_argument("--confirm", default=None, help="Must be PURGE.")
    sub.add_parser("configure", help="Open the configure menu.")
    sub.add_parser("secrets", help="Open the secrets menu.")
    sub.add_parser("scheduler", help="Open the scheduler menu.")
    sub.add_parser("startup-install", help="Install the per-user startup entry.")
    sub.add_parser("startup-uninstall", help="Remove the per-user startup entry.")
    publish_cmd = sub.add_parser("training-publish", help="Export and publish a training pack.")
    publish_cmd.add_argument("--yes", action="store_true", help="Actually commit and push.")
    sub.add_parser("status", help="Show python, watchdog and config summary.")
    args = parser.parse_args(argv)

    if not args.command or args.command == "menu":
        return menu()
    if args.command == "install":
        return install(dev=args.dev)
    if args.command == "uninstall":
        return uninstall()
    if args.command == "cleanup":
        return cleanup(apply=args.apply)
    if args.command == "purge":
        return purge(args.confirm)
    if args.command == "configure":
        return configure_menu()
    if args.command == "secrets":
        return secrets()
    if args.command == "scheduler":
        return scheduler()
    if args.command == "startup-install":
        return startup_install()
    if args.command == "startup-uninstall":
        return startup_uninstall()
    if args.command == "training-publish":
        return training_publish(yes=args.yes)
    if args.command == "status":
        return status()
    return 1


if __name__ == "__main__":
    raise SystemExit(main())
