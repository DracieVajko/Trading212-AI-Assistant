from __future__ import annotations
from investment_engine.secrets import load_secrets

import json
import os
from collections.abc import Mapping
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any

# Load .env file if present
try:
    from dotenv import load_dotenv
    load_dotenv()  # Load .env
    load_secrets()  # Also load api.env for Trading212 credentials
except ImportError:
    pass


def _load_strategy_config() -> dict:
    """Load strategy configuration from JSON file."""
    config_path = Path(__file__).parent / "strategy.json"
    try:
        if config_path.exists():
            return json.loads(config_path.read_text(encoding="utf-8"))
    except Exception:
        pass
    return {"strategy": "conservative", "profiles": {}, "overrides": {}}


_STRATEGY_CONFIG = _load_strategy_config()
_ACTIVE_STRATEGY = _STRATEGY_CONFIG.get("strategy", "conservative")
_ACTIVE_PROFILE = _STRATEGY_CONFIG.get("profiles", {}).get(_ACTIVE_STRATEGY, {})
_OVERRIDES = _STRATEGY_CONFIG.get("overrides", {})


def _env(key: str, default: str = "") -> str:
    """Get environment variable with default."""
    return os.getenv(key, default)


def _env_int(key: str, default: int = 0) -> int:
    try:
        return int(os.getenv(key, str(default)))
    except ValueError:
        return default


def _env_bool(key: str, default: bool = False) -> bool:
    val = os.getenv(key, "").lower()
    return val in ("1", "true", "yes", "on") if val else default


@dataclass(slots=True)
class MarketRegimeSettings:
    """Configuration for EXI2 market regime detection."""

    enabled: bool = True
    symbol: str = "EXI2.DE"
    cache_ttl_seconds: int = 3600

    # Timeframe configurations
    timeframes: dict = field(default_factory=lambda: {
        "intraday_15m": {"interval": "15m", "period": "1d", "lookback_bars": 96, "enabled": True, "weight": 0.5},
        "intraday_1h": {"interval": "1h", "period": "5d", "lookback_bars": 120, "enabled": True, "weight": 0.7},
        "daily": {"interval": "1d", "period": "3mo", "lookback_bars": 63, "enabled": True, "weight": 1.5},
        "weekly": {"interval": "1wk", "period": "2y", "lookback_bars": 104, "enabled": True, "weight": 2.0},
        "monthly": {"interval": "1mo", "period": "max", "lookback_bars": 120, "enabled": True, "weight": 1.0},
    })

    # Peak/Valley detection
    peak_valley: dict = field(default_factory=lambda: {
        "prominence_pct": 2.0,
        "min_distance": 5,
        "cluster_threshold_pct": 1.0,
        "min_prominence_bars": 3,
    })

    # Regime classification thresholds
    thresholds: dict = field(default_factory=lambda: {
        # PEAK_HOLD
        "peak_hold_rsi_daily_min": 60,
        "peak_hold_rsi_weekly_min": 55,
        "peak_hold_price_above_sma20_daily": True,
        "peak_hold_price_above_sma50_weekly": True,
        "peak_hold_macd_hist_declining": True,
        "peak_hold_consolidation_days_min": 5,
        "peak_hold_consolidation_range_pct": 2.5,

        # DECLINING
        "declining_price_below_sma20_daily": True,
        "declining_price_below_sma50_daily": True,
        "declining_macd_bearish_cross": True,
        "declining_rsi_daily_max": 50,
        "declining_adx_min": 25,
        "declining_lower_highs": True,
        "declining_lower_lows": True,

        # POTENTIAL_ACCUMULATION_ZONE (keys keep must_buy_* names for config compat)
        "must_buy_near_200dma_tolerance_pct": 2.0,
        "must_buy_near_52w_low_tolerance_pct": 5.0,
        "must_buy_rsi_daily_max": 35,
        "must_buy_rsi_weekly_max": 40,
        "must_buy_volume_spike_threshold": 2.0,
        "must_buy_supertrend_flip_bullish": True,
        "must_buy_macd_weekly_bullish": True,

        # Confidence
        "min_timeframes_agree": 2,
        "confidence_threshold": 0.75,
    })

    # News settings
    news: dict = field(default_factory=lambda: {
        "max_age_hours": 48,
        "min_relevance_score": 60,
        "max_articles_per_symbol": 5,
    })

    # FinViz enrichment
    finviz: dict = field(default_factory=lambda: {
        "enabled": True,
        "get_fundamentals": True,
        "get_sector_breadth": True,
        "sectors": [
            "Technology", "Healthcare", "Financial", "Consumer Cyclical",
            "Industrial", "Energy", "Utilities", "Real Estate",
            "Basic Materials", "Consumer Defensive", "Communication Services",
        ],
    })

    # Reporting
    reporting: dict = field(default_factory=lambda: {
        "include_in_main_report": True,
        "include_charts": False,
        "include_json": True,
    })


def _profile(key: str, default: Any) -> Any:
    """Get value from active strategy profile, with env override, then profile default, then hard default."""
    env_key = f"STRATEGY_{key.upper()}"
    if env_val := os.getenv(env_key):
        # Try to parse as int/float/bool
        if isinstance(default, bool):
            return env_val.lower() in ("1", "true", "yes", "on")
        if isinstance(default, int):
            try:
                return int(env_val)
            except ValueError:
                pass
        if isinstance(default, float):
            try:
                return float(env_val)
            except ValueError:
                pass
        return env_val
    return _ACTIVE_PROFILE.get(key, default)


# Portable defaults; real Tailscale/Pi endpoints come from api.env.
_DEFAULT_LLAMACPP_URLS = [
    "http://127.0.0.1:11435/v1",             # local default
    "http://host.docker.internal:11435/v1",  # Docker internal
]


@dataclass(slots=True)
class EngineSettings:
    """Configuration for the new modular investment engine."""

    reasoning_level: str = "structured"
    preferred_themes: list[str] = field(default_factory=lambda: ["long_term", "quality", "risk_control"])
    preferred_sectors: list[str] = field(default_factory=lambda: ["AI", "Semiconductors", "Cloud", "Data Centers", "Renewables"])
    portfolio_strategy: str = "long_term"
    investment_profile: str = _ACTIVE_STRATEGY  # conservative/balanced/aggressive/very_aggressive
    #: Explicit user cash floor from custom_rules.json investment_rules.
    #: None = no override (regime cash target applies). 0.0 = cash target disabled.
    cash_floor_pct: float | None = None
    #: Explicit signal thresholds from custom_rules.json strategy_aggression.
    #: None = prompt uses historical defaults (60 buy / 65 sell).
    buy_threshold: float | None = None
    sell_threshold: float | None = None
    max_news_age_days: int = _profile("max_news_age_hours", 7 * 24) // 24
    ignore_duplicate_news: bool = True
    strict_fact_mode: bool = True
    confidence_threshold: float = _profile("confidence_threshold", 0.6)
    research_depth: str = "moderate"
    provider: str = _env("PROVIDER", "auto")
    
    # LM Studio (local GPU). Enabled by default: LM Studio is the primary
    # provider, Pi (llama.cpp -> Ollama) the secondary, cloud APIs the fallback.
    # Disable explicitly with LMSTUDIO_ENABLED=0 or "lmstudio_enabled": false.
    lmstudio_enabled: bool = field(default_factory=lambda: _env_bool("LMSTUDIO_ENABLED", True))
    # API-only mode: local providers (LM Studio, llama.cpp, Ollama) are removed
    # from the chain before generation starts — never probed, called, or
    # unloaded. Effective chain: Gemini -> OpenRouter(:free)
    # -> deterministic fallback.
    # API_ONLY=1 or config "api_only": true. OpenCode Zen stays out.
    api_only: bool = _env_bool("API_ONLY", False)
    # Execution mode (selectable per run via --execution-mode or config):
    #   auto   = full chain, locals first (LM Studio -> Pi -> public APIs)
    #   public = public APIs only (same as api_only; locals never touched)
    #   locals = local endpoints only + deterministic fallback (no cloud keys)
    execution_mode: str = _env("EXECUTION_MODE", "auto")
    lm_studio_base_url: str = _env("LM_STUDIO_BASE_URL", "http://127.0.0.1:1234/v1")
    lm_studio_model: str = _env("LM_STUDIO_MODEL", "qwen3.8-9b-distill")
    lm_studio_context_tokens: int = _env_int("LM_STUDIO_CONTEXT_TOKENS", 32768)
    lm_studio_max_output_tokens: int = _env_int("LM_STUDIO_MAX_OUTPUT_TOKENS", 32768)
    #: Opt-in thinking suppression for LM Studio ("none" = answer directly).
    #: Empty string keeps the server's default (thinking on for Qwen3.5).
    lm_studio_reasoning_effort: str = _env("LM_STUDIO_REASONING_EFFORT", "")
    #: Load models with our own context length via /api/v1/models/load instead
    #: of inheriting the server's (often maximum) loaded context.
    lm_studio_auto_load: bool = _env_bool("LM_STUDIO_AUTO_LOAD", True)
    #: Single-model policy (Ollama-like): unload other LLMs before loading.
    lm_studio_exclusive_load: bool = _env_bool("LM_STUDIO_EXCLUSIVE_LOAD", True)
    #: Max concurrent local LLM models loaded at once. Default 1 (single-model policy).
    #: Set to 2+ only on hardware that can hold multiple models in VRAM.
    max_concurrent_models: int = _env_int("MAX_CONCURRENT_MODELS", 1)
    #: Watchdog mode for automated tasks sharing LM Studio with interactive use:
    #: True (default) = priority: evict foreign models; False = cooperative:
    #: pause, release ours, wait for the foreign model to finish (timeout below).
    lm_studio_task_priority: bool = _env_bool("LM_STUDIO_TASK_PRIORITY", True)
    #: Max wait (seconds) in cooperative mode before falling back to the API.
    lm_studio_watchdog_timeout_s: int = _env_int("LM_STUDIO_WATCHDOG_TIMEOUT_S", 3600)
    #: Poll interval (seconds) while waiting for a foreign model to clear.
    lm_studio_watchdog_poll_s: int = _env_int("LM_STUDIO_WATCHDOG_POLL_S", 15)

    # Per-stage LM Studio models (verified served 2026-10-12).
    # reasoning/math/thinking: openai/gpt-oss-20b (fast, 32k ctx).
    # writer (summaries): google/gemma-4-26b-a4b-qat (alt: prism-ml/bonsai-27b,
    # local model configured in LM Studio.
    finance_model: str = _env("FINANCE_MODEL", "qwen3.8-9b-distill")
    thinking_model: str = _env("THINKING_MODEL", "openai/gpt-oss-20b")
    local_fallback_model: str = _env("LOCAL_FALLBACK_MODEL", "qwen3.8-4b")
    
    request_timeout_seconds: int = _env_int("REQUEST_TIMEOUT_SECONDS", 1800)
    decision_model: str = _env("DECISION_MODEL", "qwen3.8-9b-distill")
    writer_model: str = _env("WRITER_MODEL", "google/gemma-4-12b")
    fallback_model: str = _env("FALLBACK_MODEL", "openrouter/free")
    
    # OpenRouter
    openrouter_base_url: str = _env("OPENROUTER_BASE_URL", "https://openrouter.ai/api/v1")
    openrouter_model: str = _env("OPENROUTER_MODEL", "openrouter/free")
    openrouter_api_key: str = _env("OPENROUTER_API_KEY", "")
    openrouter_api_key_alt: str = _env("OPENROUTER_API_KEY_ALT", "")
    openrouter_grok_model: str = _env("OPENROUTER_GROK_MODEL", "x-ai/grok-3-mini")
    openrouter_context_tokens: int = _env_int("OPENROUTER_CONTEXT_TOKENS", 62000)
    openrouter_max_output_tokens: int = _env_int("OPENROUTER_MAX_OUTPUT_TOKENS", 8192)
    gemini_max_output_tokens: int = _env_int("GEMINI_MAX_OUTPUT_TOKENS", 8192)
    opencode_zen_max_output_tokens: int = _env_int("OPENCODE_ZEN_MAX_OUTPUT_TOKENS", 8192)
    
    # Gemini (Google) – free tier available
    gemini_api_key: str = _env("GEMINI_API_KEY", "")
    #: Second Google AI Studio key (same provider, separate quota).
    gemini_api_key_alt: str = _env("GEMINI_API_KEY_ALT", "")
    gemini_model: str = _env("GEMINI_MODEL", "gemini-2.5-flash")
    gemini_base_url: str = _env("GEMINI_BASE_URL", "https://generativelanguage.googleapis.com/v1beta")
    
    
    # OpenCode Zen
    opencode_zen_api_key: str = _env("OPENCODE_ZEN_API_KEY", "")
    opencode_zen_model: str = _env("OPENCODE_ZEN_MODEL", "opencode-zen-free")
    opencode_zen_base_url: str = _env("OPENCODE_ZEN_BASE_URL", "https://api.opencode.ai/v1")
    #: Zen was excluded from the auto chain after empty responses were observed.
    #: With a working key, opt in: OPENCODE_ZEN_IN_CHAIN=1.
    opencode_zen_in_chain: bool = _env_bool("OPENCODE_ZEN_IN_CHAIN", False)

    # Groq (OpenAI-compatible, fast free tier)
    groq_api_key: str = _env("GROQ_API_KEY", "")
    groq_model: str = _env("GROQ_MODEL", "llama-3.1-8b-instant")
    groq_base_url: str = _env("GROQ_BASE_URL", "https://api.groq.com/openai/v1")
    groq_max_output_tokens: int = _env_int("GROQ_MAX_OUTPUT_TOKENS", 8192)

    # OmniRoute (OpenAI-compatible router; model ids are provider-specific)
    omniroute_api_key: str = _env("OMNIROUTE_API_KEY", "")
    omniroute_model: str = _env("OMNIROUTE_MODEL", "s3-pro-free")
    omniroute_base_url: str = _env("OMNIROUTE_BASE_URL", "https://api.cheaperinference.com/v1")
    omniroute_max_output_tokens: int = _env_int("OMNIROUTE_MAX_OUTPUT_TOKENS", 8192)

    #: Ordered cloud links for API-only mode. Default keeps the historical
    #: Gemini-only chain; set e.g. "gemini,openrouter,groq,omniroute".
    api_only_chain: str = _env("API_ONLY_CHAIN", "gemini")
    #: Ordered provider ids for the auto/locals chain (comma list). Empty keeps
    #: the built-in order. Ids: lmstudio,ollama,unsloth,gemini,gemini_alt,
    #: openrouter,groq,omniroute,opencode_zen.
    provider_priority: str = _env("PROVIDER_PRIORITY", "")
    
    # llama.cpp (OpenAI-compatible API on Raspberry Pi 5, port 11435)
    # Tries tailscale IP first, then docker internal. NOTE: the Pi server runs
    # n_ctx=4096 (probed 2026-09-27) — long prompts exceed it; the provider
    # skips itself with a chain-visible error instead of truncating silently.
    llamacpp_base_url: str = _env("LLAMACPP_BASE_URL", _DEFAULT_LLAMACPP_URLS[0])
    llamacpp_model: str = _env("LLAMACPP_MODEL", "qwen3.8-9b")
    llamacpp_context_tokens: int = _env_int("LLAMACPP_CONTEXT_TOKENS", 4096)
    
    # Ollama (separate from llama.cpp)
    ollama_enabled: bool = field(default_factory=lambda: _env_bool("OLLAMA_ENABLED", True))
    ollama_base_url: str = _env("OLLAMA_BASE_URL", "http://127.0.0.1:11434")
    ollama_model: str = _env("OLLAMA_MODEL", "qwen3.8-9b-pi")
    ollama_context_tokens: int = _env_int("OLLAMA_CONTEXT_TOKENS", 128000)
    #: "false" disables thinking on Qwen3/GPT-OSS style models; empty = don't
    #: send the field (older Ollama builds reject it).
    ollama_think: str = _env("OLLAMA_THINK", "")
    ollama_keep_alive: str = _env("OLLAMA_KEEP_ALIVE", "5m")
    ollama_auto_context: bool = _env_bool("OLLAMA_AUTO_CONTEXT", True)

    # Unsloth Desktop (local OpenAI-compatible API on llama-server).
    # Default model: the Nemotron 3.5 Bolt E4B GGUF already benchmarked here;
    # set UNSLOTH_MODEL to any id from GET /v1/models (e.g. the 9B Qwythos).
    unsloth_enabled: bool = _env_bool("UNSLOTH_ENABLED", True)
    unsloth_base_url: str = _env("UNSLOTH_BASE_URL", "http://127.0.0.1:8888/v1")
    unsloth_model: str = _env("UNSLOTH_MODEL", "unsloth/NVIDIA-Nemotron-3.5-Bolt-E4B-GGUF")
    unsloth_api_key: str = _env("UNSLOTH_API_KEY", "")
    unsloth_max_output_tokens: int = _env_int("UNSLOTH_MAX_OUTPUT_TOKENS", 8192)

    # Generic OpenAI-compatible local server (Kolibri, KoboldCpp, vLLM,
    # text-generation-webui, ...): one configurable endpoint instead of a new
    # provider class per server. Opt-in - disabled by default.
    custom_openai_enabled: bool = _env_bool("CUSTOM_OPENAI_ENABLED", False)
    custom_openai_base_url: str = _env("CUSTOM_OPENAI_BASE_URL", "http://127.0.0.1:8080/v1")
    custom_openai_model: str = _env("CUSTOM_OPENAI_MODEL", "local-model")
    custom_openai_api_key: str = _env("CUSTOM_OPENAI_API_KEY", "")

    # Provider load guard: skip local endpoints while their host is busy or the
    # configured model is not resident (cloud chain serves instead). Kill-switch
    # LOAD_GUARD=0 restores the unguarded behaviour. See
    # docs/specs/2026-10-28-provider-busy-guard-design.md for signal details.
    load_guard_enabled: bool = _env_bool("LOAD_GUARD", True)
    load_guard_cooldown_s: int = _env_int("LOAD_GUARD_COOLDOWN_S", 120)
    load_guard_latency_ms: int = _env_int("LOAD_GUARD_LATENCY_MS", 2500)
    load_guard_cpu_pct: int = _env_int("LOAD_GUARD_LOCAL_CPU_PCT", 85)
    load_guard_ram_pct: int = _env_int("LOAD_GUARD_LOCAL_RAM_PCT", 90)
    load_guard_gpu_max_util_pct: int = _env_int("LOAD_GUARD_GPU_MAX_UTIL_PCT", 85)
    load_guard_vram_min_free_mib: int = _env_int("LOAD_GUARD_VRAM_MIN_FREE_MIB", 1500)
    load_guard_use_nvidia_smi: bool = _env_bool("LOAD_GUARD_NVIDIA_SMI", True)
    load_guard_ollama_require_loaded: bool = _env_bool("LOAD_GUARD_OLLAMA_REQUIRE_LOADED", True)
    # After a local provider attempt times out, keep it out of the chain this
    # long (0 = legacy retry-every-stage behaviour from before the load guard).
    local_timeout_cooldown_s: int = _env_int("LOCAL_TIMEOUT_COOLDOWN_S", 300)

    output_folder: str = _env("OUTPUT_FOLDER", "reports")
    archive_folder: str = _env("ARCHIVE_FOLDER", "reports/archive")
    prompt_dir: str = _env("PROMPT_DIR", "investment_engine/prompts")
    # Optional Trading 212 activity CSV used for independent statement
    # reconciliation (read-only; never replaces broker/API truth).
    t212_csv_folder: str = _env("T212_CSV_FOLDER", "data/t212_exports")
    t212_csv_path: str = _env("T212_CSV_PATH", "")
    # English-only default: do not ingest Slovak-language news feeds.
    enable_slovak_news: bool = _env_bool("ENABLE_SLOVAK_NEWS", False)

    # AI aggressiveness profile from strategy
    ai_aggressiveness: str = _profile("ai_aggressiveness", "balanced")
    
    # Watchlist tickers to always monitor (even if not held)
    watchlist: list[str] = field(default_factory=lambda: [
        "AAPL", "MSFT", "NVDA", "TSLA", "GOOGL", "GOOG",
        "NEE", "VWS.CO", "IBE.MC", "RWE.DE",
        "ASML.AS", "SAP.DE", "ASML", "TSM"
    ])
    
    # Playwright fallback for technical data when yfinance fails
    use_playwright_fallback: bool = _env_bool("USE_PLAYWRIGHT_FALLBACK", True)
    playwright_headless: bool = _env_bool("PLAYWRIGHT_HEADLESS", True)
    playwright_timeout_seconds: int = _env_int("PLAYWRIGHT_TIMEOUT_SECONDS", 30)
    
    # Market regime settings
    market_regime: MarketRegimeSettings = field(default_factory=MarketRegimeSettings)

    #: Branch plumbing (never set from config JSON): when a branch already has
    #: its own broker snapshot (live or demo), the broker phase uses it instead
    #: of fetching the live account again.
    t212_snapshot_override: dict | None = None

    @classmethod
    def from_defaults(cls) -> EngineSettings:
        """Create settings with strategy profile applied to market_regime."""
        # Create base instance
        instance = cls()
        # Apply strategy profile to market_regime.news (override defaults)
        instance.market_regime.news["max_age_hours"] = _profile("max_news_age_hours", 48)
        instance.market_regime.news["min_relevance_score"] = _profile("min_relevance_score", 30)
        instance.market_regime.news["max_articles_per_symbol"] = _profile("max_articles_per_symbol", 5)
        return instance

    @classmethod
    def from_mapping(cls, values: Mapping[str, Any] | None = None) -> EngineSettings:
        """Create settings from the project's JSON config, ignoring unrelated keys."""
        values = values or {}
        aliases = {
            "model": "lm_studio_model",
            "num_ctx": "lm_studio_context_tokens",
            "lm_studio_timeout": "request_timeout_seconds",
        }
        allowed = set(cls.__dataclass_fields__)
        normalized = {
            aliases.get(key, key): value
            for key, value in values.items()
            if aliases.get(key, key) in allowed
        }
        # Handle nested market_regime settings
        if "market_regime" in values and isinstance(values["market_regime"], dict):
            normalized["market_regime"] = MarketRegimeSettings(**values["market_regime"])
        # Ensure secrets are loaded from environment if not in config
        for secret_field in (
            "openrouter_api_key",
            "openrouter_api_key_alt",
            "gemini_api_key",
            "gemini_api_key_alt",
            "opencode_zen_api_key",
            "groq_api_key",
            "omniroute_api_key",
            "unsloth_api_key",
            "groq_base_url",
            "omniroute_base_url",
            "unsloth_base_url",
            "lm_studio_base_url",
            "openrouter_base_url",
            "ollama_base_url",
            "gemini_base_url",
            "opencode_zen_base_url",
            "llamacpp_base_url",
            "custom_openai_base_url",
            "custom_openai_api_key",
        ):
            if secret_field in normalized:
                continue
            # Only an actually set env var overrides the dataclass default.
            # Assigning "" here would silently erase base-URL defaults.
            env_value = _env(secret_field.upper(), "")
            if env_value:
                normalized[secret_field] = env_value
        
        # Apply strategy profile to market_regime news settings
        if "market_regime" not in normalized:
            normalized["market_regime"] = {}
        if isinstance(normalized["market_regime"], dict):
            mr = normalized["market_regime"]
            if "news" not in mr:
                mr["news"] = {}
            mr["news"].setdefault("max_age_hours", _profile("max_news_age_hours", 48))
            mr["news"].setdefault("min_relevance_score", _profile("min_relevance_score", 50))
            mr["news"].setdefault("max_articles_per_symbol", _profile("max_articles_per_symbol", 5))
        
        return cls(**normalized)

    def prompt_dir_path(self) -> Path:
        return Path(self.prompt_dir)


def resolve_execution_mode(settings) -> str:
    """Effective execution mode: 'public' | 'locals' | 'auto'.

    Legacy API_ONLY=1 (or config api_only) maps to 'public'. Unknown values
    fall back to 'auto'. Never raises.
    """
    try:
        mode = str(getattr(settings, "execution_mode", "auto") or "auto").strip().lower()
        if mode in ("public", "api_only"):
            return "public"
        if mode in ("locals", "local", "local_only"):
            return "locals"
        if mode not in ("auto", ""):
            # unknown value: fall through to api_only check
            pass
        if bool(getattr(settings, "api_only", False)):
            return "public"
        return "auto"
    except Exception:
        return "auto"