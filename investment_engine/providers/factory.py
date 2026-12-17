from __future__ import annotations

import logging

import requests

from investment_engine.config.settings import EngineSettings
from investment_engine.providers.base import BaseLLMProvider
from investment_engine.providers.config import CloudProviderSpec
from investment_engine.providers.fallback import (
    ChainedFallbackProvider,
    FallbackProvider,
)
from investment_engine.providers.gemini import GeminiAltProvider, GeminiProvider
from investment_engine.providers.llamacpp import LlamaCppProvider
from investment_engine.providers.lmstudio import LMStudioProvider
from investment_engine.providers.ollama import OllamaProvider
from investment_engine.providers.openai_compat import OpenAICompatProvider
from investment_engine.providers.opencode_zen import OpenCodeZenProvider
from investment_engine.providers.openrouter import OpenRouterProvider
from investment_engine.providers.permissions import API_ONLY_DISABLED

logger = logging.getLogger(__name__)

#: Canonical provider ids accepted by PROVIDER_PRIORITY (order = built-in order).
PROVIDER_IDS = (
    "lmstudio", "ollama", "unsloth", "gemini", "gemini_alt",
    "openrouter", "groq", "omniroute", "opencode_zen",
)

_PROVIDER_ID_BY_NAME = {
    "lmstudio": "lmstudio",
    "ollama": "ollama",
    "unsloth": "unsloth",
    "gemini": "gemini",
    "geminialt": "gemini_alt",
    "openrouter": "openrouter",
    "groq": "groq",
    "omniroute": "omniroute",
    "opencodezen": "opencode_zen",
    "llamacpp": "llamacpp",
}


def provider_id(display_name: str) -> str:
    """Normalize a provider display name ("LM Studio") to its config id."""
    key = "".join(ch for ch in str(display_name).lower() if ch.isalnum())
    return _PROVIDER_ID_BY_NAME.get(key, key)


def order_by_priority(providers: list, priority: str = "") -> list:
    """Reorder providers by PROVIDER_PRIORITY; unknown ids are ignored.

    Providers not mentioned keep their relative order after the listed ones.
    Empty priority returns the input order unchanged.
    """
    wanted = [part.strip().lower() for part in str(priority or "").split(",") if part.strip()]
    if not wanted:
        return list(providers)
    by_id: dict[str, object] = {}
    for provider in providers:
        by_id.setdefault(provider_id(provider.name), provider)
    ordered = [by_id.pop(pid) for pid in wanted if pid in by_id]
    ordered.extend(by_id.values())
    return ordered


def _ollama_think(settings) -> bool | None:
    """Parse OLLAMA_THINK: None = don't send, else explicit boolean."""
    raw = str(getattr(settings, "ollama_think", "") or "").strip().lower()
    if raw in ("0", "false", "no", "off"):
        return False
    if raw in ("1", "true", "yes", "on"):
        return True
    return None


def _ollama_kwargs(settings) -> dict:
    """Ollama options shared by every construction site."""
    return {
        "think": _ollama_think(settings),
        "keep_alive": str(getattr(settings, "ollama_keep_alive", "5m") or ""),
        "auto_context": bool(getattr(settings, "ollama_auto_context", True)),
        "timeout_seconds": int(getattr(settings, "request_timeout_seconds", 1800) or 1800),
    }


class ProviderFactory:
    """Create a provider instance using automatic selection and chained fallback."""

    #: Providers excluded before generation starts in API-only mode.
    API_ONLY_DISABLED = API_ONLY_DISABLED

    @staticmethod
    def _api_only_names(settings: EngineSettings) -> list[str]:
        raw = str(getattr(settings, "api_only_chain", "gemini") or "gemini")
        names = [part.strip().lower() for part in raw.split(",") if part.strip()]
        return names or ["gemini"]

    @staticmethod
    def api_only_chain(settings: EngineSettings) -> BaseLLMProvider:
        """Cloud-only chain in the order configured by API_ONLY_CHAIN.

        Default ``gemini`` keeps the historical single-link chain. Any link
        whose key is missing is skipped, and an unknown name only logs.
        """

        builders = {
            "gemini": ProviderFactory._gemini,
            "gemini_alt": ProviderFactory._gemini_alt,
            "openrouter": ProviderFactory._openrouter,
            "groq": ProviderFactory._groq,
            "omniroute": ProviderFactory._omniroute,
            "opencode_zen": ProviderFactory._opencode_zen,
        }
        key_fields = {
            "gemini": "gemini_api_key",
            "gemini_alt": "gemini_api_key_alt",
            "openrouter": "openrouter_api_key",
            "groq": "groq_api_key",
            "omniroute": "omniroute_api_key",
            "opencode_zen": "opencode_zen_api_key",
        }
        chain: list[BaseLLMProvider] = []
        for name in ProviderFactory._api_only_names(settings):
            build = builders.get(name)
            if build is None:
                logger.warning("ProviderFactory: unknown API-only link %r", name)
                continue
            # Settings are the source of truth: a provider constructor may fall
            # back to os.getenv, which would resurrect a key the caller blanked.
            field = key_fields.get(name, "")
            if not str(getattr(settings, field, "") or ""):
                logger.info("ProviderFactory: API-only link %s skipped (no key)", name)
                continue
            try:
                provider = build(settings)
            except Exception:
                logger.debug("best-effort ignore")
                continue
            chain.append(provider)
        if len(chain) == 1:
            return chain[0]
        if chain:
            logger.info("ProviderFactory: API-only chain %s",
                        " -> ".join(p.name for p in chain))
            return ChainedFallbackProvider(chain)
        logger.warning("ProviderFactory: API-only mode with no cloud keys; deterministic fallback only")
        return ProviderFactory._no_key_chain()

    @staticmethod
    def locals_chain(settings: EngineSettings) -> BaseLLMProvider:
        """Locals only: LM Studio -> Ollama (Pi) -> deterministic.

        llama.cpp was retired (the Pi endpoint no longer exists). The Ollama
        link is kept as a small-context last resort; over-budget prompts fall
        through to the deterministic fallback.
        """
        chain: list[BaseLLMProvider] = []
        if bool(getattr(settings, "lmstudio_enabled", True)):
            try:
                chain.append(LMStudioProvider(
                    base_url=settings.lm_studio_base_url,
                    model=settings.lm_studio_model,
                    max_context_tokens=settings.lm_studio_context_tokens,
                    max_output_tokens=settings.lm_studio_max_output_tokens,
                    timeout_seconds=settings.request_timeout_seconds,
                    reasoning_effort=getattr(settings, "lm_studio_reasoning_effort", ""),
                    auto_load=getattr(settings, "lm_studio_auto_load", True),
                    exclusive_load=getattr(settings, "lm_studio_exclusive_load", True),
                    max_concurrent_models=getattr(settings, "max_concurrent_models", 1),
                    watchdog_priority=getattr(settings, "lm_studio_task_priority", True),
                    watchdog_timeout_s=getattr(settings, "lm_studio_watchdog_timeout_s", 3600),
                    watchdog_poll_s=getattr(settings, "lm_studio_watchdog_poll_s", 15),
                ))
            except Exception:
                logger.debug("best-effort ignore")
        else:
            logger.info("ProviderFactory: LM Studio disabled by policy (LMSTUDIO_ENABLED=0)")
        if bool(getattr(settings, "ollama_enabled", True)):
            try:
                chain.append(OllamaProvider(
                    base_url=settings.ollama_base_url,
                    model=settings.ollama_model,
                    max_context_tokens=settings.ollama_context_tokens,
                    max_output_tokens=settings.lm_studio_max_output_tokens,
                    **_ollama_kwargs(settings),
                ))
            except Exception:
                logger.debug("best-effort ignore")
        else:
            logger.info("ProviderFactory: Ollama disabled by policy (OLLAMA_ENABLED=0)")
        if bool(getattr(settings, "unsloth_enabled", True)) and getattr(
            settings, "unsloth_api_key", ""
        ):
            try:
                chain.append(ProviderFactory._unsloth(settings))
            except Exception:
                logger.debug("best-effort ignore")
        _custom = ProviderFactory._custom_openai(settings)
        if _custom is not None:
            chain.append(_custom)
        chain = order_by_priority(chain, getattr(settings, "provider_priority", ""))
        if len(chain) == 1:
            return chain[0]
        if chain:
            logger.info("ProviderFactory: locals chain %s",
                        " -> ".join(p.name for p in chain))
            return ChainedFallbackProvider(chain)
        logger.warning("ProviderFactory: locals mode with no local providers; deterministic fallback only")
        return ProviderFactory._no_key_chain("locals mode, no local provider reachable")

    @staticmethod
    def _no_key_chain(reason: str = "API-only mode, no key") -> BaseLLMProvider:
        """No-provider path: a one-link chain whose link always errors, so
        every stage degrades to the deterministic fallback without any probe."""
        from investment_engine.providers.base import BaseLLMProvider as _Base

        _reason = reason

        class _NoKey(_Base):
            name = "NoCloudKey"

            def generate(self, prompt: str, *, stage: str, context: dict | None = None) -> str:
                return f"[{stage}] provider unavailable ({_reason})"

        return ChainedFallbackProvider([_NoKey()])

    @staticmethod
    def create(settings: EngineSettings | None = None) -> BaseLLMProvider:
        settings = settings or EngineSettings.from_defaults()
        from investment_engine.config.settings import resolve_execution_mode as _mode
        mode = _mode(settings)
        # DIAGNOSTIC: log effective mode for live verification
        logger.info("ProviderFactory.create: effective mode=%s, api_only=%s, preferred_provider=%s",
                    mode, getattr(settings, "api_only", False), getattr(settings, "provider", "auto"))
        if mode == "public":
            # API_ONLY mode: verify no local providers are constructed
            from investment_engine.providers.telemetry import (
                track_local_ai_attempt as _track_local_ai,
            )
            _track_local_ai(blocked=True)
            return ProviderFactory.api_only_chain(settings)
        if mode == "locals":
            return ProviderFactory.locals_chain(settings)
        preferred = (settings.provider or "auto").lower()

        if preferred == "openrouter":
            return ProviderFactory._openrouter(settings)
        if preferred == "gemini":
            return ProviderFactory._gemini(settings)
        if preferred == "gemini_alt":
            return ProviderFactory._gemini_alt(settings)
        if preferred == "opencode_zen":
            return ProviderFactory._opencode_zen(settings)
        if preferred == "groq":
            return ProviderFactory._groq(settings)
        if preferred == "omniroute":
            return ProviderFactory._omniroute(settings)
        if preferred == "unsloth":
            return ProviderFactory._unsloth(settings)
        if preferred == "ollama":
            return ProviderFactory._ollama(settings)
        if preferred == "lmstudio":
            return ProviderFactory._lmstudio(settings)
        if preferred not in ("auto", ""):
            # Unknown preferred – fall through to auto
            pass

        # Auto: build full chain based on available keys / services
        chain = ProviderFactory._build_chain(settings)
        if len(chain) == 1:
            return chain[0]
        if len(chain) > 1:
            logger.info("ProviderFactory: auto chain %s", " -> ".join(p.name for p in chain))
            return ChainedFallbackProvider(chain)
        return ProviderFactory._lmstudio(settings)

    @staticmethod
    def _build_chain(settings: EngineSettings) -> list[BaseLLMProvider]:
        chain: list[BaseLLMProvider] = []
        # 1. LM Studio (local workstation) – PRIMARY. Enabled by default
        # (LMSTUDIO_ENABLED=1); disable explicitly with LMSTUDIO_ENABLED=0.
        if bool(getattr(settings, "lmstudio_enabled", True)):
            try:
                lm = LMStudioProvider(
                    base_url=settings.lm_studio_base_url,
                    model=settings.lm_studio_model,
                    max_context_tokens=settings.lm_studio_context_tokens,
                    max_output_tokens=settings.lm_studio_max_output_tokens,
                    timeout_seconds=settings.request_timeout_seconds,
                    reasoning_effort=getattr(settings, "lm_studio_reasoning_effort", ""),
                    auto_load=getattr(settings, "lm_studio_auto_load", True),
                    exclusive_load=getattr(settings, "lm_studio_exclusive_load", True),
                    max_concurrent_models=getattr(settings, "max_concurrent_models", 1),
                    watchdog_priority=getattr(settings, "lm_studio_task_priority", True),
                    watchdog_timeout_s=getattr(settings, "lm_studio_watchdog_timeout_s", 3600),
                    watchdog_poll_s=getattr(settings, "lm_studio_watchdog_poll_s", 15),
                )
                chain.append(lm)
            except Exception:
                logger.debug("best-effort ignore")
        else:
            logger.info("ProviderFactory: LM Studio disabled by policy (LMSTUDIO_ENABLED=0)")

        # 2. Ollama (Raspberry Pi 5, Tailscale) – small-context last resort.
        if bool(getattr(settings, "ollama_enabled", True)):
            try:
                ollama = OllamaProvider(
                    base_url=settings.ollama_base_url,
                    model=settings.ollama_model,
                    max_context_tokens=settings.ollama_context_tokens,
                    max_output_tokens=settings.lm_studio_max_output_tokens,
                    **_ollama_kwargs(settings),
                )
                chain.append(ollama)
            except Exception:
                logger.debug("best-effort ignore")
        else:
            logger.info("ProviderFactory: Ollama disabled by policy (OLLAMA_ENABLED=0)")

        # 3. Unsloth Desktop (local OpenAI-compatible server; only with a key).
        if bool(getattr(settings, "unsloth_enabled", True)) and getattr(
            settings, "unsloth_api_key", ""
        ):
            try:
                chain.append(ProviderFactory._unsloth(settings))
            except Exception:
                logger.debug("best-effort ignore")

        # 3b. Generic OpenAI-compatible local server (Kolibri, KoboldCpp, vLLM...)
        _custom = ProviderFactory._custom_openai(settings)
        if _custom is not None:
            chain.append(_custom)

        # 4. Gemini – free tier fallback (first cloud link)
        if getattr(settings, "gemini_api_key", ""):
            try:
                chain.append(ProviderFactory._gemini(settings))
            except Exception:
                logger.debug("best-effort ignore")

        # 4b. Gemini with the second key (separate quota).
        if getattr(settings, "gemini_api_key_alt", ""):
            try:
                chain.append(ProviderFactory._gemini_alt(settings))
            except Exception:
                logger.debug("best-effort ignore")

        # 5. OpenRouter – :free models only (FREE_MODELS rotation inside the
        # provider when model is "openrouter/free"; a user-pinned specific
        # model is used as-is with no silent fallback). Skipped without key.
        if getattr(settings, "openrouter_api_key", ""):
            try:
                chain.append(ProviderFactory._openrouter(settings))
            except Exception:
                logger.debug("best-effort ignore")

        # 6. Groq – fast OpenAI-compatible free tier.
        if getattr(settings, "groq_api_key", ""):
            try:
                chain.append(ProviderFactory._groq(settings))
            except Exception:
                logger.debug("best-effort ignore")

        # 7. OmniRoute – OpenAI-compatible router (model ids are its own).
        if getattr(settings, "omniroute_api_key", ""):
            try:
                chain.append(ProviderFactory._omniroute(settings))
            except Exception:
                logger.debug("best-effort ignore")

        # 8. OpenCode Zen – opt-in: empty responses were observed historically.
        if getattr(settings, "opencode_zen_api_key", "") and bool(
            getattr(settings, "opencode_zen_in_chain", False)
        ):
            try:
                chain.append(ProviderFactory._opencode_zen(settings))
            except Exception:
                logger.debug("best-effort ignore")

        # Note: OpenCode Zen is opt-in (OPENCODE_ZEN_IN_CHAIN=1).
        # Available explicitly with PROVIDER=opencode_zen regardless.

        # User priority order (PROVIDER_PRIORITY) wins over the built-in order.
        chain = order_by_priority(chain, getattr(settings, "provider_priority", ""))

        # Filter only key-based providers when key missing; keep local providers (LMStudio/llama.cpp/Ollama) even if not currently reachable
        filtered: list[BaseLLMProvider] = []
        for p in chain:
            if (
                getattr(p, "local", False)
                or isinstance(p, (LMStudioProvider, LlamaCppProvider, OllamaProvider))
                or ProviderFactory._is_available(p)
            ):
                filtered.append(p)
            else:
                logger.debug("ProviderFactory: skipping unavailable %s (no API key)", p.name)
        return filtered if filtered else chain

    @staticmethod
    def _lmstudio(settings: EngineSettings) -> BaseLLMProvider:
        # Explicit provider="lmstudio": LM Studio is primary by policy
        # (enabled by default). If disabled via LMSTUDIO_ENABLED=0, degrade
        # to the auto chain without LM Studio and warn.
        if not bool(getattr(settings, "lmstudio_enabled", True)):
            logger.warning("ProviderFactory: LM Studio disabled (LMSTUDIO_ENABLED=0); using auto chain")
            chain = [p for p in ProviderFactory._build_chain(settings)
                     if not isinstance(p, LMStudioProvider)]
            if len(chain) == 1:
                return chain[0]
            if chain:
                return ChainedFallbackProvider(chain)
            return ProviderFactory._ollama(settings)
        primary = LMStudioProvider(
            base_url=settings.lm_studio_base_url,
            model=settings.lm_studio_model,
            max_context_tokens=settings.lm_studio_context_tokens,
            max_output_tokens=settings.lm_studio_max_output_tokens,
            timeout_seconds=settings.request_timeout_seconds,
            reasoning_effort=getattr(settings, "lm_studio_reasoning_effort", ""),
            auto_load=getattr(settings, "lm_studio_auto_load", True),
            exclusive_load=getattr(settings, "lm_studio_exclusive_load", True),
            max_concurrent_models=getattr(settings, "max_concurrent_models", 1),
                    watchdog_priority=getattr(settings, "lm_studio_task_priority", True),
                    watchdog_timeout_s=getattr(settings, "lm_studio_watchdog_timeout_s", 3600),
                    watchdog_poll_s=getattr(settings, "lm_studio_watchdog_poll_s", 15),
        )
        # Explicit lmstudio request - still attach full fallback chain for robustness
        # (any cloud fallback key present: Gemini / OpenRouter)
        _has_cloud = bool(
            settings.openrouter_api_key
            or getattr(settings, "gemini_api_key", "")
            or getattr(settings, "opencode_zen_api_key", "")
            or getattr(settings, "groq_api_key", "")
            or getattr(settings, "omniroute_api_key", "")
        )
        if _has_cloud and (settings.provider or "").lower() == "lmstudio":
            # Explicit lmstudio request – still attach chain as fallback for robustness
            chain = ProviderFactory._build_chain(settings)
            # Ensure primary is first
            if chain and chain[0].name == primary.name:
                return ChainedFallbackProvider(chain)
        return primary

    @staticmethod
    def _openrouter(settings: EngineSettings) -> BaseLLMProvider:
        return OpenRouterProvider(
            base_url=settings.openrouter_base_url,
            model=settings.openrouter_model,
            api_key=settings.openrouter_api_key,
            max_context_tokens=settings.openrouter_context_tokens,
            max_output_tokens=settings.openrouter_max_output_tokens,
        )

    @staticmethod
    def _gemini(settings: EngineSettings) -> BaseLLMProvider:
        return CloudProviderSpec(
            factory=GeminiProvider,
            api_key=settings.gemini_api_key,
            model=settings.gemini_model,
            base_url=settings.gemini_base_url,
            max_output_tokens=settings.gemini_max_output_tokens,
        ).build()

    @staticmethod
    def _gemini_alt(settings: EngineSettings) -> BaseLLMProvider:
        return CloudProviderSpec(
            factory=GeminiAltProvider,
            api_key=getattr(settings, "gemini_api_key_alt", ""),
            model=settings.gemini_model,
            base_url=settings.gemini_base_url,
            max_output_tokens=settings.gemini_max_output_tokens,
        ).build()

    @staticmethod
    def _opencode_zen(settings: EngineSettings) -> BaseLLMProvider:
        return CloudProviderSpec(
            factory=OpenCodeZenProvider,
            api_key=settings.opencode_zen_api_key,
            model=settings.opencode_zen_model,
            base_url=settings.opencode_zen_base_url,
            max_output_tokens=settings.opencode_zen_max_output_tokens,
        ).build()

    @staticmethod
    def _groq(settings: EngineSettings) -> BaseLLMProvider:
        return OpenAICompatProvider(
            "Groq",
            api_key=getattr(settings, "groq_api_key", ""),
            model=getattr(settings, "groq_model", "llama-3.1-8b-instant"),
            base_url=getattr(settings, "groq_base_url", "https://api.groq.com/openai/v1"),
            max_output_tokens=getattr(settings, "groq_max_output_tokens", 8192),
        )

    @staticmethod
    def _omniroute(settings: EngineSettings) -> BaseLLMProvider:
        return OpenAICompatProvider(
            "OmniRoute",
            api_key=getattr(settings, "omniroute_api_key", ""),
            model=getattr(settings, "omniroute_model", "s3-pro-free"),
            base_url=getattr(
                settings, "omniroute_base_url", "https://api.cheaperinference.com/v1"
            ),
            max_output_tokens=getattr(settings, "omniroute_max_output_tokens", 8192),
        )

    @staticmethod
    def _unsloth(settings: EngineSettings) -> BaseLLMProvider:
        provider = OpenAICompatProvider(
            "Unsloth",
            api_key=getattr(settings, "unsloth_api_key", ""),
            model=getattr(
                settings,
                "unsloth_model",
                "unsloth/NVIDIA-Nemotron-3.5-Bolt-E4B-GGUF",
            ),
            base_url=getattr(settings, "unsloth_base_url", "http://127.0.0.1:8888/v1"),
            max_output_tokens=getattr(settings, "unsloth_max_output_tokens", 8192),
            # Local models can be slow on large prompts; use the project-wide
            # request timeout instead of a short fixed read timeout (seen:
            # ReadTimeout at 600 s during a scheduled run).
            timeout=(10, int(getattr(settings, "request_timeout_seconds", 1800) or 1800)),
        )
        provider.local = True
        return provider

    @staticmethod
    def _custom_openai(settings: EngineSettings) -> BaseLLMProvider | None:
        """Generic OpenAI-compatible local server, when enabled. None otherwise.

        One configurable endpoint covers Kolibri, KoboldCpp, vLLM,
        text-generation-webui and any other server speaking /chat/completions,
        instead of a new provider class per server.
        """
        if not bool(getattr(settings, "custom_openai_enabled", False)):
            return None
        base_url = str(getattr(settings, "custom_openai_base_url", "") or "")
        if "://" not in base_url:
            return None
        provider = OpenAICompatProvider(
            "CustomOpenAI",
            # Local servers usually need no auth; the generic client requires
            # a non-empty key, so a harmless placeholder is sent.
            api_key=getattr(settings, "custom_openai_api_key", "") or "local",
            model=getattr(settings, "custom_openai_model", "local-model"),
            base_url=base_url,
            max_output_tokens=getattr(settings, "lm_studio_max_output_tokens", 8192),
            timeout=(10, int(getattr(settings, "request_timeout_seconds", 1800) or 1800)),
        )
        provider.local = True
        return provider

    @staticmethod
    def _ollama(settings: EngineSettings) -> BaseLLMProvider:
        if not bool(getattr(settings, "ollama_enabled", True)):
            raise RuntimeError("Ollama disabled by policy (OLLAMA_ENABLED=0)")
        primary = OllamaProvider(
            base_url=settings.ollama_base_url,
            model=settings.ollama_model,
            max_context_tokens=settings.ollama_context_tokens,
            max_output_tokens=settings.lm_studio_max_output_tokens,
            **_ollama_kwargs(settings),
        )
        if settings.openrouter_api_key:
            fallback = ProviderFactory._openrouter(settings)
            return FallbackProvider(primary=primary, fallback=fallback)
        return primary

    @staticmethod
    def _is_available(provider: BaseLLMProvider) -> bool:
        # Availability of keyed cloud providers is api_key presence.
        if isinstance(provider, OpenAICompatProvider):
            return bool(provider.api_key)
        if isinstance(provider, OpenRouterProvider):
            return bool(provider.api_key)
        if isinstance(provider, GeminiProvider):
            return bool(provider.api_key)
        if isinstance(provider, OpenCodeZenProvider):
            return bool(provider.api_key)
        if isinstance(provider, LlamaCppProvider):
            try:
                response = requests.get(f"{provider.base_url}/models", timeout=3)
                return response.status_code == 200
            except Exception:
                return False
        if isinstance(provider, LMStudioProvider):
            try:
                response = requests.get(f"{provider.base_url}/models", timeout=3)
                return response.status_code == 200
            except Exception:
                return False
        return True