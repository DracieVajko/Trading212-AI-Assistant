"""Create and update api.env secrets from the command line.

Values are typed into a hidden prompt (getpass) and are never echoed or
printed. The destination is chosen with ``--scope``:

  auto (default)  the user location (~/.portfolio-secrets/api.env) when this
                  directory is an agent workspace, so the agent never sees the
                  file; otherwise the project-local api.env
  project         ./api.env
  user            ~/.portfolio-secrets/api.env

Usage:
  py -3.12 scripts/secrets_cli.py init [--scope auto|project|user]
  py -3.12 scripts/secrets_cli.py set KEY [--scope auto|project|user]
  py -3.12 scripts/secrets_cli.py menu [--scope auto|project|user]
  py -3.12 scripts/secrets_cli.py status
  py -3.12 scripts/secrets_cli.py check
  py -3.12 scripts/secrets_cli.py path
"""

from __future__ import annotations

import argparse
import getpass
import os
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
if str(ROOT) not in sys.path:
    sys.path.insert(0, str(ROOT))

from investment_engine import secrets  # noqa: E402

TEMPLATE_PATH = ROOT / "api.env.example"

# Key -> human label. These are offered by ``init`` and verified by ``check``.
CORE_KEYS: dict[str, str] = {
    "TRADING212_API_KEY": "Trading 212 LIVE API key",
    "TRADING212_API_SECRET": "Trading 212 LIVE API secret",
    "TRADING212_ACCOUNT_ID": "Trading 212 account id (optional)",
    "T212_DEMO_API_KEY": "Trading 212 DEMO API key",
    "T212_DEMO_API_SECRET": "Trading 212 DEMO API secret",
    "UNSLOTH_API_KEY": "Unsloth Desktop API key",
}

# Files that mark a directory as an agent workspace. When one is present the
# auto scope keeps secrets outside the project so the agent can never see them.
AGENT_MARKERS = (
    "opencode.json",
    "opencode.jsonc",
    "AGENTS.md",
    "CLAUDE.md",
    ".opencode",
    ".claude",
)

# Keys without which a run cannot reach the broker at all.
REQUIRED_KEYS = ("TRADING212_API_KEY", "TRADING212_API_SECRET")

#: Extra keys offered by the interactive menu: LLM providers and other
#: platforms live in the same file. ``check`` keeps its CORE_KEYS semantics.
EXTRA_MENU_KEYS: dict[str, str] = {
    "GEMINI_API_KEY": "Gemini API key",
    "GEMINI_API_KEY_ALT": "Gemini second key (separate quota)",
    "OPENROUTER_API_KEY": "OpenRouter API key",
    "OPENROUTER_API_KEY_ALT": "OpenRouter second key",
    "GROQ_API_KEY": "Groq API key",
    "OMNIROUTE_API_KEY": "OmniRoute API key",
    "OPENCODE_ZEN_API_KEY": "OpenCode Zen API key",
}


def agent_in_directory(directory: Path) -> bool:
    """True when the directory is an agent workspace (agent config present)."""
    return any((Path(directory) / marker).exists() for marker in AGENT_MARKERS)


def resolve_scope(scope: str, directory: Path = ROOT) -> tuple[Path, str]:
    """Pick the secrets destination and explain the choice.

    auto: the user location when an agent works in this directory (so the
    agent never sees the file), the project api.env otherwise.
    """
    if scope == "user":
        return secrets.USER_SECRETS_PATH, "explicit --scope user"
    if scope == "project":
        return secrets.PROJECT_SECRETS_PATH, "explicit --scope project"
    if agent_in_directory(directory):
        return secrets.USER_SECRETS_PATH, "agent workspace detected - secrets stay outside the project"
    return secrets.PROJECT_SECRETS_PATH, "no agent in this directory - project-local api.env"


def read_env(path: Path) -> dict[str, str]:
    """Parse KEY=VALUE lines. Never callers print the values."""
    values: dict[str, str] = {}
    if not path.is_file():
        return values
    for raw in path.read_text(encoding="utf-8").splitlines():
        line = raw.strip()
        if not line or line.startswith("#") or "=" not in line:
            continue
        key, _, value = line.partition("=")
        values[key.strip()] = value.strip()
    return values


def _format_value(value: str) -> str:
    if any(ch in value for ch in ' #"\t'):
        escaped = value.replace("\\", "\\\\").replace('"', '\\"')
        return f'"{escaped}"'
    return value


def update_env(path: Path, updates: dict[str, str]) -> None:
    """Update values in place, preserving comments and unrelated lines."""
    lines = path.read_text(encoding="utf-8").splitlines() if path.is_file() else []
    remaining = dict(updates)
    out: list[str] = []
    for raw in lines:
        stripped = raw.strip()
        if stripped and not stripped.startswith("#") and "=" in stripped:
            key = stripped.partition("=")[0].strip()
            if key in remaining:
                out.append(f"{key}={_format_value(remaining.pop(key))}")
                continue
        out.append(raw)
    for key in sorted(remaining):
        out.append(f"{key}={_format_value(remaining[key])}")
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text("\n".join(out).rstrip("\n") + "\n", encoding="utf-8")


def _write_template(path: Path) -> None:
    """Create the file from api.env.example with every KEY= line commented out."""
    if TEMPLATE_PATH.is_file():
        body = []
        for raw in TEMPLATE_PATH.read_text(encoding="utf-8").splitlines():
            stripped = raw.strip()
            if stripped and not stripped.startswith("#") and "=" in stripped:
                body.append(f"# {raw}")
            else:
                body.append(raw)
        text = "\n".join(body)
    else:
        text = "# Secrets for Portfolio AI Assistant. Filled by scripts/secrets_cli.py."
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text.rstrip("\n") + "\n", encoding="utf-8")


def _prompt(key: str, label: str, existing: bool) -> str | None:
    hint = " [already set - Enter keeps it]" if existing else " [Enter skips]"
    try:
        value = getpass.getpass(f"{key} ({label}){hint}: ")
    except (EOFError, KeyboardInterrupt):
        print()
        return None
    value = value.strip()
    if not value:
        return None
    if "\n" in value or "\r" in value:
        print(f"{key}: value must be a single line - skipped")
        return None
    return value


def cmd_init(args: argparse.Namespace) -> int:
    path, why = resolve_scope(args.scope)
    print(f"secrets destination: {path} ({why})")
    if not path.is_file():
        _write_template(path)
        print(f"created template: {path}")
    else:
        print(f"secrets file: {path}")
    current = read_env(path)
    updates: dict[str, str] = {}
    for key, label in CORE_KEYS.items():
        value = _prompt(key, label, existing=key in current)
        if value is not None:
            updates[key] = value
    if updates:
        update_env(path, updates)
        print(f"updated {len(updates)} key(s) in {path}")
    else:
        print("no changes")
    return 0


def cmd_set(args: argparse.Namespace) -> int:
    path, why = resolve_scope(args.scope)
    print(f"secrets destination: {path} ({why})")
    current = read_env(path)
    label = CORE_KEYS.get(args.key, "custom key")
    value = _prompt(args.key, label, existing=args.key in current)
    if value is None:
        print("no change")
        return 1
    update_env(path, {args.key: value})
    print(f"{args.key}: updated in {path}")
    return 0


def cmd_status(_: argparse.Namespace) -> int:
    path = secrets.secrets_path()
    print(f"secrets file: {path} ({'found' if path.is_file() else 'missing'})")
    for key in read_env(path):
        print(f"  {key}: set")
    if not path.is_file():
        print("  create it with: py -3.12 scripts/secrets_cli.py init")
    return 0


def cmd_check(_: argparse.Namespace) -> int:
    path = secrets.secrets_path()
    file_values = read_env(path)
    missing: list[str] = []
    for key, label in CORE_KEYS.items():
        present = bool(file_values.get(key) or os.environ.get(key))
        print(f"  {key}: {'OK' if present else 'missing'} ({label})")
        if not present and key in REQUIRED_KEYS:
            missing.append(key)
    if missing:
        print(f"broker keys missing: {', '.join(missing)} -> py -3.12 scripts/secrets_cli.py init")
        return 1
    return 0


def cmd_path(_: argparse.Namespace) -> int:
    print(f"active:  {secrets.secrets_path()}")
    print(f"project: {secrets.PROJECT_SECRETS_PATH} ({'found' if secrets.PROJECT_SECRETS_PATH.is_file() else 'missing'})")
    print(f"user:    {secrets.USER_SECRETS_PATH} ({'found' if secrets.USER_SECRETS_PATH.is_file() else 'missing'})")
    return 0


def _broker_health() -> None:
    """Read-only broker check through the existing helper (OK/FAILED only).

    Keys are loaded by the helper itself; nothing sensitive is printed here.
    """
    helper = ROOT / "tools" / "t212_cli.py"
    if not helper.is_file():
        print("broker health: helper not found (tools/t212_cli.py)")
        return
    try:
        completed = subprocess.run(
            [sys.executable, str(helper), "--health"],
            cwd=str(ROOT), capture_output=True, text=True, timeout=180,
        )
    except (OSError, subprocess.TimeoutExpired) as exc:
        print(f"broker health: could not run ({type(exc).__name__})")
        return
    lines = (completed.stdout or "").strip().splitlines()
    verdict = lines[-1] if lines else "no output"
    print(f"broker health: {verdict} (exit {completed.returncode})")


def cmd_menu(args: argparse.Namespace) -> int:
    """Interactive secrets manager: set keys, status, check, broker health.

    Values are only ever typed into a hidden getpass prompt - never echoed,
    printed or logged. Exits cleanly when stdin ends.
    """
    if not sys.stdin.isatty():
        print("menu needs an interactive terminal")
        return 2
    path, why = resolve_scope(args.scope)
    keys = list({**CORE_KEYS, **EXTRA_MENU_KEYS}.items())
    while True:
        current = read_env(path)
        print()
        print(f"secrets file: {path} ({why})")
        for index, (key, label) in enumerate(keys, 1):
            state = "[set]" if key in current else "[missing]"
            print(f"  {index:>2}) {key:<24} {state:<10} {label}")
        print("  u) update a key by number   c) custom key")
        print("  i) init/update all core     k) check required keys")
        print("  p) show secrets path        h) broker health (read-only)")
        print("  0) exit")
        try:
            choice = input("Choice: ").strip().lower()
        except (EOFError, KeyboardInterrupt):
            print()
            return 0
        if choice in ("0", "q", "quit", "exit"):
            return 0
        if choice == "u":
            raw = input(f"key number [1-{len(keys)}]: ").strip()
            try:
                key, label = keys[int(raw) - 1]
            except (ValueError, IndexError):
                print("invalid key number")
                continue
            value = _prompt(key, label, existing=key in current)
            if value is None:
                print("no change")
                continue
            update_env(path, {key: value})
            print(f"{key}: updated")
        elif choice == "c":
            try:
                key = input("key name (e.g. ALPACA_API_KEY): ").strip().upper()
            except (EOFError, KeyboardInterrupt):
                print()
                return 0
            if not key:
                continue
            value = _prompt(key, "custom key", existing=key in current)
            if value is not None:
                update_env(path, {key: value})
                print(f"{key}: updated")
        elif choice == "i":
            cmd_init(args)
        elif choice == "k":
            cmd_check(args)
        elif choice == "p":
            cmd_path(args)
        elif choice == "h":
            _broker_health()
        else:
            print("unknown choice")


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = parser.add_subparsers(dest="command", required=True)

    def _scope(p: argparse.ArgumentParser) -> None:
        p.add_argument("--scope", choices=("auto", "project", "user"), default="auto",
                       help="auto = user dir in an agent workspace, project api.env otherwise")

    init = sub.add_parser("init", help="Create the file and prompt for core keys.")
    _scope(init)
    init.set_defaults(func=cmd_init)

    set_cmd = sub.add_parser("set", help="Set or replace one key (hidden prompt).")
    set_cmd.add_argument("key")
    _scope(set_cmd)
    set_cmd.set_defaults(func=cmd_set)

    status = sub.add_parser("status", help="Show which keys are set (no values).")
    status.set_defaults(func=cmd_status)

    menu = sub.add_parser("menu", help="Interactive menu: set keys, status, check, broker health.")
    _scope(menu)
    menu.set_defaults(func=cmd_menu)

    check = sub.add_parser("check", help="Verify the keys a run needs are present.")
    check.set_defaults(func=cmd_check)

    path = sub.add_parser("path", help="Show which secrets file is used.")
    path.set_defaults(func=cmd_path)

    args = parser.parse_args(argv)
    return int(args.func(args))


if __name__ == "__main__":
    raise SystemExit(main())
