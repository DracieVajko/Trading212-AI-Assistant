"""Provider modes, stage routing, llamacpp guard (Step 3).

Strictly offline: stub providers, no HTTP, no local endpoints.
(User rule: tests use API/offline only.)
"""
from __future__ import annotations

from types import SimpleNamespace


def _settings(**kw):
    from investment_engine.config.settings import EngineSettings
    base = dict(
        provider="auto", api_only=False, execution_mode="auto",
        lmstudio_enabled=False,
        ollama_enabled=True,
        lm_studio_base_url="http://127.0.0.1:9/v1",
        lm_studio_model="qwen3.8-9b-distill",
        lm_studio_context_tokens=32000, lm_studio_max_output_tokens=8192,
        request_timeout_seconds=60,
        decision_model="qwen3.8-9b-distill", writer_model="google/gemma-4-12b",
        finance_model="qwen3.8-9b-distill", thinking_model="openai/gpt-oss-20b",
        local_fallback_model="qwen3.8-4b",
        fallback_model="openrouter/free",
        ollama_base_url="http://127.0.0.1:9", ollama_model="qwen3.8-9b-pi",
        ollama_context_tokens=128000,
        gemini_api_key="", openrouter_api_key="",
        gemini_api_key_alt="", openrouter_api_key_alt="",
        opencode_zen_api_key="",
        unsloth_api_key="",
    )
    base.update(kw)
    return EngineSettings(**{k: v for k, v in base.items()
                             if k in EngineSettings.__dataclass_fields__})


def test_resolve_execution_mode():
    from investment_engine.config.settings import resolve_execution_mode

    assert resolve_execution_mode(_settings(api_only=True)) == "public"
    assert resolve_execution_mode(_settings(execution_mode="public")) == "public"
    assert resolve_execution_mode(_settings(execution_mode="locals")) == "locals"
    assert resolve_execution_mode(_settings(execution_mode="LOCAL_ONLY")) == "locals"
    assert resolve_execution_mode(_settings()) == "auto"
    assert resolve_execution_mode(_settings(execution_mode="nonsense")) == "auto"
    assert resolve_execution_mode(None) == "auto"


def test_public_chain_has_no_locals():
    from investment_engine.providers.factory import ProviderFactory

    chain = ProviderFactory.create(_settings(execution_mode="public"))
    names = chain.name if hasattr(chain, "name") else ""
    assert "LM Studio" not in names and "Ollama" not in names
    # no keys configured -> deterministic terminal link, never a probe
    assert "NoCloudKey" in names


def test_locals_chain_has_no_cloud():
    from investment_engine.providers.factory import ProviderFactory

    chain = ProviderFactory.create(_settings(execution_mode="locals",
                                             gemini_api_key="x"))
    names = chain.name if hasattr(chain, "name") else ""
    assert "Gemini" not in names
    assert "Ollama" in names


def test_auto_chain_full_order_lmstudio_pi_cloud():
    """Agreed 2026-09-28: LM Studio -> llama.cpp(Pi) -> Ollama(Pi) -> Gemini
    -> OpenRouter(:free). Offline: all links constructed, no HTTP."""
    from investment_engine.providers.factory import ProviderFactory

    links = ProviderFactory._build_chain(_settings(
        lmstudio_enabled=True,
        gemini_api_key="g", openrouter_api_key="o",
    ))
    order = [p.name for p in links]
    assert order == ["LM Studio", "Ollama", "Gemini", "OpenRouter"]


def test_auto_chain_skips_cloud_without_keys():
    from investment_engine.providers.factory import ProviderFactory

    links = ProviderFactory._build_chain(_settings(lmstudio_enabled=True))
    order = [p.name for p in links]
    assert order == ["LM Studio", "Ollama"]
    assert "OpenRouter" not in order and "Gemini" not in order


def test_openrouter_free_model_uses_free_rotation():
    from investment_engine.providers.openrouter import OpenRouterProvider

    p = OpenRouterProvider(model="openrouter/free", api_key="x")
    models = p._models_to_try()
    assert models and all(m == "openrouter/free" or m.endswith(":free") for m in models)


def test_openrouter_pinned_model_has_no_silent_fallback():
    from investment_engine.providers.openrouter import OpenRouterProvider

    p = OpenRouterProvider(model="x-ai/grok-3-mini", api_key="x")
    assert p._models_to_try() == ["x-ai/grok-3-mini"]


def test_model_for_stage_map():
    import investment_engine.main as m

    s = {"decision_model": "D", "writer_model": "W",
         "finance_model": "F", "thinking_model": "T"}
    assert m._model_for_stage(s, "summary") == "W"
    assert m._model_for_stage(s, "discovery") == "T"
    assert m._model_for_stage(s, "decision") == "F"
    assert m._model_for_stage(s, "ai_recommendations") == "F"
    assert m._model_for_stage(s, "news_events") == "D"
    ns = SimpleNamespace(decision_model="D", writer_model="W",
                         finance_model="F", thinking_model="T")
    assert m._model_for_stage(ns, "decision") == "F"


def test_try_lmstudio_stage_paths():
    import investment_engine.main as m
    from investment_engine.providers.fallback import ChainedFallbackProvider
    from investment_engine.providers.lmstudio import LMStudioProvider

    class _StubLM(LMStudioProvider):
        def __init__(self, ok=True):
            self._ok = ok
            self.seen = []

        @property
        def name(self):
            return "LM Studio"

        def generate(self, prompt, *, stage, context=None):
            self.seen.append(((context or {}).get("model"), (context or {}).get("read_timeout_s")))
            if self._ok:
                return "finance answer"
            return f"[{stage}] LM Studio error: down"

    s = {"lmstudio_enabled": True, "decision_model": "D", "writer_model": "W",
         "finance_model": "F", "thinking_model": "T"}

    # disabled policy -> no attempt
    assert m._try_lmstudio_stage(ChainedFallbackProvider([_StubLM()]),
                                 "p", settings=dict(s, lmstudio_enabled=False),
                                 stage="decision", tokens=100) == (None, None)
    # undesignated stage -> chain default
    chain = ChainedFallbackProvider([_StubLM()])
    assert m._try_lmstudio_stage(chain, "p", settings=s,
                                 stage="news_events", tokens=100) == (None, None)
    assert chain.providers[0].seen == []
    # designated stage success, truthful served model + thinking timeout
    served, out = m._try_lmstudio_stage(chain, "p", settings=s,
                                        stage="discovery", tokens=100)
    assert (served, out) == ("T", "finance answer")
    assert chain.providers[0].seen == [("T", 1200)]
    # designated stage failure -> fall back to chain
    bad = ChainedFallbackProvider([_StubLM(ok=False)])
    assert m._try_lmstudio_stage(bad, "p", settings=s,
                                 stage="decision", tokens=100) == (None, None)
    # no LM Studio link in chain -> no attempt
    from investment_engine.providers.base import BaseLLMProvider

    class _Other(BaseLLMProvider):
        name = "Other"

        def generate(self, prompt, *, stage, context=None):
            return "x"

    assert m._try_lmstudio_stage(ChainedFallbackProvider([_Other()]), "p",
                                 settings=s, stage="decision", tokens=100) == (None, None)


def test_llamacpp_context_guard_offline():
    from investment_engine.providers.llamacpp import LlamaCppProvider

    p = LlamaCppProvider(base_url="http://127.0.0.1:9/v1", max_context_tokens=4096,
                         max_output_tokens=512)
    long_prompt = "x" * (4096 * 4 * 2)  # ~8k tokens, over 85% of 4096
    res = p.generate(long_prompt, stage="decision")
    assert res.startswith("[decision]") and "context budget" in res
    # short prompt would attempt HTTP (unreachable here) -> error string, no raise
    res2 = p.generate("hi", stage="decision")
    assert res2.startswith("[decision]")


def test_presets_thinking_and_finance():
    from investment_engine.providers.presets import (
        FINANCE_STAGES, THINKING_STAGES, WRITER_STAGES, preset_for)

    assert "discovery" in THINKING_STAGES and "summary" in WRITER_STAGES
    assert {"decision", "ai_recommendations"} <= set(FINANCE_STAGES)
    assert preset_for("discovery")["min_tokens_floor"] == 2048
    assert preset_for("decision")["temperature"] == 0.6
    assert preset_for("summary")["temperature"] == 0.2


def test_execution_mode_from_mapping():
    from investment_engine.config.settings import EngineSettings, resolve_execution_mode

    assert resolve_execution_mode(EngineSettings.from_mapping({"execution_mode": "locals"})) == "locals"
    assert resolve_execution_mode(EngineSettings.from_mapping({"api_only": True})) == "public"


def test_ollama_error_names_model_and_body(monkeypatch):
    """NB2 run 120a8d79: bare '404 for /api/chat' hid a model mismatch
    (gemma4:12b requested, Pi has qwen3.8-9b-pi). The message must name both."""
    import requests

    from investment_engine.providers.ollama import OllamaProvider

    class _Resp:
        status_code = 404
        text = '{"error":"model \'gemma4:12b\' not found"}'

        def raise_for_status(self):
            raise requests.HTTPError("404 Client Error: Not Found for url")

        def json(self):
            raise AssertionError("must not parse on error")

    monkeypatch.setattr(requests, "post", lambda *a, **k: _Resp())
    out = OllamaProvider(base_url="http://127.0.0.1:9", model="gemma4:12b").generate(
        "hi", stage="decision")
    assert out.startswith("[decision]")
    assert "model=gemma4:12b" in out and "not found" in out

def test_custom_openai_local_link_in_chain():
    from investment_engine.providers.factory import ProviderFactory

    chain = ProviderFactory._build_chain(_settings(
        custom_openai_enabled=True,
        custom_openai_base_url="http://127.0.0.1:8080/v1",
        custom_openai_model="kolibri-model",
    ))
    names = [p.name for p in chain]
    assert "CustomOpenAI" in names
    custom = next(p for p in chain if p.name == "CustomOpenAI")
    assert custom.model == "kolibri-model"
    assert custom.local is True


def test_custom_openai_absent_by_default():
    from investment_engine.providers.factory import ProviderFactory

    chain = ProviderFactory._build_chain(_settings())
    assert "CustomOpenAI" not in [p.name for p in chain]
