"""Tests for the generic OpenAI-compatible provider and the extended chain."""

from __future__ import annotations

import pytest
import requests

from investment_engine.config.settings import EngineSettings
from investment_engine.providers import openai_compat
from investment_engine.providers.factory import ProviderFactory
from investment_engine.providers.openai_compat import OpenAICompatProvider


class _Resp:
    def __init__(self, payload, status_code=200):
        self._payload = payload
        self.status_code = status_code
        self.text = str(payload)

    def json(self):
        return self._payload

    def raise_for_status(self):
        if self.status_code >= 400:
            raise requests.exceptions.HTTPError(response=self)


def _provider(**kw) -> OpenAICompatProvider:
    kw.setdefault("display_name", "Groq")
    kw.setdefault("api_key", "test-key")
    kw.setdefault("model", "llama-3.1-8b-instant")
    kw.setdefault("base_url", "https://api.groq.com/openai/v1")
    return OpenAICompatProvider(**kw)


def _settings(**overrides) -> EngineSettings:
    base = dict(
        execution_mode="auto",
        api_only=False,
        lmstudio_enabled=False,
        ollama_enabled=False,
        gemini_api_key="",
        gemini_api_key_alt="",
        openrouter_api_key="",
        opencode_zen_api_key="",
        opencode_zen_in_chain=False,
        groq_api_key="",
        omniroute_api_key="",
        unsloth_api_key="",
        unsloth_enabled=True,
        api_only_chain="gemini",
    )
    base.update(overrides)
    return EngineSettings(**base)


def test_no_key_returns_error_string(monkeypatch) -> None:
    called = []
    monkeypatch.setattr(openai_compat.requests, "post", lambda *a, **k: called.append(1))
    assert "not configured" in _provider(api_key="").generate("hi", stage="decision")
    assert called == []


def test_generate_success(monkeypatch) -> None:
    seen = {}

    def fake_post(url, json=None, headers=None, timeout=None):
        seen.update(url=url, json=json, headers=headers)
        return _Resp({"choices": [{"message": {"content": "  hello  "}}]})

    monkeypatch.setattr(openai_compat.requests, "post", fake_post)
    out = _provider().generate("prompt", stage="decision")

    assert out == "hello"
    assert seen["url"].endswith("/chat/completions")
    assert seen["json"]["model"] == "llama-3.1-8b-instant"
    assert seen["headers"]["Authorization"] == "Bearer test-key"
    assert "test-key" not in str(seen["json"])


def test_http_error_raises_without_key(monkeypatch) -> None:
    monkeypatch.setattr(
        openai_compat.requests,
        "post",
        lambda *a, **k: _Resp("rate limited", status_code=429),
    )
    with pytest.raises(RuntimeError, match="HTTP 429"):
        _provider().generate("prompt", stage="decision")


def test_empty_choices_is_an_error_string(monkeypatch) -> None:
    monkeypatch.setattr(
        openai_compat.requests, "post", lambda *a, **k: _Resp({"choices": []})
    )
    assert "no choices" in _provider().generate("p", stage="decision")


def test_groq_and_omniroute_join_the_auto_chain() -> None:
    chain = ProviderFactory.create(
        _settings(gemini_api_key="g", groq_api_key="k", omniroute_api_key="m")
    )
    assert chain.name == "Chain(Gemini->Groq->OmniRoute)"


def test_api_only_chain_honours_configured_order() -> None:
    chain = ProviderFactory.create(
        _settings(
            api_only=True,
            api_only_chain="gemini,groq,omniroute",
            gemini_api_key="g",
            groq_api_key="k",
            omniroute_api_key="m",
        )
    )
    assert chain.name == "Chain(Gemini->Groq->OmniRoute)"


def test_api_only_default_stays_gemini_only() -> None:
    chain = ProviderFactory.create(
        _settings(
            api_only=True,
            gemini_api_key="g",
            groq_api_key="k",
            omniroute_api_key="m",
        )
    )
    assert chain.name == "Gemini"


def test_api_only_skips_links_without_keys() -> None:
    chain = ProviderFactory.create(
        _settings(
            api_only=True,
            api_only_chain="gemini,groq,omniroute",
            gemini_api_key="g",
            groq_api_key="",
            omniroute_api_key="m",
        )
    )
    assert chain.name == "Chain(Gemini->OmniRoute)"


def test_explicit_groq_provider() -> None:
    chain = ProviderFactory.create(_settings(provider="groq", groq_api_key="k"))
    assert chain.name == "Groq"


def test_unknown_api_only_link_is_ignored() -> None:
    chain = ProviderFactory.create(
        _settings(api_only=True, api_only_chain="gemini,nope", gemini_api_key="g")
    )
    assert chain.name == "Gemini"


def test_alt_gemini_key_is_a_separate_link() -> None:
    chain = ProviderFactory.create(
        _settings(gemini_api_key="g", gemini_api_key_alt="a")
    )
    assert chain.name == "Chain(Gemini->GeminiAlt)"


def test_api_only_can_use_the_alt_gemini_key() -> None:
    chain = ProviderFactory.create(
        _settings(
            api_only=True,
            api_only_chain="gemini,gemini_alt",
            gemini_api_key="g",
            gemini_api_key_alt="a",
        )
    )
    assert chain.name == "Chain(Gemini->GeminiAlt)"


def test_unsloth_provider_defaults_to_nemotron() -> None:
    provider = ProviderFactory._unsloth(_settings())
    assert provider.name == "Unsloth"
    assert provider.model == "unsloth/NVIDIA-Nemotron-3.5-Bolt-E4B-GGUF"
    assert provider.base_url == "http://127.0.0.1:8888/v1"
    assert provider.local is True


def test_unsloth_model_is_configurable() -> None:
    provider = ProviderFactory._unsloth(
        _settings(unsloth_model="empero-ai/Qwythos-9B-Claude-Mythos-5-1M-GGUF")
    )
    assert provider.model == "empero-ai/Qwythos-9B-Claude-Mythos-5-1M-GGUF"


def test_unsloth_joins_auto_chain_only_with_a_key() -> None:
    with_key = ProviderFactory.create(_settings(gemini_api_key="g", unsloth_api_key="k"))
    assert with_key.name == "Chain(Unsloth->Gemini)"

    without_key = ProviderFactory.create(_settings(gemini_api_key="g"))
    assert without_key.name == "Gemini"


def test_unsloth_can_be_disabled() -> None:
    chain = ProviderFactory.create(
        _settings(gemini_api_key="g", unsloth_api_key="k", unsloth_enabled=False)
    )
    assert chain.name == "Gemini"


def test_explicit_unsloth_provider() -> None:
    chain = ProviderFactory.create(_settings(provider="unsloth", unsloth_api_key="k"))
    assert chain.name == "Unsloth"


def test_unsloth_is_never_in_api_only_mode() -> None:
    chain = ProviderFactory.create(
        _settings(
            api_only=True,
            api_only_chain="gemini,unsloth",
            gemini_api_key="g",
            unsloth_api_key="k",
        )
    )
    assert chain.name == "Gemini"


def test_from_mapping_keeps_base_url_defaults(monkeypatch) -> None:
    monkeypatch.delenv("UNSLOTH_BASE_URL", raising=False)
    settings = EngineSettings.from_mapping({})
    assert settings.unsloth_base_url == "http://127.0.0.1:8888/v1"

    monkeypatch.setenv("UNSLOTH_BASE_URL", "http://127.0.0.1:9999/v1")
    assert EngineSettings.from_mapping({}).unsloth_base_url == "http://127.0.0.1:9999/v1"


def test_gemini_error_never_leaks_the_key(monkeypatch) -> None:
    from investment_engine.providers import gemini as gemini_mod

    def boom(url, json=None, timeout=None):
        # requests puts the full URL (with ?key=...) into its exception text.
        raise ConnectionError(f"HTTPSConnectionPool: {url} failed")

    monkeypatch.setattr(gemini_mod.requests, "post", boom)
    provider = gemini_mod.GeminiProvider(api_key="SECRETKEY123")

    with pytest.raises(RuntimeError) as excinfo:
        provider.generate("p", stage="decision")

    message = str(excinfo.value)
    assert "SECRETKEY123" not in message
    assert "<redacted>" in message or "ConnectionError" in message


def test_provider_priority_reorders_the_chain() -> None:
    settings = _settings(
        gemini_api_key="g",
        unsloth_api_key="k",
        provider_priority="gemini,unsloth",
    )
    chain = ProviderFactory.create(settings)
    assert chain.name == "Chain(Gemini->Unsloth)"


def test_provider_priority_empty_keeps_builtin_order() -> None:
    chain = ProviderFactory.create(_settings(gemini_api_key="g", unsloth_api_key="k"))
    assert chain.name == "Chain(Unsloth->Gemini)"


def test_order_by_priority_pure() -> None:
    from investment_engine.providers.factory import order_by_priority, provider_id

    class _P:
        def __init__(self, name: str) -> None:
            self.name = name

    providers = [_P("LM Studio"), _P("Ollama"), _P("Unsloth"), _P("Gemini")]
    assert [p.name for p in order_by_priority(providers, "unsloth,lmstudio")] == [
        "Unsloth", "LM Studio", "Ollama", "Gemini",
    ]
    # Unknown ids are ignored; unlisted providers keep their relative order.
    assert [p.name for p in order_by_priority(providers, "nope,gemini")] == [
        "Gemini", "LM Studio", "Ollama", "Unsloth",
    ]
    assert [p.name for p in order_by_priority(providers, "")] == [p.name for p in providers]
    assert provider_id("GeminiAlt") == "gemini_alt"
    assert provider_id("LM Studio") == "lmstudio"
    assert provider_id("OpenCodeZen") == "opencode_zen"
