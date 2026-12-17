"""Provider config CLI: persisted changes, validation and the optional probe.

Network is never used here: the probe test monkeypatches requests.get and the
no-probe test fails if anything tries to connect.
"""

from __future__ import annotations

import json
from types import SimpleNamespace

from investment_engine.providers import config_cli


def _args(**overrides):
    base = dict(
        provider_config=False,
        enable_provider=None,
        disable_provider=None,
        provider_endpoint=None,
        provider_model=None,
        set=None,
        provider=None,
        probe=False,
        no_probe=False,
    )
    base.update(overrides)
    return SimpleNamespace(**base)


def _load(tmp_path, settings=None):
    path = tmp_path / "portfolio_config.json"
    data = {"settings": {"provider": "auto", **(settings or {})}}
    path.write_text(json.dumps(data, indent=2), encoding="utf-8")
    return path, data


def _saved(path):
    return json.loads(path.read_text(encoding="utf-8"))["settings"]


def test_no_flags_does_nothing(tmp_path):
    path, cfg = _load(tmp_path)
    before = path.read_text(encoding="utf-8")
    assert config_cli.handle_provider_cli(_args(), path, cfg) is None
    assert path.read_text(encoding="utf-8") == before


def test_disable_and_enable_provider_persist(tmp_path):
    path, cfg = _load(tmp_path, {"ollama_enabled": True})
    assert config_cli.handle_provider_cli(_args(disable_provider=["ollama"]), path, cfg) == 0
    assert _saved(path)["ollama_enabled"] is False
    cfg = json.loads(path.read_text(encoding="utf-8"))
    assert config_cli.handle_provider_cli(_args(enable_provider=["ollama"]), path, cfg) == 0
    assert _saved(path)["ollama_enabled"] is True


def test_model_and_endpoint_persist_without_probe(tmp_path):
    path, cfg = _load(tmp_path)
    code = config_cli.handle_provider_cli(
        _args(provider_model=["groq=llama-3.3-70b"],
              provider_endpoint=["groq=https://example.test/v1"],
              no_probe=True),
        path, cfg)
    assert code == 0
    saved = _saved(path)
    assert saved["groq_model"] == "llama-3.3-70b"
    assert saved["groq_base_url"] == "https://example.test/v1"


def test_preferred_provider_persists(tmp_path):
    path, cfg = _load(tmp_path)
    assert config_cli.handle_provider_cli(_args(provider="unsloth"), path, cfg) == 0
    assert _saved(path)["provider"] == "unsloth"


def test_unknown_provider_rejected(tmp_path):
    path, cfg = _load(tmp_path)
    assert config_cli.handle_provider_cli(_args(enable_provider=["nope"]), path, cfg) == 2


def test_secret_set_refused_and_nothing_written(tmp_path, capsys):
    path, cfg = _load(tmp_path)
    before = path.read_text(encoding="utf-8")
    assert config_cli.handle_provider_cli(_args(set=["groq_api_key=abc123"]), path, cfg) == 2
    assert path.read_text(encoding="utf-8") == before
    assert "abc123" not in capsys.readouterr().out


def test_set_typed_value(tmp_path):
    path, cfg = _load(tmp_path)
    assert config_cli.handle_provider_cli(_args(set=["request_timeout_seconds=300"]), path, cfg) == 0
    value = _saved(path)["request_timeout_seconds"]
    assert value == 300 and isinstance(value, int)


def test_model_change_probes_by_default(tmp_path, monkeypatch, capsys):
    path, cfg = _load(tmp_path)

    class _Resp:
        status_code = 200

        def json(self):
            return {"data": [{"id": "llama-3.3-70b"}]}

    calls = []

    def fake_get(url, timeout=None, headers=None):
        calls.append(url)
        return _Resp()

    monkeypatch.setattr("requests.get", fake_get)
    code = config_cli.handle_provider_cli(_args(provider_model=["groq=llama-3.3-70b"]), path, cfg)
    assert code == 0
    out = capsys.readouterr().out
    assert "Probe" in out and "OK" in out
    assert calls and calls[0].endswith("/models")


def test_no_probe_skips_network(tmp_path, monkeypatch):
    path, cfg = _load(tmp_path)

    def boom(*a, **k):
        raise AssertionError("network must not be used")

    monkeypatch.setattr("requests.get", boom)
    assert config_cli.handle_provider_cli(
        _args(provider_model=["groq=llama-3.3-70b"], no_probe=True), path, cfg) == 0


def test_menu_needs_interactive_terminal(tmp_path, monkeypatch):
    path, cfg = _load(tmp_path)
    monkeypatch.setattr("sys.stdin", SimpleNamespace(isatty=lambda: False))
    assert config_cli.provider_menu(path, cfg) == 2


def test_menu_disable_provider(tmp_path, monkeypatch):
    path, cfg = _load(tmp_path, {"ollama_enabled": True})
    monkeypatch.setattr("sys.stdin", SimpleNamespace(isatty=lambda: True))
    answers = iter(["4", "ollama", "0"])
    monkeypatch.setattr("builtins.input", lambda prompt="": next(answers))
    assert config_cli.provider_menu(path, cfg) == 0
    assert _saved(path)["ollama_enabled"] is False


def test_menu_set_model_without_probe(tmp_path, monkeypatch):
    path, cfg = _load(tmp_path)
    monkeypatch.setattr("sys.stdin", SimpleNamespace(isatty=lambda: True))
    monkeypatch.setattr(
        "requests.get", lambda url, timeout=None, headers=None: _Resp(["llama-3.3-70b"]))
    answers = iter(["6", "groq", "llama-3.3-70b", "n", "0"])
    monkeypatch.setattr("builtins.input", lambda prompt="": next(answers))
    assert config_cli.provider_menu(path, cfg) == 0
    assert _saved(path)["groq_model"] == "llama-3.3-70b"


def test_menu_exits_on_end_of_input(tmp_path, monkeypatch):
    path, cfg = _load(tmp_path)
    monkeypatch.setattr("sys.stdin", SimpleNamespace(isatty=lambda: True))
    monkeypatch.setattr("builtins.input", lambda prompt="": (_ for _ in ()).throw(EOFError))
    assert config_cli.provider_menu(path, cfg) == 0

class _Resp:
    def __init__(self, models):
        self.status_code = 200
        self._models = models

    def json(self):
        return {"data": [{"id": m} for m in self._models]}


def test_list_models_prints_served_ids(tmp_path, monkeypatch, capsys):
    path, cfg = _load(tmp_path)
    monkeypatch.setattr(
        "requests.get", lambda url, timeout=None, headers=None: _Resp(["m1", "m2"]))
    assert config_cli.handle_provider_cli(_args(list_models="groq"), path, cfg) == 0
    out = capsys.readouterr().out
    assert "groq:" in out and "m1" in out and "m2" in out


def test_list_models_unknown_provider(tmp_path):
    path, cfg = _load(tmp_path)
    assert config_cli.handle_provider_cli(_args(list_models="nope"), path, cfg) == 2


def test_menu_model_selection_by_number(tmp_path, monkeypatch):
    path, cfg = _load(tmp_path)
    monkeypatch.setattr("sys.stdin", SimpleNamespace(isatty=lambda: True))
    monkeypatch.setattr(
        "requests.get",
        lambda url, timeout=None, headers=None: _Resp(["first-model", "second-model"]))
    answers = iter(["6", "groq", "2", "n", "0"])
    monkeypatch.setattr("builtins.input", lambda prompt="": next(answers))
    assert config_cli.provider_menu(path, cfg) == 0
    saved = json.loads(path.read_text(encoding="utf-8"))["settings"]
    assert saved["groq_model"] == "second-model"
