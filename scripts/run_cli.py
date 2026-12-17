"""Manual run CLI: one menu (and scriptable subcommands) for every run type.

Usage:
  py -3.12 scripts/run_cli.py                # interactive menu
  py -3.12 scripts/run_cli.py full           # full report with AI
  py -3.12 scripts/run_cli.py automated      # scheduled pipeline (day trader, live defaults)
  py -3.12 scripts/run_cli.py automated public   # public APIs only
  py -3.12 scripts/run_cli.py live           # automated + forced live flags
  py -3.12 scripts/run_cli.py t212-analysis
  py -3.12 scripts/run_cli.py t212-export

The cmd/sh wrappers (run.bat, run.sh) just call this file.
"""

from __future__ import annotations

import argparse
import os
import subprocess
import sys
from datetime import datetime
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
PY = sys.executable
CONFIG = "portfolio_config.json"


def _run(cmd: list[str], *, env: dict | None = None) -> int:
    return subprocess.run(cmd, cwd=str(ROOT), env=env).returncode


def _is_weekend() -> bool:
    return datetime.now().weekday() >= 5


def preflight() -> int:
    """Environment gate (same source of truth as the old preflight.bat)."""
    code = _run([PY, str(ROOT / "scripts" / "verify_environment.py")])
    if code != 0:
        print("\n[ERROR] Environment check failed - fix the items above before running.",
              file=sys.stderr)
        return 2
    return 0


def run_full() -> int:
    """Full report with AI (no day-trader block)."""
    env = dict(os.environ)
    env.setdefault("RUN_DEADLINE_SECONDS", "1800")
    env.setdefault("RUN_WATCHDOG_SECONDS", "2100")
    code = preflight()
    if code:
        return code
    return _run([PY, "portfolio_ai_assistant.py", "--config", CONFIG,
                 "--investment-engine", "--generate-full-report"], env=env)


def run_automated(mode: str = "auto", *, live: bool = False) -> int:
    """The scheduled pipeline: full report, day trader, live defaults.

    ``live`` forces the live-order switches (like the old run_live.bat); without
    it they are defaults that external environment values can override.
    """
    if _is_weekend():
        print("Weekend - markets are closed, no run needed.")
        return 0
    code = preflight()
    if code:
        return code
    env = dict(os.environ)
    live_flags = {
        "T212_LIVE_ORDER_ENABLED": "1",
        "T212_LIVE_ACK": "I_UNDERSTAND_LIVE_TRADING",
        "T212_LIVE_BUY_AUTO_APPROVE": "1",
    }
    for key, value in live_flags.items():
        if live:
            env[key] = value
        else:
            env.setdefault(key, value)
    env.setdefault("AUTO_UPDATE", "1")
    env.setdefault("RUN_DEADLINE_SECONDS", "1800")
    env.setdefault("RUN_WATCHDOG_SECONDS", "2100")
    command = [PY, "portfolio_ai_assistant.py", "--config", CONFIG,
               "--investment-engine", "--generate-full-report",
               "--execution-mode", mode, "--branches", "both",
               "--day-trader", "--day-trader-plan", "--day-trader-allow-orders"]
    if str(env.get("AUTO_UPDATE", "1")) != "0":
        command.append("--auto-update")
    code = _run(command, env=env)
    # Score past decisions (auto, non-blocking).
    subprocess.run([PY, "scripts/score_decisions.py"], cwd=str(ROOT),
                   stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    return code


def t212_analysis() -> int:
    code = _run([PY, "-m", "trading212.integration", "--health", "--config", "api.env"])
    if code != 0:
        print("[ERROR] Trading212 connection failed.", file=sys.stderr)
        return 1
    return _run([PY, "-m", "trading212.integration", "--analyze", "--config", "api.env"])


def t212_export() -> int:
    (ROOT / "reports").mkdir(exist_ok=True)
    return _run([PY, "-m", "trading212.integration", "--export",
                 "reports/t212_portfolio.json", "--config", "api.env"])


_OPTIONS = (
    ("1", "Full report with AI", run_full),
    ("2", "Automated pipeline (auto mode, day trader, live defaults)", lambda: run_automated("auto")),
    ("3", "Automated pipeline - public APIs only", lambda: run_automated("public")),
    ("4", "Automated pipeline - locals only", lambda: run_automated("locals")),
    ("5", "Live trading run (forces live flags)", lambda: run_automated("auto", live=True)),
    ("6", "Trading212 analysis only", t212_analysis),
    ("7", "Trading212 portfolio export", t212_export),
)


def menu() -> int:
    """Interactive run menu. Exits cleanly when stdin ends."""
    if not sys.stdin.isatty():
        print("run menu needs an interactive terminal (use a subcommand instead)",
              file=sys.stderr)
        return 2
    while True:
        print()
        print("=== Run menu ===")
        for key, label, _ in _OPTIONS:
            print(f"  {key}) {label}")
        print("  0) exit")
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
        code = action()
        print(f"(exit {code})")


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = parser.add_subparsers(dest="command")
    sub.add_parser("menu", help="Interactive menu (default).")
    sub.add_parser("full", help="Full report with AI.")
    automated = sub.add_parser("automated", help="Scheduled pipeline with day trader.")
    automated.add_argument("mode", nargs="?", default="auto", choices=("auto", "public", "locals"))
    live = sub.add_parser("live", help="Automated pipeline with forced live flags.")
    live.add_argument("mode", nargs="?", default="auto", choices=("auto", "public", "locals"))
    sub.add_parser("t212-analysis", help="Trading212 health check + AI analysis.")
    sub.add_parser("t212-export", help="Export the Trading212 portfolio to JSON.")
    args = parser.parse_args(argv)

    if not args.command or args.command == "menu":
        return menu()
    if args.command == "full":
        return run_full()
    if args.command == "automated":
        return run_automated(args.mode)
    if args.command == "live":
        return run_automated(args.mode, live=True)
    if args.command == "t212-analysis":
        return t212_analysis()
    if args.command == "t212-export":
        return t212_export()
    return 1


if __name__ == "__main__":
    raise SystemExit(main())
