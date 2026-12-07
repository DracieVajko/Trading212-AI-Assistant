"""Configure non-secret settings and check that secrets are present.

Secrets themselves are never written or printed here: this CLI only reports
whether a variable is set (True/False) and points at the secrets file.

Usage:
  py -3.12 scripts/configure.py show
  py -3.12 scripts/configure.py check
  py -3.12 scripts/configure.py set broker alpaca
  py -3.12 scripts/configure.py set environment paper|live
"""

from __future__ import annotations

import argparse
import json
import os
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
if str(ROOT) not in sys.path:
    sys.path.insert(0, str(ROOT))

CONFIG_PATH = ROOT / "portfolio_config.json"
WATCHDOG_PATH = ROOT / "watchdog.json"

BROKER_NAMES = ("manual", "alpaca", "ibkr", "saxo", "t212")
ENVIRONMENTS = ("paper", "live")

SECRET_NAMES = (
    "ALPACA_API_KEY_ID",
    "ALPACA_API_SECRET_KEY",
    "TRADING212_API_KEY",
    "TRADING212_API_SECRET",
    "IBKR_GATEWAY_TOKEN",
    "SAXO_ACCESS_TOKEN",
    "NOTIFY_EMAIL",
    "NOTIFY_EMAIL_PASSWORD",
    "NOTIFY_EMAIL_TO",
    "NOTIFY_NTFY_TOPIC",
    "GEMINI_API_KEY",
    "GEMINI_API_KEY_ALT",
    "OPENROUTER_API_KEY",
    "GROQ_API_KEY",
    "OMNIROUTE_API_KEY",
    "OPENCODE_ZEN_API_KEY",
    "SEC_USER_AGENT",
)


def _load(path: Path) -> dict:
    if not path.is_file():
        return {}
    data = json.loads(path.read_text(encoding="utf-8"))
    if not isinstance(data, dict):
        raise ValueError(f"{path.name} must be a JSON object")
    return data


def _save(path: Path, data: dict) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    tmp = path.with_suffix(path.suffix + ".tmp")
    tmp.write_text(json.dumps(data, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    tmp.replace(path)


def _settings(config: dict) -> dict:
    settings = config.setdefault("settings", {})
    if not isinstance(settings, dict):
        raise ValueError("settings must be an object")
    return settings


def _watchlist(settings: dict) -> list[str]:
    watch = settings.get("watchlist") or {}
    values = watch.get("manual_tickers") if isinstance(watch, dict) else None
    return [str(v).strip().upper() for v in (values or []) if str(v).strip()]


def show() -> int:
    config = _load(CONFIG_PATH)
    settings = _settings(config)
    print(f"config: {CONFIG_PATH}")
    print(f"broker: {settings.get('broker', 'alpaca')}")
    print(f"environment: {settings.get('broker_environment', 'paper')}")
    print(f"watchlist: {', '.join(_watchlist(settings)) or '(empty)'}")
    watchdog = _load(WATCHDOG_PATH)
    runs = watchdog.get("runs") if isinstance(watchdog.get("runs"), list) else []
    print(f"watchdog runs: {', '.join(str(r) for r in runs) or '(not configured)'}")
    print(f"watchdog command: {watchdog.get('command', 'run_automated.bat')}")
    return 0


def check() -> int:
    from investment_engine.secrets import load_secrets, secrets_path

    found = load_secrets()
    print(f"secrets file: {secrets_path()} ({'found' if found else 'missing'})")
    print("presence (values are never printed):")
    for name in SECRET_NAMES:
        print(f"  {name}: {'set' if os.getenv(name) else 'missing'}")
    return 0


def set_value(key: str, value: str) -> int:
    key = key.strip().lower()
    value = value.strip()
    if key == "broker":
        if value.lower() not in BROKER_NAMES:
            print(f"configure: broker must be one of {', '.join(BROKER_NAMES)}", file=sys.stderr)
            return 1
        field, value = "broker", value.lower()
    elif key == "environment":
        if value.lower() not in ENVIRONMENTS:
            print(
                f"configure: environment must be one of {', '.join(ENVIRONMENTS)}",
                file=sys.stderr,
            )
            return 1
        field, value = "broker_environment", value.lower()
    else:
        print("configure: keys are broker, environment", file=sys.stderr)
        return 1

    config = _load(CONFIG_PATH)
    settings = _settings(config)
    settings[field] = value
    _save(CONFIG_PATH, config)
    print(f"{field}: {value}")
    if field == "broker_environment" and value == "live":
        print(
            "note: live orders still need the broker's own switch "
            "(ALPACA_LIVE_ORDER_ENABLED + ALPACA_LIVE_ACK)"
        )
    return 0


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="command", required=True)
    sub.add_parser("show")
    sub.add_parser("check")
    setter = sub.add_parser("set")
    setter.add_argument("key")
    setter.add_argument("value")
    args = parser.parse_args(argv)

    try:
        if args.command == "show":
            return show()
        if args.command == "check":
            return check()
        if args.command == "set":
            return set_value(args.key, args.value)
    except (ValueError, OSError) as exc:
        print(f"configure: {exc}", file=sys.stderr)
        return 1
    return 1


if __name__ == "__main__":
    raise SystemExit(main())
