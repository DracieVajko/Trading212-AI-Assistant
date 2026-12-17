"""Provider configuration CLI (persisted into the project JSON config).

Lets a run change provider enable/disable state, endpoint base URLs and exact
model ids at any time from the command line, for example:

    python portfolio_ai_assistant.py --disable-provider ollama
    python portfolio_ai_assistant.py --provider-model unsloth=my-model --probe
    python portfolio_ai_assistant.py --provider-endpoint groq=https://api.groq.com/openai/v1
    python portfolio_ai_assistant.py --provider-config --probe

Changes are written back into the config file (settings section) and the
command exits without generating a report. A shallow probe (GET /models or
Ollama's /api/tags) runs by default after a model/endpoint change; --no-probe
skips it and --probe forces it for every listed provider.

API keys are never read from or written to this file: only their presence is
reported. Secrets stay in api.env / the environment (SECRET_POLICY.md).
"""

from __future__ import annotations

import json
import os
import sys
from pathlib import Path
from types import SimpleNamespace

#: provider id -> settings fields used by the CLI.
PROVIDERS: dict[str, dict[str, str | None]] = {
    "lmstudio": {"enabled": "lmstudio_enabled", "endpoint": "lm_studio_base_url",
                 "model": "lm_studio_model", "kind": "openai", "key_attr": None},
    "ollama": {"enabled": "ollama_enabled", "endpoint": "ollama_base_url",
               "model": "ollama_model", "kind": "ollama", "key_attr": None},
    "unsloth": {"enabled": "unsloth_enabled", "endpoint": "unsloth_base_url",
                "model": "unsloth_model", "kind": "openai", "key_attr": "unsloth_api_key"},
    "custom_openai": {"enabled": "custom_openai_enabled", "endpoint": "custom_openai_base_url",
                      "model": "custom_openai_model", "kind": "openai",
                      "key_attr": "custom_openai_api_key"},
    "gemini": {"enabled": None, "endpoint": "gemini_base_url",
               "model": "gemini_model", "kind": "gemini", "key_attr": "gemini_api_key"},
    "openrouter": {"enabled": None, "endpoint": "openrouter_base_url",
                   "model": "openrouter_model", "kind": "openai", "key_attr": "openrouter_api_key"},
    "groq": {"enabled": None, "endpoint": "groq_base_url",
             "model": "groq_model", "kind": "openai", "key_attr": "groq_api_key"},
    "omniroute": {"enabled": None, "endpoint": "omniroute_base_url",
                  "model": "omniroute_model", "kind": "openai", "key_attr": "omniroute_api_key"},
    "opencode_zen": {"enabled": "opencode_zen_in_chain", "endpoint": "opencode_zen_base_url",
                     "model": "opencode_zen_model", "kind": "openai",
                     "key_attr": "opencode_zen_api_key"},
    "llamacpp": {"enabled": None, "endpoint": "llamacpp_base_url",
                 "model": "llamacpp_model", "kind": "openai", "key_attr": None},
}

#: Never writable through --set: secrets live in api.env (SECRET_POLICY.md).
_SECRET_MARKERS = ("api_key", "secret", "token", "password")

#: Config aliases accepted by EngineSettings.from_mapping.
_ALIASES = {"model": "lm_studio_model", "num_ctx": "lm_studio_context_tokens",
            "lm_studio_timeout": "request_timeout_seconds"}


def _split_ids(values) -> list[str]:
    out: list[str] = []
    for raw in values or []:
        out.extend(p.strip().lower() for p in str(raw or "").split(",") if p.strip())
    return out


def _parse_pairs(values) -> list[tuple[str, str]]:
    pairs: list[tuple[str, str]] = []
    for raw in values or []:
        text = str(raw or "")
        if "=" not in text:
            raise ValueError(f"expected ID=VALUE, got: {text}")
        key, value = text.split("=", 1)
        pairs.append((key.strip(), value.strip()))
    return pairs


def _print_table(settings) -> None:
    print(f"preferred provider: {getattr(settings, 'provider', 'auto')}")
    print(f"{'provider':<14} {'enabled':<8} {'endpoint':<44} model")
    for pid, meta in PROVIDERS.items():
        enabled_key = meta.get("enabled")
        if enabled_key:
            enabled = "yes" if bool(getattr(settings, str(enabled_key), False)) else "no"
        else:
            key_attr = meta.get("key_attr")
            key = str(getattr(settings, str(key_attr), "") or "") if key_attr else ""
            enabled = "key" if key else "no key"
        endpoint = str(getattr(settings, str(meta.get("endpoint") or ""), "") or "")
        model = str(getattr(settings, str(meta.get("model") or ""), "") or "")
        print(f"{pid:<14} {enabled:<8} {endpoint:<44} {model}")


def _model_ids(settings, pid: str) -> tuple[list[str], str]:
    """(served model ids, error) for one provider. Never returns key values."""
    meta = PROVIDERS[pid]
    base = str(getattr(settings, str(meta.get("endpoint") or ""), "") or "").rstrip("/")
    if not base.startswith("http"):
        return [], "no endpoint"
    key_attr = meta.get("key_attr")
    key = str(getattr(settings, str(key_attr), "") or "") if key_attr else ""
    kind = meta.get("kind")
    headers: dict[str, str] = {}
    if kind == "ollama":
        url = base + "/api/tags"
    elif kind == "gemini":
        url = base + "/models"
        if key:
            headers["x-goog-api-key"] = key
    else:
        url = base + "/models"
        if key:
            headers["Authorization"] = f"Bearer {key}"
    try:
        import requests
        response = requests.get(url, timeout=(3, 10), headers=headers)
    except Exception as exc:
        return [], f"failed: {type(exc).__name__}"
    if response.status_code != 200:
        return [], f"HTTP {response.status_code}"
    try:
        payload = response.json()
    except ValueError:
        return [], "non-JSON listing"
    entries = []
    if isinstance(payload, dict):
        entries = payload.get("data") or payload.get("models") or []
    served = []
    for item in entries:
        if isinstance(item, dict):
            served.append(str(item.get("id") or item.get("name") or ""))
    return [sid for sid in served if sid], ""


def _probe(settings, pid: str) -> str:
    """Shallow reachability probe. Never prints key values."""
    meta = PROVIDERS[pid]
    model = str(getattr(settings, str(meta.get("model") or ""), "") or "")
    served, error = _model_ids(settings, pid)
    if error == "no endpoint":
        return "skipped (no endpoint)"
    if error:
        return f"probe {error}"
    if model and served and not any(
        model.lower() in sid.lower() or sid.lower().split("/")[-1] == model.lower()
        for sid in served
    ):
        return f"reachable, model '{model}' NOT in served list ({len(served)} models)"
    return f"OK ({len(served)} models served)" if served else "reachable"


def list_models(settings, pid: str | None = None) -> int:
    """Print the model ids a provider endpoint serves (never key values)."""
    pid = (pid or "").lower() or None
    if pid is not None and pid not in PROVIDERS:
        print(f"unknown provider '{pid}' (choose: {', '.join(PROVIDERS)})", file=sys.stderr)
        return 2
    for target in ([pid] if pid else list(PROVIDERS)):
        served, error = _model_ids(settings, target)
        if error:
            print(f"{target}: {error}")
            continue
        print(f"{target}:")
        for model_id in served:
            print(f"  {model_id}")
        if not served:
            print("  (no models listed)")
    return 0


def handle_provider_cli(args, config_path: Path, config: dict) -> int | None:
    """Apply provider CLI flags and exit (returns a code) or return None to run.

    Never raises for user input errors; prints a reason and returns 2.
    """
    show = bool(getattr(args, "provider_config", False))
    enable = _split_ids(getattr(args, "enable_provider", None))
    disable = _split_ids(getattr(args, "disable_provider", None))
    endpoints = getattr(args, "provider_endpoint", None) or []
    models = getattr(args, "provider_model", None) or []
    sets = getattr(args, "set", None) or []
    preferred = getattr(args, "provider", None)
    do_probe = bool(getattr(args, "probe", False))
    no_probe = bool(getattr(args, "no_probe", False))
    list_models_arg = getattr(args, "list_models", None)
    if not (show or enable or disable or endpoints or models or sets or preferred
            or do_probe or list_models_arg is not None):
        return None

    from investment_engine.config.settings import EngineSettings

    section = config.setdefault("settings", {})
    if not isinstance(section, dict):
        print("ERROR: config 'settings' section is not an object")
        return 2

    changed: list[str] = []
    touched: set[str] = set()
    probe_touched: set[str] = set()

    def _set(key: str, value, label: str) -> None:
        if section.get(key) == value:
            return
        section[key] = value
        changed.append(f"{label} {key} = {value}")

    if preferred:
        pid = str(preferred).strip().lower()
        if pid != "auto" and pid not in PROVIDERS:
            print(f"ERROR: unknown provider '{pid}' (use auto or: {', '.join(PROVIDERS)})")
            return 2
        _set("provider", pid, "preferred provider:")

    for ids, flag in ((enable, True), (disable, False)):
        for pid in ids:
            meta = PROVIDERS.get(pid)
            if meta is None:
                print(f"ERROR: unknown provider '{pid}' (choose: {', '.join(PROVIDERS)})")
                return 2
            enabled_key = meta.get("enabled")
            if not enabled_key:
                print(f"NOTE: {pid} has no enable switch; it is active only when its API key is set")
                continue
            touched.add(pid)
            _set(str(enabled_key), flag, "provider:")

    for field, values, label in (("endpoint", endpoints, "endpoint"),
                                 ("model", models, "model")):
        try:
            pairs = _parse_pairs(values)
        except ValueError as exc:
            print(f"ERROR: {exc}")
            return 2
        for pid, value in pairs:
            pid = pid.lower()
            meta = PROVIDERS.get(pid)
            if meta is None:
                print(f"ERROR: unknown provider '{pid}' (choose: {', '.join(PROVIDERS)})")
                return 2
            key = meta.get(field)
            if not key:
                print(f"NOTE: {pid} has no {label} field")
                continue
            if not value:
                print(f"ERROR: empty {label} for {pid}")
                return 2
            touched.add(pid)
            probe_touched.add(pid)
            _set(str(key), value, f"provider {pid}:")

    allowed = set(EngineSettings.__dataclass_fields__)
    try:
        set_pairs = _parse_pairs(sets)
    except ValueError as exc:
        print(f"ERROR: {exc}")
        return 2
    for key, raw in set_pairs:
        norm = _ALIASES.get(key, key)
        if any(marker in norm.lower() for marker in _SECRET_MARKERS):
            print(f"ERROR: refused {key}: secrets are managed outside the config (api.env)")
            return 2
        if norm not in allowed:
            print(f"ERROR: unknown settings key '{key}'")
            return 2
        try:
            value = json.loads(raw)
        except ValueError:
            value = raw
        _set(norm, value, "setting:")

    if changed:
        tmp = config_path.with_name(config_path.name + ".tmp")
        tmp.write_text(json.dumps(config, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
        os.replace(tmp, config_path)
        print(f"Saved {len(changed)} change(s) to {config_path}:")
        for line in changed:
            print(f"  {line}")

    settings = EngineSettings.from_mapping(section)
    if show or (not changed and list_models_arg is None):
        _print_table(settings)
    if list_models_arg is not None:
        return list_models(settings, list_models_arg or None)

    probe_ids: set[str] = set()
    if do_probe and not touched:
        probe_ids = set(PROVIDERS)
    elif do_probe:
        probe_ids = set(touched) & set(PROVIDERS)
    elif changed and not no_probe:
        probe_ids = set(probe_touched)
    if probe_ids:
        print("Probe (shallow reachability check):")
        for pid in sorted(probe_ids):
            print(f"  {pid:<14} {_probe(settings, pid)}")
    return 0


def _menu_args(**overrides) -> SimpleNamespace:
    base = dict(
        provider_config=False, enable_provider=None, disable_provider=None,
        provider_endpoint=None, provider_model=None, set=None,
        provider=None, probe=False, no_probe=False,
    )
    base.update(overrides)
    return SimpleNamespace(**base)


def _menu_ask(prompt: str) -> str | None:
    try:
        return input(prompt).strip()
    except (EOFError, KeyboardInterrupt):
        print()
        return None


def provider_menu(config_path: Path, config: dict) -> int:
    """Interactive provider menu; every change is applied and saved at once.

    Same validation, persistence and probe behaviour as the CLI flags.
    Exits cleanly on 0/q or when stdin ends (never hangs a non-interactive run).
    """
    import sys

    if not getattr(sys.stdin, "isatty", lambda: False)():
        print("ERROR: --provider-menu needs an interactive terminal")
        return 2
    from investment_engine.config.settings import EngineSettings

    while True:
        settings = EngineSettings.from_mapping(config.get("settings", {}))
        print()
        _print_table(settings)
        print()
        print("  1) refresh")
        print("  2) preferred provider (auto / id)")
        print("  3) enable provider          4) disable provider")
        print("  5) set endpoint URL         6) set model (+ probe)")
        print("  7) set any setting          8) probe provider")
        print("  0) exit")
        choice = _menu_ask("Choice [0-8]: ")
        if choice is None or choice.lower() in ("0", "q", "quit", "exit"):
            return 0
        if choice == "1":
            continue
        if choice == "2":
            value = _menu_ask("preferred provider (auto or id): ")
            if value:
                handle_provider_cli(_menu_args(provider=value), config_path, config)
        elif choice in ("3", "4"):
            pid = _menu_ask("provider id: ")
            if pid:
                key = "enable_provider" if choice == "3" else "disable_provider"
                handle_provider_cli(_menu_args(**{key: [pid]}), config_path, config)
        elif choice == "5":
            spec = _menu_ask("provider=URL: ")
            if spec:
                handle_provider_cli(_menu_args(provider_endpoint=[spec], no_probe=True),
                                    config_path, config)
        elif choice == "6":
            pid = (_menu_ask("provider id: ") or "").strip().lower()
            if not pid:
                print("nothing entered - no change")
                continue
            if pid not in PROVIDERS:
                print(f"unknown provider '{pid}' (choose: {', '.join(PROVIDERS)})")
                continue
            served, error = _model_ids(settings, pid)
            if served:
                print(f"served by {pid}:")
                for index, model_id in enumerate(served, 1):
                    print(f"  {index:>2}) {model_id}")
            elif error:
                print(f"{pid}: {error}")
            raw = _menu_ask("model id or number: ") or ""
            if not raw:
                print("nothing entered - no change")
                continue
            model_id = raw
            if raw.isdigit() and served and 1 <= int(raw) <= len(served):
                model_id = served[int(raw) - 1]
            answer = _menu_ask("Probe now? [Y/n]: ") or ""
            handle_provider_cli(
                _menu_args(provider_model=[f"{pid}={model_id}"],
                           no_probe=answer.lower() in ("n", "no")),
                config_path, config)
        elif choice == "7":
            spec = _menu_ask("KEY=VALUE: ")
            if spec:
                handle_provider_cli(_menu_args(set=[spec]), config_path, config)
        elif choice == "8":
            pid = _menu_ask("provider id (empty = all): ") or ""
            targets = [pid] if pid in PROVIDERS else list(PROVIDERS)
            print("Probe (shallow reachability check):")
            for target in targets:
                print(f"  {target:<14} {_probe(settings, target)}")
