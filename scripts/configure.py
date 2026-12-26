"""Configure non-secret settings and check that secrets are present.

Secrets themselves are never written or printed here: this CLI only reports
whether a variable is set (True/False) and points at the secrets file.

Usage:
  py -3.12 scripts/configure.py show
  py -3.12 scripts/configure.py check
  py -3.12 scripts/configure.py menu
  py -3.12 scripts/configure.py set broker alpaca
  py -3.12 scripts/configure.py set environment paper|live
  py -3.12 scripts/configure.py set demo on|off
  py -3.12 scripts/configure.py set live on|off
  py -3.12 scripts/configure.py config get day_trader.execution.live_enabled
  py -3.12 scripts/configure.py config set day_trader.execution.max_order_eur 250
  py -3.12 scripts/configure.py config unset day_trader.execution.live_max_order_eur
  py -3.12 scripts/configure.py runs --limit 5

Provider/model management:
  py -3.12 scripts/configure.py providers
  py -3.12 scripts/configure.py provider unsloth
  py -3.12 scripts/configure.py model decision unsloth/NVIDIA-Nemotron-3.5-Bolt-E4B-GGUF
  py -3.12 scripts/configure.py local-model unsloth huihui-ai/Huihui-Qwythos-9B-Claude-Mythos-5-1M-abliterated-GGUF
  py -3.12 scripts/configure.py priority unsloth,ollama,lmstudio
  py -3.12 scripts/configure.py toggle lmstudio off
"""

from __future__ import annotations

import argparse
import json
import os
import subprocess
import sys
from datetime import datetime
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
if str(ROOT) not in sys.path:
    sys.path.insert(0, str(ROOT))

CONFIG_PATH = ROOT / "portfolio_config.json"
WATCHDOG_PATH = ROOT / "watchdog.json"
REPORTS_DIR = ROOT / "reports"
TRAINING_DIR = ROOT / "training_pack"
PACK_REPO = ROOT.parent / "portfolio-training-pack"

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
    "UNSLOTH_API_KEY",
    "SEC_USER_AGENT",
)

_MISSING = object()

# --- provider/model management -------------------------------------------------
PROVIDER_NAMES = (
    "auto", "lmstudio", "ollama", "unsloth", "gemini", "gemini_alt",
    "openrouter", "groq", "omniroute", "opencode_zen",
)
STAGE_MODEL_FIELDS = {
    "decision": "decision_model",
    "writer": "writer_model",
    "finance": "finance_model",
    "thinking": "thinking_model",
    "fallback": "local_fallback_model",
}
#: id -> (enabled field, base-url field, model field, default base URL)
LOCAL_PROVIDERS = {
    "lmstudio": ("lmstudio_enabled", "lm_studio_base_url", "lm_studio_model", "http://127.0.0.1:1234/v1"),
    "ollama": ("ollama_enabled", "ollama_base_url", "ollama_model", "http://127.0.0.1:11434"),
    "unsloth": ("unsloth_enabled", "unsloth_base_url", "unsloth_model", "http://127.0.0.1:8888/v1"),
    # Any other OpenAI-compatible server (Kolibri, KoboldCpp, vLLM, ...).
    "custom_openai": ("custom_openai_enabled", "custom_openai_base_url", "custom_openai_model", "http://127.0.0.1:8080/v1"),
}
#: id -> environment name of its API key (presence is reported, never the value).
PROVIDER_KEY_NAMES = {
    "unsloth": "UNSLOTH_API_KEY",
    "gemini": "GEMINI_API_KEY",
    "gemini_alt": "GEMINI_API_KEY_ALT",
    "openrouter": "OPENROUTER_API_KEY",
    "groq": "GROQ_API_KEY",
    "omniroute": "OMNIROUTE_API_KEY",
    "opencode_zen": "OPENCODE_ZEN_API_KEY",
}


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
    watch = settings.get("watchlist")
    if isinstance(watch, list):
        values = watch
    elif isinstance(watch, dict):
        values = watch.get("manual_tickers")
    else:
        values = None
    return [str(v).strip().upper() for v in (values or []) if str(v).strip()]


def _execution(settings: dict) -> dict:
    day_trader = settings.get("day_trader")
    execution = day_trader.get("execution") if isinstance(day_trader, dict) else None
    return execution if isinstance(execution, dict) else {}


def _flag(value: object, default: bool) -> str:
    if value is None:
        return f"{'on' if default else 'off'} (default)"
    return "on" if bool(value) else "off"


def show() -> int:
    config = _load(CONFIG_PATH)
    settings = _settings(config)
    execution = _execution(settings)
    print(f"config: {CONFIG_PATH}")
    print(f"broker: {settings.get('broker', 'alpaca')}")
    print(f"environment: {settings.get('broker_environment', 'paper')}")
    print(f"demo account: {_flag(execution.get('demo_enabled'), True)}")
    print(f"live account: {_flag(execution.get('live_enabled'), False)}")
    print(f"max order EUR: {execution.get('max_order_eur', '(default 50)')}")
    print(f"max sell EUR: {execution.get('max_sell_eur', '(default 100)')}")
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


def _parse_value(raw: str):
    """JSON when it parses (true, 250, ["A"]), plain string otherwise."""
    text = raw.strip()
    try:
        return json.loads(text)
    except json.JSONDecodeError:
        return text


def _path_parts(path: str) -> list[str]:
    parts = [part.strip() for part in str(path or "").split(".") if part.strip()]
    if not parts:
        raise ValueError("empty config path")
    return parts


def get_path(data: dict, path: str):
    current = data
    for part in _path_parts(path):
        if not isinstance(current, dict) or part not in current:
            return _MISSING
        current = current[part]
    return current


def set_path(data: dict, path: str, value) -> None:
    parts = _path_parts(path)
    current = data
    for part in parts[:-1]:
        nxt = current.get(part)
        if not isinstance(nxt, dict):
            nxt = {}
            current[part] = nxt
        current = nxt
    current[parts[-1]] = value


def unset_path(data: dict, path: str) -> bool:
    parts = _path_parts(path)
    current = data
    for part in parts[:-1]:
        if not isinstance(current, dict) or part not in current:
            return False
        current = current[part]
    if isinstance(current, dict) and parts[-1] in current:
        del current[parts[-1]]
        return True
    return False


def config_command(action: str, path: str, value: str | None = None) -> int:
    config = _load(CONFIG_PATH)
    if action == "get":
        found = get_path(config, path)
        if found is _MISSING:
            print(f"{path}: (not set)", file=sys.stderr)
            return 1
        if isinstance(found, (dict, list)):
            print(json.dumps(found, indent=2, ensure_ascii=False))
        elif isinstance(found, bool):
            print(f"{path}: {'true' if found else 'false'}")
        else:
            print(f"{path}: {found}")
        return 0
    if action == "set":
        if value is None:
            print("configure: config set needs a value", file=sys.stderr)
            return 1
        parsed = _parse_value(value)
        set_path(config, path, parsed)
        _save(CONFIG_PATH, config)
        print(f"{path} = {json.dumps(parsed, ensure_ascii=False)}")
        return 0
    if action == "unset":
        if not unset_path(config, path):
            print(f"{path}: (not set)", file=sys.stderr)
            return 1
        _save(CONFIG_PATH, config)
        print(f"{path}: removed")
        return 0
    print(f"configure: unknown config action {action}", file=sys.stderr)
    return 1


def list_runs(limit: int = 10, base: Path = REPORTS_DIR) -> int:
    """List recent run artifacts (directories and digest files), newest first."""
    entries = []
    if base.is_dir():
        for path in base.rglob("*"):
            if path.is_dir():
                files = sum(1 for f in path.iterdir() if f.is_file())
                if files == 0:
                    continue
                entries.append((path.stat().st_mtime, path, "dir", files))
            elif path.suffix.lower() in (".md", ".json", ".csv", ".log"):
                entries.append((path.stat().st_mtime, path, "file", 1))
    entries.sort(key=lambda e: e[0], reverse=True)
    if not entries:
        print(f"(no run outputs under {base})")
        return 0
    for mtime, path, kind, count in entries[: max(1, int(limit))]:
        stamp = datetime.fromtimestamp(mtime).strftime("%Y-%m-%d %H:%M")
        rel = path.relative_to(base).as_posix()
        extra = f"{count} files" if kind == "dir" else f"{path.stat().st_size} B"
        print(f"{stamp}  {rel}  ({extra})")
    return 0


def _toggle(raw: str) -> bool | None:
    value = str(raw or "").strip().lower()
    if value in ("1", "true", "on", "yes", "enabled", "enable"):
        return True
    if value in ("0", "false", "off", "no", "disabled", "disable"):
        return False
    return None


def set_value(key: str, value: str) -> int:
    key = key.strip().lower()
    value = value.strip()
    if key == "broker":
        alias = {"trading212": "t212"}
        value = alias.get(value.lower(), value.lower())
        if value not in BROKER_NAMES:
            print(f"configure: broker must be one of {', '.join(BROKER_NAMES)} "
                  f"(trading212 = t212)", file=sys.stderr)
            return 1
        field = "broker"
    elif key == "environment":
        if value.lower() not in ENVIRONMENTS:
            print(
                f"configure: environment must be one of {', '.join(ENVIRONMENTS)}",
                file=sys.stderr,
            )
            return 1
        field, value = "broker_environment", value.lower()
    elif key in ("demo", "live"):
        enabled = _toggle(value)
        if enabled is None:
            print(f"configure: {key} expects on/off", file=sys.stderr)
            return 1
        config = _load(CONFIG_PATH)
        settings = _settings(config)
        day_trader = settings.setdefault("day_trader", {})
        if not isinstance(day_trader, dict):
            print("configure: settings.day_trader must be an object", file=sys.stderr)
            return 1
        execution = day_trader.setdefault("execution", {})
        if not isinstance(execution, dict):
            print("configure: settings.day_trader.execution must be an object", file=sys.stderr)
            return 1
        execution[f"{key}_enabled"] = enabled
        _save(CONFIG_PATH, config)
        print(f"{key}_enabled: {'on' if enabled else 'off'}")
        print(
            "note: switching accounts also needs --day-trader-allow-orders and, "
            "for live, T212_LIVE_ORDER_ENABLED + T212_LIVE_ACK"
        )
        return 0
    else:
        print("configure: keys are broker, environment, demo, live", file=sys.stderr)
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


def show_providers() -> int:
    """Provider/model overview. API keys are reported as set/missing only."""
    from investment_engine.secrets import load_secrets, secrets_path

    load_secrets()
    config = _load(CONFIG_PATH)
    settings = _settings(config)
    path = secrets_path()
    print(f"config: {CONFIG_PATH}")
    print(f"secrets: {path} ({'found' if path.is_file() else 'missing'})")
    print(f"primary provider: {settings.get('provider', 'auto')}")
    print(f"execution mode: {settings.get('execution_mode', 'auto')}")
    print(f"provider priority: {settings.get('provider_priority') or '(built-in order)'}")
    print("models per stage:")
    for stage, field in STAGE_MODEL_FIELDS.items():
        print(f"  {stage:10s} {settings.get(field) or '(default)'}")
    print("local providers:")
    from investment_engine.config.settings import EngineSettings
    effective = EngineSettings.from_mapping(settings)
    for pid, (enabled_field, base_field, model_field, default_base) in LOCAL_PROVIDERS.items():
        # Effective value: the engine defaults matter (custom_openai is off
        # unless enabled), never "missing key means on".
        enabled = getattr(effective, enabled_field, True)
        print(
            f"  {pid:10s} {'on ' if enabled else 'off'}  "
            f"{settings.get(base_field) or default_base}  model={settings.get(model_field) or '(default)'}"
        )
    print("api keys (presence only):")
    for pid, key_name in PROVIDER_KEY_NAMES.items():
        print(f"  {pid:12s} {key_name}: {'set' if os.getenv(key_name) else 'missing'}")
    return 0


def set_provider(name: str) -> int:
    name = name.strip().lower()
    if name not in PROVIDER_NAMES:
        print(f"configure: provider must be one of {', '.join(PROVIDER_NAMES)}", file=sys.stderr)
        return 1
    config = _load(CONFIG_PATH)
    _settings(config)["provider"] = name
    _save(CONFIG_PATH, config)
    print(f"provider: {name}")
    return 0


def set_stage_model(stage: str, model_id: str) -> int:
    field = STAGE_MODEL_FIELDS.get(stage.strip().lower())
    if field is None:
        print(f"configure: model stage must be one of {', '.join(STAGE_MODEL_FIELDS)}", file=sys.stderr)
        return 1
    config = _load(CONFIG_PATH)
    _settings(config)[field] = model_id.strip()
    _save(CONFIG_PATH, config)
    print(f"{field}: {model_id.strip()}")
    return 0


def set_local_model(provider: str, model_id: str) -> int:
    entry = LOCAL_PROVIDERS.get(provider.strip().lower())
    if entry is None:
        print(f"configure: local-model supports {', '.join(LOCAL_PROVIDERS)}", file=sys.stderr)
        return 1
    config = _load(CONFIG_PATH)
    _settings(config)[entry[2]] = model_id.strip()
    _save(CONFIG_PATH, config)
    print(f"{entry[2]}: {model_id.strip()}")
    return 0


def priority_command(value: str | None) -> int:
    config = _load(CONFIG_PATH)
    settings = _settings(config)
    if value is None:
        print(settings.get("provider_priority") or "(built-in order)")
        return 0
    ids = [part.strip().lower() for part in value.split(",") if part.strip()]
    known = set(PROVIDER_NAMES) - {"auto"}
    unknown = [pid for pid in ids if pid not in known]
    if unknown:
        print(f"configure: unknown provider id(s): {', '.join(unknown)}; "
              f"known: {', '.join(sorted(known))}", file=sys.stderr)
        return 1
    settings["provider_priority"] = ",".join(ids)
    _save(CONFIG_PATH, config)
    print(f"provider_priority: {','.join(ids)}")
    return 0


def toggle_local(provider: str, state: str) -> int:
    entry = LOCAL_PROVIDERS.get(provider.strip().lower())
    if entry is None:
        print(f"configure: toggle supports {', '.join(LOCAL_PROVIDERS)}", file=sys.stderr)
        return 1
    enabled = _toggle(state)
    if enabled is None:
        print(f"configure: {provider} expects on/off", file=sys.stderr)
        return 1
    config = _load(CONFIG_PATH)
    _settings(config)[entry[0]] = enabled
    _save(CONFIG_PATH, config)
    print(f"{entry[0]}: {'on' if enabled else 'off'}")
    return 0


def _menu_ask(prompt: str) -> str | None:
    try:
        return input(prompt).strip()
    except (EOFError, KeyboardInterrupt):
        print()
        return None


def _training_packs(base: Path | None = None) -> list[tuple[str, Path]]:
    """Local packs as (version, path), newest version first."""
    folder = Path(base or TRAINING_DIR)
    entries: list[tuple[str, Path]] = []
    if not folder.is_dir():
        return entries
    for child in folder.iterdir():
        if child.is_dir() and child.name.startswith("v"):
            entries.append((child.name[1:], child))
        elif child.is_file() and child.name.startswith("training_pack_") and child.suffix == ".zip":
            entries.append((child.stem[len("training_pack_"):], child))
    entries.sort(key=lambda entry: entry[0], reverse=True)
    return entries


def _published_pack(repo: Path | None = None) -> str:
    """Version in the private pack repo's latest.json ('' when unavailable)."""
    latest = Path(repo or PACK_REPO) / "latest.json"
    try:
        return str(json.loads(latest.read_text(encoding="utf-8")).get("version") or "")
    except (OSError, ValueError):
        return ""


def export_training_pack(version: str | None = None) -> int:
    """Export a sanitized pack from local data into training_pack/."""
    from investment_engine.product import training_pack as pack

    version = (version or datetime.now().strftime("%Y-%m-%d")).strip()
    out_dir = TRAINING_DIR / f"v{version}"
    result = pack.export_pack(out_dir, pack_version=version)
    counts = result["manifest"]["counts"]
    print(f"exported {version}: {result['zip']}")
    print("  " + ", ".join(f"{name}={count}" for name, count in counts.items()))
    return 0


def import_training_pack(path: Path, license_path: str | None = None) -> int:
    """Merge one pack into data/training_pack.db (idempotent)."""
    from investment_engine.product import training_pack as pack

    summary = pack.import_pack(path, license_path=license_path)
    print(f"imported {summary['pack_version']}: inserted={summary['inserted']} "
          f"signals={summary['signal_outcomes']} scores={summary['trade_scores']} "
          f"decisions={summary['decision_outcomes']} strategies={summary['strategy_runs']}")
    return 0


def publish_training_pack(version: str, *, yes: bool = False) -> int:
    """Dry-run (or with yes: commit + push) one pack to the private pack repo."""
    archive = TRAINING_DIR / f"training_pack_{version}.zip"
    if not archive.is_file():
        print(f"pack not found: {archive}", file=sys.stderr)
        return 1
    if not (PACK_REPO / ".git").exists():
        print(f"pack repo not found: {PACK_REPO}", file=sys.stderr)
        return 1
    command = [sys.executable, str(ROOT / "scripts" / "publish_training_pack.py"),
               "--pack", str(archive), "--repo", str(PACK_REPO), "--version", version]
    if yes:
        command.append("--yes")
    return subprocess.run(command, cwd=str(ROOT)).returncode


def training_menu() -> int:
    """Interactive training-data menu: export, merge-import, publish."""
    if not sys.stdin.isatty():
        print("configure: menu needs an interactive terminal", file=sys.stderr)
        return 2
    while True:
        packs = _training_packs()
        print()
        print(f"training packs ({TRAINING_DIR}):")
        for version, path in packs[:10]:
            print(f"  {version:<12} {path.name}")
        if not packs:
            print("  (none)")
        print(f"published latest: {_published_pack() or '(none)'} ({PACK_REPO})")
        print("  1) export a new pack from local data")
        print("  2) import one pack into data/training_pack.db (merge)")
        print("  3) import every local pack (merge all)")
        print("  4) publish the newest pack (dry-run)")
        print("  5) publish the newest pack (confirm + push)")
        print("  0) back")
        choice = _menu_ask("Choice [0-5]: ")
        if choice is None or choice == "0":
            return 0
        try:
            if choice == "1":
                default = datetime.now().strftime("%Y-%m-%d")
                version = _menu_ask(f"version [{default}]: ") or None
                export_training_pack(version)
            elif choice in ("2", "3"):
                if not packs:
                    print("no local packs")
                    continue
                if choice == "2":
                    raw = _menu_ask(f"pack number [1-{len(packs)}]: ")
                    try:
                        targets = [packs[int(raw) - 1]]
                    except (TypeError, ValueError, IndexError):
                        print("invalid pack number")
                        continue
                else:
                    targets = packs
                for _, path in targets:
                    import_training_pack(path)
            elif choice in ("4", "5"):
                if not packs:
                    print("no local packs")
                    continue
                version = packs[0][0]
                if choice == "5":
                    answer = _menu_ask(f"commit and push {version}? [y/N]: ") or ""
                    if answer.lower() not in ("y", "yes"):
                        continue
                    publish_training_pack(version, yes=True)
                else:
                    publish_training_pack(version)
        except (ValueError, OSError) as exc:
            print(f"configure: {exc}", file=sys.stderr)


def _menu_line() -> str:
    """One-line state for the menu loop (never raises)."""
    try:
        config = _load(CONFIG_PATH)
        settings = _settings(config)
        execution = _execution(settings)
        demo = _flag(execution.get("demo_enabled"), True)
        live = _flag(execution.get("live_enabled"), True)
        return (f"broker={settings.get('broker', 'alpaca')} "
                f"env={settings.get('broker_environment', 'paper')} "
                f"demo={demo} live={live} "
                f"provider={settings.get('provider', 'auto')}")
    except (ValueError, OSError):
        return "config: unreadable"


def menu() -> int:
    """Interactive menu for every non-secret setting.

    The full overview prints once; the loop shows a one-line state instead of
    repeating the whole block after every action.
    """
    if not sys.stdin.isatty():
        print("configure: menu needs an interactive terminal", file=sys.stderr)
        return 2
    print()
    show()
    print("Tip: enter a number, then answer the prompts; empty input = no change.")
    while True:
        print()
        print(_menu_line())
        print("  1) broker / environment      2) demo on/off")
        print("  3) live on/off               4) providers")
        print("  5) provider priority         6) toggle local provider")
        print("  7) stage model               8) settings path (get/set/unset)")
        print("  9) recent runs              10) training data")
        print(" 11) scheduler (watchdog)     12) API keys (secrets menu)")
        print("  0) exit")
        choice = _menu_ask("Choice: ")
        if choice is None or choice == "0":
            return 0
        if choice == "1":
            key = _menu_ask("broker or environment: ") or ""
            if not key:
                print("nothing entered - no change")
                continue
            hint = "paper|live" if key.lower() == "environment" else "|".join(BROKER_NAMES)
            value = _menu_ask(f"value ({hint}): ") or ""
            if not value:
                print("nothing entered - no change")
                continue
            set_value(key, value)
        elif choice in ("2", "3"):
            state = _menu_ask("on/off: ") or ""
            if not state:
                print("nothing entered - no change")
                continue
            set_value("demo" if choice == "2" else "live", state)
        elif choice == "4":
            show_providers()
        elif choice == "5":
            value = _menu_ask("priority (e.g. unsloth,gemini; empty shows): ")
            priority_command(value or None)
        elif choice == "6":
            name = _menu_ask(f"local provider ({'/'.join(LOCAL_PROVIDERS)}): ") or ""
            if not name:
                print("nothing entered - no change")
                continue
            state = _menu_ask("on/off: ") or ""
            if not state:
                print("nothing entered - no change")
                continue
            toggle_local(name, state)
        elif choice == "7":
            stage = _menu_ask(f"stage ({'/'.join(STAGE_MODEL_FIELDS)}): ") or ""
            model_id = _menu_ask("model id: ") or ""
            if not (stage and model_id):
                print("nothing entered - no change")
                continue
            set_stage_model(stage, model_id)
        elif choice == "8":
            action = _menu_ask("get/set/unset: ") or ""
            path = _menu_ask("path (e.g. settings.day_trader.execution.max_order_eur): ") or ""
            if not (action and path):
                print("nothing entered - no change")
                continue
            value = (_menu_ask("value: ") or "") if action == "set" else None
            if action == "set" and not value:
                print("nothing entered - no change")
                continue
            config_command(action, path, value)
        elif choice == "9":
            list_runs()
        elif choice == "10":
            training_menu()
        elif choice == "11":
            from scripts import watchdog
            watchdog.menu(watchdog.load_config(), watchdog.CONFIG_PATH)
        elif choice == "12":
            from scripts import secrets_cli
            secrets_cli.cmd_menu(argparse.Namespace(scope="auto"))
        else:
            print("unknown choice")


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="command", required=True)
    sub.add_parser("show")
    sub.add_parser("check")
    sub.add_parser("menu")
    setter = sub.add_parser("set")
    setter.add_argument("key")
    setter.add_argument("value")
    config_parser = sub.add_parser("config")
    config_sub = config_parser.add_subparsers(dest="action", required=True)
    for action in ("get", "set", "unset"):
        item = config_sub.add_parser(action)
        item.add_argument("path")
        if action == "set":
            item.add_argument("value")
    runs = sub.add_parser("runs")
    runs.add_argument("--limit", type=int, default=10)
    sub.add_parser("providers")
    provider = sub.add_parser("provider")
    provider.add_argument("name")
    model = sub.add_parser("model")
    model.add_argument("stage")
    model.add_argument("model_id")
    local = sub.add_parser("local-model")
    local.add_argument("provider_name")
    local.add_argument("model_id")
    priority = sub.add_parser("priority")
    priority.add_argument("value", nargs="?", default=None)
    toggle = sub.add_parser("toggle")
    toggle.add_argument("provider_name")
    toggle.add_argument("state")
    args = parser.parse_args(argv)

    try:
        if args.command == "show":
            return show()
        if args.command == "check":
            return check()
        if args.command == "menu":
            return menu()
        if args.command == "set":
            return set_value(args.key, args.value)
        if args.command == "config":
            return config_command(args.action, args.path, getattr(args, "value", None))
        if args.command == "runs":
            return list_runs(args.limit)
        if args.command == "providers":
            return show_providers()
        if args.command == "provider":
            return set_provider(args.name)
        if args.command == "model":
            return set_stage_model(args.stage, args.model_id)
        if args.command == "local-model":
            return set_local_model(args.provider_name, args.model_id)
        if args.command == "priority":
            return priority_command(args.value)
        if args.command == "toggle":
            return toggle_local(args.provider_name, args.state)
    except (ValueError, OSError) as exc:
        print(f"configure: {exc}", file=sys.stderr)
        return 1
    return 1


if __name__ == "__main__":
    raise SystemExit(main())
