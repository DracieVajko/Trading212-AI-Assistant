from __future__ import annotations

import logging
import os
import threading
import time
from typing import Any

import requests

from investment_engine.providers.presets import merge_sampling, preset_for

from .base import BaseLLMProvider
from .context_budget import (
    context_is_sufficient as _context_is_sufficient,
)
from .context_budget import (
    context_target as _context_target,
)
from .concurrency import get_manager as _get_concurrency_manager

try:
    from .lmstudio_watchdog import LMStudioWatchdog as _LMStudioWatchdog
except Exception:  # pragma: no cover - optional, never blocks import
    _LMStudioWatchdog = None

logger = logging.getLogger(__name__)

# Global lock for model warm-up
_warmup_lock = threading.Lock()
_model_warmed = set()
_model_failed = set()  # Cache models that failed to load

# Pre-flight cache: base_url -> (timestamp, frozenset(ids) | None).
# None means "unknown" (endpoint unreachable) — never a reason to skip.
_server_models_cache: dict[str, tuple[float, frozenset | None]] = {}
_SERVER_MODELS_TTL_S = 120.0

# Model loads on LM Studio take 6-60s (large models). The warmup read budget
# must cover the load, otherwise our own disconnect aborts the server-side
# startup ("Client disconnected. Stopping generation...") and every retry
# fails the same way. Seen live 2026-09-28: qwen (~6s load) passed with a
# 10s budget while slow loaders never finished in time.
_WARMUP_CONNECT_S = 15
_WARMUP_READ_S = 120


def server_model_ids(base_url: str) -> frozenset | None:
    """Best-effort ids from GET /v1/models. None = unknown, proceed as before.

    Never raises. Cached briefly so per-stage pre-flights cost one request.
    """
    base = (base_url or "").rstrip("/")
    now = time.time()
    hit = _server_models_cache.get(base)
    if hit is not None and (now - hit[0]) < _SERVER_MODELS_TTL_S:
        return hit[1]
    try:
        r = requests.get(f"{base}/models", timeout=(_WARMUP_CONNECT_S, 15))
        if r.status_code == 200:
            data = r.json().get("data") or []
            ids = frozenset(str(d.get("id", "")) for d in data
                             if isinstance(d, dict) and d.get("id"))
            _server_models_cache[base] = (now, ids)
            return ids
    except Exception as exc:
        logger.debug("LM Studio /v1/models unreachable on %s: %s", base, exc)
    _server_models_cache[base] = (now, None)
    return None


def reset_server_models_cache() -> None:
    """Clear the pre-flight cache (tests, server model changes)."""
    _server_models_cache.clear()


# ---------------------------------------------------------------------------
# LM Studio v1 REST API: model management with an explicit context length.
# v0 only lists models; load/unload live under /api/v1 (LM Studio 0.4+).
# ---------------------------------------------------------------------------
_v1_models_cache: dict[str, tuple[float, dict | None]] = {}
_V1_MODELS_TTL_S = 15.0

#: Duplicate-load guard. LM Studio's /api/v1/models can lag behind a load (the
#: model is loading but no instance is reported yet), so the next stage would
#: POST /load a second time for the same model. One load per (base, model) per
#: window is enough; a genuinely unloaded model is only re-loaded after the TTL.
_LOAD_DEDUP_S = 180.0
_last_load: dict[tuple[str, str], tuple[float, int]] = {}


def reset_v1_models_cache() -> None:
    """Clear the v1 model-state cache (tests, after load/unload)."""
    _v1_models_cache.clear()
    _last_load.clear()


def _root_url(base_url: str) -> str:
    """Server root without the /v1 suffix."""
    base = (base_url or "").rstrip("/")
    base = base.removesuffix("/v1")
    return base.rstrip("/")


def v1_models(base_url: str) -> dict | None:
    """Map model key -> v1 entry. None = v1 API unavailable (older server)."""
    base = _root_url(base_url)
    now = time.time()
    hit = _v1_models_cache.get(base)
    if hit is not None and (now - hit[0]) < _V1_MODELS_TTL_S:
        return hit[1]
    try:
        r = requests.get(f"{base}/api/v1/models", timeout=(3, 8))
        if r.status_code == 200:
            models = r.json().get("models") or []
            out = {
                str(m.get("key")): m
                for m in models
                if isinstance(m, dict) and m.get("key")
            }
            _v1_models_cache[base] = (now, out)
            return out
        logger.debug("LM Studio v1 /models returned %s", r.status_code)
    except Exception as exc:
        logger.debug("LM Studio v1 /models unreachable on %s: %s", base, exc)
    _v1_models_cache[base] = (now, None)
    return None


def _unsupported_endpoint(text: str) -> bool:
    """LM Studio answers unknown routes with HTTP 200 + an error payload."""
    return "unexpected endpoint" in str(text or "").lower()


def load_model_v1(
    base_url: str,
    model: str,
    context_length: int,
    *,
    timeout: tuple[int, int] = (5, 600),
) -> dict | None:
    """POST /api/v1/models/load with an explicit context. Never raises."""
    base = _root_url(base_url)
    try:
        r = requests.post(
            f"{base}/api/v1/models/load",
            json={
                "model": model,
                "context_length": int(context_length),
                "echo_load_config": True,
            },
            timeout=timeout,
        )
        if r.status_code == 200 and not _unsupported_endpoint(r.text):
            data = r.json()
            if data.get("instance_id") or data.get("status") == "loaded":
                _v1_models_cache.pop(base, None)
                cfg = data.get("load_config") or {}
                logger.info(
                    "LM Studio loaded %s (context=%s, %.1fs)",
                    model, cfg.get("context_length", context_length),
                    float(data.get("load_time_seconds") or 0.0),
                )
                return data
        logger.warning("LM Studio load %s -> HTTP %s: %s",
                       model, r.status_code, (r.text or "")[:200])
    except Exception as exc:
        logger.warning("LM Studio load %s failed: %s", model, exc)
    return None


def unload_model_v1(
    base_url: str,
    instance_id: str,
    *,
    timeout: tuple[int, int] = (5, 120),
    retries: int = 3,
) -> bool:
    """POST /api/v1/models/unload. Never raises. Retries on connection errors."""
    base = _root_url(base_url)
    for attempt in range(retries):
        try:
            r = requests.post(
                f"{base}/api/v1/models/unload",
                json={"instance_id": instance_id},
                timeout=timeout,
            )
            if r.status_code == 200 and not _unsupported_endpoint(r.text):
                _v1_models_cache.pop(base, None)
                _last_load.pop((base, str(instance_id)), None)
                logger.info("LM Studio unloaded %s", instance_id)
                return True
            if r.status_code == 404 and "not loaded" in (r.text or "").lower():
                _v1_models_cache.pop(base, None)
                _last_load.pop((base, str(instance_id)), None)
                logger.debug("LM Studio unload %s: already unloaded", instance_id)
                return True
            logger.warning("LM Studio unload %s -> HTTP %s: %s",
                           instance_id, r.status_code, (r.text or "")[:200])
            return False

        except Exception as exc:
            if attempt < retries - 1:
                logger.debug("Unload attempt %d failed for %s: %s, retrying...", attempt + 1, instance_id, exc)
                time.sleep(5)
            else:
                logger.warning("LM Studio unload %s failed after %d attempts: %s", instance_id, retries, exc)
    return False

def _other_loaded_instances(entries: dict, keep: str) -> list[str]:
    """Instance ids of LLMs loaded besides ``keep`` (embeddings left alone)."""
    out: list[str] = []
    for key, entry in (entries or {}).items():
        if key == keep or not isinstance(entry, dict):
            continue
        if str(entry.get("type") or "llm") != "llm":
            continue
        for inst in entry.get("loaded_instances") or []:
            if isinstance(inst, dict):
                out.append(str(inst.get("id") or key))
    return out


def is_banned_model(model: str, patterns: list[str] | None) -> bool:
    """True when the model name contains any banned pattern (case-insensitive)."""
    name = str(model or "").strip().lower()
    if not name:
        return False
    for pattern in patterns or []:
        token = str(pattern or "").strip().lower()
        if token and token in name:
            return True
    return False


def evict_disallowed_models(
    base_url: str,
    allowed: set[str] | list[str],
    *,
    banned: list[str] | None = None,
    timeout_s: float = 120.0,
    poll_s: float = 3.0,
) -> dict:
    """Unload every loaded LLM outside ``allowed`` and keep it unloaded.

    LM Studio can reload a model while a request is still queued; a single
    unload then silently loses the race. This loop re-checks after every
    unload and retries until the server is clean or ``timeout_s`` expires.
    Models matching ``banned`` are evicted even when listed in ``allowed``.
    Never raises.
    """
    allowed_norm = {str(a).strip().lower() for a in (allowed or []) if str(a).strip()}
    banned_norm = [str(b).strip().lower() for b in (banned or []) if str(b).strip()]
    evicted: list[str] = []
    started = time.monotonic()

    while True:
        entries = v1_models(base_url)
        if entries is None:
            return {"status": "unavailable", "evicted": evicted, "remaining": []}

        remaining: list[str] = []
        for key, entry in (entries or {}).items():
            if not isinstance(entry, dict):
                continue
            if str(entry.get("type") or "llm") != "llm":
                continue
            instances = entry.get("loaded_instances") or []
            if not instances:
                continue
            key_l = str(key).strip().lower()
            if key_l in allowed_norm and not is_banned_model(key_l, banned_norm):
                continue
            remaining.append(str(key))
            first = instances[0] if isinstance(instances[0], dict) else {}
            uid = str(first.get("id") or key)
            ok = False
            try:
                ok = bool(unload_model_v1(base_url, uid))
            except Exception:
                ok = False
            if not ok:
                try:
                    ok = bool(_unload_via_api(base_url, key))
                except Exception:
                    ok = False
            if ok:
                evicted.append(str(key))
                logger.info("LM Studio evicted disallowed model %s (instance %s)", key, uid)
            else:
                logger.warning("LM Studio could not evict disallowed model %s yet", key)

        if not remaining:
            return {"status": "clean", "evicted": evicted, "remaining": []}

        elapsed = time.monotonic() - started
        if elapsed >= float(timeout_s):
            return {"status": "timeout", "evicted": evicted, "remaining": remaining}
        time.sleep(min(max(float(poll_s), 0.0), max(0.0, float(timeout_s) - elapsed)))


def ensure_model_context(
    base_url: str,
    model: str,
    context_length: int,
    *,
    exclusive: bool = False,
) -> dict:
    """Ensure ``model`` is loaded at (approximately) ``context_length``.

    Reloads when the loaded context is too small or grossly oversized
    (e.g. the server's 262144 default). ``exclusive=True`` unloads other LLM
    instances first, so a 9B and a 26B never occupy VRAM together (the
    Ollama-style single-model policy). Never raises.
    """
    target = int(context_length)
    entries = v1_models(base_url)
    if entries is None:
        return {"status": "v1_unavailable", "context_length": target}
    entry = entries.get(model)
    if entry is None:
        return {"status": "not_served", "context_length": target}
    dedup_key = (_root_url(base_url), model)
    max_ctx = int(entry.get("max_context_length") or 0)
    if max_ctx > 0:
        # If the prompt requires more context than the model can provide,
        # don't try to load with a clamped context — it will fail at inference.
        # Return a distinct status so the caller can fall back to the next provider.
        if target > max_ctx:
            logger.warning(
                "LM Studio model %s cannot fit prompt: target=%d exceeds max_context=%d — skipping",
                model, target, max_ctx,
            )
            return {"status": "context_too_small", "context_length": max_ctx}
        target = min(target, max_ctx)
    instances = entry.get("loaded_instances") or []
    if instances:
        inst = instances[0] if isinstance(instances[0], dict) else {}
        current = int((inst.get("config") or {}).get("context_length") or 0)
        if _context_is_sufficient(current, target):
            return {"status": "already_loaded", "context_length": current}
        unload_model_v1(base_url, str(inst.get("id") or model))
        _last_load.pop(dedup_key, None)
    else:
        # The load we issued a moment ago may not be visible in the listing yet.
        # Do not POST /load a second time for the same model within the window.
        previous = _last_load.get(dedup_key)
        if previous is not None:
            age = time.monotonic() - previous[0]
            if age < _LOAD_DEDUP_S and _context_is_sufficient(previous[1], target):
                logger.info(
                    "LM Studio: %s load already requested %.0fs ago; not loading twice",
                    model, age,
                )
                return {"status": "load_pending", "context_length": previous[1]}
    if exclusive:
        for instance_id in _other_loaded_instances(entries, keep=model):
            unload_model_v1(base_url, instance_id)
    loaded = load_model_v1(base_url, model, target)
    if loaded:
        _last_load[dedup_key] = (time.monotonic(), target)
        return {"status": "loaded", "context_length": target}
    return {"status": "load_failed", "context_length": target}


class LMStudioProvider(BaseLLMProvider):
    """LM Studio provider using the configured local endpoint (OpenAI-compatible)."""

    def __init__(
        self,
        base_url: str = "http://127.0.0.1:1234/v1",
        model: str = "oda-fin-rl-8b",
        max_context_tokens: int = 32000,
        max_output_tokens: int = 8192,
        timeout_seconds: int = 7200,  # 2 hours for long model loading/generation
        reasoning_effort: str = "",
        auto_load: bool = True,
        exclusive_load: bool = True,
        max_concurrent_models: int = 1,
        banned_models: list[str] | None = None,
        evict_timeout_s: float | None = None,
        watchdog_priority: bool | None = None,
        watchdog_timeout_s: float | None = None,
        watchdog_poll_s: float | None = None,
    ) -> None:
        self.base_url = base_url.rstrip("/")
        self.model = model
        self.max_context_tokens = max_context_tokens
        self.max_output_tokens = max_output_tokens
        self.timeout_seconds = timeout_seconds
        # Opt-in: Qwen3.5-family models default to thinking mode on LM Studio
        # (all tokens in reasoning_content, empty content -> rejected). Sending
        # reasoning_effort="none" makes them answer directly. "" = don't send,
        # so non-thinking models keep the previous payload.
        self.reasoning_effort = str(reasoning_effort or "")
        # Load the model ourselves with a minimal context (LM Studio otherwise
        # keeps it at the model maximum, e.g. 262144 -> KV cache spill).
        self.auto_load = bool(auto_load)
        # Single-model policy: unload the previous LLM before loading this one
        # (same behaviour Ollama gives for free).
        self.exclusive_load = bool(exclusive_load)
        self.max_concurrent_models = max(1, int(max_concurrent_models or 1))
        if banned_models is None:
            raw = os.getenv("LM_STUDIO_BANNED_MODELS", "27b")
            banned_models = [p.strip() for p in raw.split(",") if p.strip()]
        self.banned_models = list(banned_models)
        if evict_timeout_s is None:
            try:
                evict_timeout_s = float(os.getenv("LM_STUDIO_EVICT_TIMEOUT_S", "120"))
            except (TypeError, ValueError):
                evict_timeout_s = 120.0
        self.evict_timeout_s = max(0.0, float(evict_timeout_s))
        # Watchdog: cooperative vs priority handling of foreign models.
        if watchdog_priority is None:
            watchdog_priority = str(os.getenv("LM_STUDIO_TASK_PRIORITY", "1")).strip().lower() in ("1", "true", "yes", "on")
        self.watchdog_priority = bool(watchdog_priority)
        try:
            self.watchdog_timeout_s = max(60.0, float(watchdog_timeout_s if watchdog_timeout_s is not None else os.getenv("LM_STUDIO_WATCHDOG_TIMEOUT_S", "3600")))
        except (TypeError, ValueError):
            self.watchdog_timeout_s = 3600.0
        try:
            self.watchdog_poll_s = max(2.0, float(watchdog_poll_s if watchdog_poll_s is not None else os.getenv("LM_STUDIO_WATCHDOG_POLL_S", "15")))
        except (TypeError, ValueError):
            self.watchdog_poll_s = 15.0
        self._watchdog = None
        if _LMStudioWatchdog is not None:
            self._watchdog = _LMStudioWatchdog(
                self.base_url, self.model,
                priority=self.watchdog_priority,
                timeout_s=self.watchdog_timeout_s,
                poll_s=self.watchdog_poll_s,
                banned=self.banned_models,
                evict_timeout_s=self.evict_timeout_s,
            )
        self._connect_timeout = 60  # seconds to establish connection
        self._read_timeout = 7200    # seconds to read response (model generation) - 2 hours

    @property
    def name(self) -> str:
        return "LM Studio"

    def _ensure_context(self, model: str, prompt_tokens: int, output_tokens: int) -> str:
        """Load the model at a context sized for this call. Never raises.

        Returns the load status (``loaded``, ``already_loaded``,
        ``load_pending``, ...) so the warmup can tell whether the model is
        already on its way and must not be loaded a second time.
        """
        if not self.auto_load:
            return ""
        try:
            target = _context_target(prompt_tokens, output_tokens, self.max_context_tokens)

            # Check capacity before loading. If at capacity, wait and poll.
            # Configure the process-wide concurrency manager before loading.
            _get_concurrency_manager(
                max_concurrent=self.max_concurrent_models,
                poll_interval=120,
                acquire_timeout=3600,
            )
            entries = v1_models(self.base_url)
            # Count how many OTHER LLM models are loaded (not the one we want)
            model_entry = (entries or {}).get(model)
            model_loaded = bool(model_entry and model_entry.get("loaded_instances"))
            other_llm_count = sum(
                1 for key, e in (entries or {}).items()
                if key != model and isinstance(e, dict) and str(e.get("type") or "llm") == "llm"
                and e.get("loaded_instances")
            )

            # Single-model policy: unload the other model instead of waiting.
            exclusive = self.exclusive_load and self.max_concurrent_models <= 1
            # Wait for capacity only when we are allowed to share the server.
            if not model_loaded and other_llm_count >= self.max_concurrent_models and not exclusive:
                deadline = time.monotonic() + 3600  # 1 hour
                while other_llm_count >= self.max_concurrent_models and time.monotonic() < deadline:
                    logger.info(
                        "LM Studio at capacity (%d/%d other models loaded). Waiting for %s to become available...",
                        other_llm_count, self.max_concurrent_models, model,
                    )
                    time.sleep(120)  # poll every 2 minutes
                    entries = v1_models(self.base_url)
                    other_llm_count = sum(
                        1 for key, e in (entries or {}).items()
                        if key != model and isinstance(e, dict) and str(e.get("type") or "llm") == "llm"
                        and e.get("loaded_instances")
                    )

                if other_llm_count >= self.max_concurrent_models:
                    raise RuntimeError(
                        f"timed out waiting for model slot ({other_llm_count}/{self.max_concurrent_models} loaded)"
                    )

            logger.info(
                "LM Studio dynamic context: model=%s prompt~%d out=%d target=%d (cap=%d, other_loaded=%d/%d)",
                model, prompt_tokens, output_tokens, target, self.max_context_tokens,
                other_llm_count, self.max_concurrent_models,
            )

            result = ensure_model_context(
                self.base_url, model, target, exclusive=exclusive,
            )
            if result.get("status") == "context_too_small":
                raise RuntimeError(
                    f"prompt ({target} tokens) exceeds model max context "
                    f"({result.get('context_length', 0)}) — falling back"
                )
            return str(result.get("status") or "")
        except RuntimeError:
            raise
        except Exception as exc:
            logger.debug("LM Studio context ensure skipped for %s: %s", model, exc)
            return ""

    def _warmup_model(self, model: str, prompt_tokens: int = 0, output_tokens: int = 0) -> None:
        """Ensure the model is loaded at a sane context, then warm it up."""
        key = (self.base_url, model)
        if key in _model_failed:
            raise RuntimeError(f"Model '{model}' previously failed to load")
        if is_banned_model(model, self.banned_models):
            raise RuntimeError(
                f"Model '{model}' is on the banned list ({self.banned_models}); refusing to load")
        # Context check runs on every call: a later stage may need more room.
        # v1 model state is cached briefly, so this is one cheap GET per TTL.
        # Hold the global warmup lock for the entire context-check + warmup so
        # two provider instances cannot load two different models at once
        # (exclusive_load policy requires serialised load/unload).
        with _warmup_lock:
            if key in _model_warmed:
                return
            if key in _model_failed:
                raise RuntimeError(f"Model '{model}' previously failed to load")
            # Context check runs inside the lock so exclusive unloading of other
            # models is not racy.
            # Watchdog (cooperative mode): if a third party has loaded a model,
            # pause, release ours, and wait for it to finish. On timeout, raise
            # so the provider chain falls back to the cloud API.
            if self._watchdog is not None and not self.watchdog_priority:
                foreign = self._watchdog.foreign_loaded()
                if foreign:
                    logger.info(
                        "watchdog (non-priority): foreign model(s) %s detected; "
                        "releasing %s and waiting", foreign, model,
                    )
                    try:
                        self.unload_model(model)
                    except Exception:
                        pass
                    if not self._watchdog.wait_for_foreign_clear():
                        raise RuntimeError(
                            "watchdog timeout: foreign model still loaded after "
                            f"{self.watchdog_timeout_s:.0f}s; falling back to API"
                        )
            load_status = self._ensure_context(model, prompt_tokens, output_tokens)
            if self.exclusive_load and self.max_concurrent_models <= 1:
                eviction = evict_disallowed_models(
                    self.base_url,
                    allowed={model},
                    banned=self.banned_models,
                    timeout_s=self.evict_timeout_s,
                )
                if eviction["status"] == "timeout":
                    logger.warning(
                        "LM Studio eviction timed out: still loaded %s (kept retrying for %.0fs)",
                        eviction.get("remaining"), self.evict_timeout_s,
                    )
            if key in _model_warmed:
                return
            # Pre-flight: skip models the server does not serve instead of
            # burning a warmup + 30s retry + failed generation on each stage.
            # Transient (NOT cached in _model_failed): the user may load the
            # model into LM Studio mid-run and the next stage retries.
            known = server_model_ids(self.base_url)
            if known is not None and model not in known:
                raise RuntimeError(
                    f"Model '{model}' not served by LM Studio "
                    f"(server has: {sorted(known) or 'none'})")
            logger.info("Warming up model %s on %s...", model, self.base_url)
            _BUSY_MARKERS = (
                "already loaded",
                "already loaded",
                "model is currently loaded",
                "model is currently in use",
                "currently in use",
                "currently in use",
                "is busy",
                "model is busy",
                "server is busy",
            )
            _MAX_WARMUP_RETRIES = 3
            _WARMUP_RETRY_DELAY_S = 5.0

            for attempt in range(_MAX_WARMUP_RETRIES):
                try:
                    payload = {
                        "model": model,
                        "messages": [{"role": "user", "content": "Hi"}],
                        "max_tokens": 5,
                        "temperature": 0.1,
                        "stream": False,
                    }
                    r = requests.post(
                        f"{self.base_url}/chat/completions",
                        json=payload,
                        timeout=(_WARMUP_CONNECT_S, _WARMUP_READ_S),
                    )
                    if r.status_code == 200:
                        _model_warmed.add(key)
                        logger.info("Model %s warmed up successfully", model)
                        return
                    elif r.status_code == 400 and "Failed to load model" in r.text:
                        # Model cannot be loaded - fail fast so fallback can trigger
                        _model_failed.add(key)
                        error_msg = f"Model '{model}' failed to load: {r.text[:500]}"
                        logger.error(error_msg)
                        raise RuntimeError(error_msg)
                    elif r.status_code in (400, 503) and any(m in (r.text or "").lower() for m in _BUSY_MARKERS):
                        # Model busy / already loaded / server busy.
                        # If our own load already went through, the busy answer
                        # means it is loaded: do not retry the load.
                        if load_status in ("loaded", "already_loaded", "load_pending"):
                            _model_warmed.add(key)
                            logger.info(
                                "Model %s is loaded (warmup answered busy); continuing",
                                model,
                            )
                            return
                        if attempt < _MAX_WARMUP_RETRIES - 1:
                            logger.warning(
                                "Model %s busy (%s), waiting %.1fs before retry (%d/%d)",
                                model, r.text[:200], _WARMUP_RETRY_DELAY_S, attempt + 1, _MAX_WARMUP_RETRIES
                            )
                            time.sleep(_WARMUP_RETRY_DELAY_S)
                            continue
                        # Last attempt exhausted — treat as transient, don't cache
                        logger.warning(
                            "Model %s busy after %d retries, treating as transient",
                            model, _MAX_WARMUP_RETRIES
                        )
                    else:
                        # Transient (cold load, 5xx, ...): do NOT cache — the model
                        # may become ready by the next stage. Only the definitive
                        # 400 "Failed to load model" above is cached permanently.
                        logger.warning("Model warmup returned %s: %s", r.status_code, r.text[:200])
                    if load_status in ("loaded", "already_loaded", "load_pending"):
                        _model_warmed.add(key)
                    return
                except RuntimeError:
                    raise
                except Exception as e:
                    # Timeouts / connection errors while the model is (cold) loading
                    # must not poison the model for the whole run — next stage
                    # retries the warmup instead of falling back immediately.
                    logger.warning("Model warmup failed (transient, will retry): %s", e)
                    if load_status in ("loaded", "already_loaded", "load_pending"):
                        # Our load already succeeded; the warmup read timed out
                        # because the model was still starting. Do not load again.
                        _model_warmed.add(key)
                        return

    def _server_root(self) -> str:
        """Server root without the /v1 suffix (for management endpoints)."""
        root = self.base_url.rstrip("/")
        root = root.removesuffix("/v1")
        return root.rstrip("/")

    def unload_model(self, model: str) -> bool:
        """Best-effort unload of one model to free VRAM. Never raises.

        Tries known LM Studio management endpoint variants; servers without
        unload support just log a warning (use the app's auto-evict setting
        as the reliable path there). Also clears local warmup caches.
        """
        key = (self.base_url, model)
        _model_warmed.discard(key)
        _model_failed.discard(key)
        return _unload_via_api(self.base_url, model)

    def generate(self, prompt: str, *, stage: str, context: dict | None = None) -> str:
        # Track this as a local AI attempt (parity with Ollama/llama.cpp, so
        # LOCALS runs do not report local_ai_requests_sent=0 in the manifest).
        try:
            from investment_engine.providers.telemetry import (
                track_local_ai_attempt as _track_local_ai,
            )
            _track_local_ai(blocked=False)
        except Exception:
            pass
        requested_output_tokens = (context or {}).get("max_output_tokens", self.max_output_tokens)
        requested_model = str((context or {}).get("model", self.model))
        # Thinking models (30B) need room past the 5min default read budget.
        try:
            read_timeout = int((context or {}).get("read_timeout_s", 300) or 300)
        except (TypeError, ValueError):
            read_timeout = 300
        
        # Completion budget (max_tokens) covers thinking/reasoning tokens too,
        # so it doubles as the context reserve. Computed before warmup because
        # the load context must include it.
        preset = preset_for(stage)
        sampling = merge_sampling(preset, context)
        max_tokens = min(int(requested_output_tokens), self.max_output_tokens)
        floor = int(preset.get("min_tokens_floor", 0) or 0)
        if floor > max_tokens:
            # Reasoning trace needs budget or the answer comes back empty.
            max_tokens = min(floor, self.max_output_tokens)

        # Warm up the model on first use. A pre-flight/warmup RuntimeError
        # becomes a chain-visible error string (not an exception) so the
        # caller falls through to the next link instead of failing the stage.
        try:
            # Conservative estimate: JSON/number-heavy prompts tokenize near
            # 1.8-2 chars/token, not 4. Under-sizing forces a 400 + reload,
            # so we deliberately over-estimate here.
            self._warmup_model(
                requested_model,
                prompt_tokens=max(1, len(prompt or "") // 2) + 32,  # +system/chat wrapper
                output_tokens=max_tokens,
            )
        except RuntimeError as exc:
            return f"[{stage}] LM Studio model '{requested_model}' unavailable: {exc}."

        payload = {
            "model": requested_model,
            "messages": [
                {"role": "system", "content": f"You are the {stage} stage of the investment engine."},
                {"role": "user", "content": prompt},
            ],
            "temperature": sampling["temperature"],
            "top_p": sampling["top_p"],
            "top_k": sampling["top_k"],
            "repeat_penalty": sampling["repeat_penalty"],
            "max_tokens": max_tokens,
            "stream": False,
        }
        if self.reasoning_effort:
            payload["reasoning_effort"] = self.reasoning_effort

        try:
            logger.info("LM Studio request: stage=%s model=%s", stage, requested_model)
            response = requests.post(
                f"{self.base_url}/chat/completions",
                json=payload,
                timeout=(30, read_timeout),  # 30s connect, stage read budget
            )
            if response.status_code == 400:
                body = response.text or ""
                # Case 1: the server reports the real token count exceeded the
                # loaded window. Parse it, reload bigger, retry once.
                import re as _re
                m = _re.search(
                    r"request \((\d+) tokens\) exceeds the available context size \((\d+) tokens\)",
                    body,
                )
                _ctx_err = "context size has been exceeded" in body.lower()
                if m or _ctx_err:
                    if m:
                        needed = int(m.group(1))
                        target = _context_target(needed, max_tokens, self.max_context_tokens)
                    else:
                        needed = 0
                        target = self.max_context_tokens
                    logger.warning(
                        "LM Studio context too small at stage=%s: need %s tokens, "
                        "reloading %s at %d", stage, needed or "unknown", requested_model, target)
                    try:
                        ensure_model_context(
                            self.base_url, requested_model, target,
                            exclusive=self.exclusive_load and self.max_concurrent_models <= 1)
                    except Exception:
                        pass
                    response = requests.post(
                        f"{self.base_url}/chat/completions",
                        json=payload,
                        timeout=(30, read_timeout),
                    )
                else:
                    # Case 2: model is likely (cold) loading after a switch —
                    # the server answers 400 instead of queueing.
                    logger.warning(
                        "LM Studio 400 at stage=%s (likely model loading), "
                        "waiting 30s and retrying once: %s",
                        stage, body[:200])
                    time.sleep(30)
                    try:
                        self._warmup_model(requested_model)
                    except Exception:
                        pass
                    response = requests.post(
                        f"{self.base_url}/chat/completions",
                        json=payload,
                        timeout=(30, read_timeout),
                    )
            logger.info("LM Studio response: stage=%s status=%s", stage, response.status_code)
            response.raise_for_status()
            data = response.json()
            choices = data.get("choices") or []
            if not choices:
                return f"[{stage}] LM Studio returned no choices."
            message = choices[0].get("message", {})
            # NOTE: reasoning_content is chain-of-thought, NEVER report content.
            # Observed 2026-09-28: qwen fills the whole budget with reasoning
            # and returns content="" — dumping that into reports produced
            # thinking-process briefs. Empty content is an error so the chain
            # falls back instead of publishing the model's inner monologue.
            content = message.get("content") or ""
            content = str(content or "").strip()
            # Strip <answer> tags if present (some models wrap JSON in <answer> tags)
            if content.startswith("<answer>") and content.endswith("</answer>"):
                content = content[8:-9].strip()
            # Strip markdown code fences if present (some models wrap JSON in ```json ... ```)
            if content.startswith("```"):
                lines = content.split('\n')
                if lines[0].startswith("```"):
                    lines = lines[1:]
                if lines and lines[-1].startswith("```"):
                    lines = lines[:-1]
                content = '\n'.join(lines).strip()
            return content.strip() or f"[{stage}] LM Studio returned an empty response."
        except requests.exceptions.HTTPError:
            logger.exception("LM Studio generation failed at stage=%s", stage)
            raise
        except Exception:  # pragma: no cover - defensive fallback
            logger.exception("LM Studio generation failed at stage=%s", stage)
            raise


def _unload_via_api(base_url: str, model: str) -> bool:
    """Try known unload endpoint variants. Never raises. Returns True on success."""
    base = (base_url or "").rstrip("/")
    root = _root_url(base)
    # v1 is the supported route (LM Studio 0.4+); the rest are legacy fallbacks
    # for older servers that may still expose one of them.
    if unload_model_v1(base_url, model):
        return True
    candidates = [
        ("POST", f"{root}/api/v0/models/unload", {"model": model}),
        ("POST", f"{base}/models/unload", {"model": model}),
        ("DELETE", f"{base}/models/{model}", None),
    ]
    for method, url, payload in candidates:
        try:
            if method == "DELETE":
                r = requests.delete(url, timeout=(5, 15))
            else:
                r = requests.post(url, json=payload, timeout=(5, 15))
            body = (r.text or "")[:200]
            if r.status_code == 200 and not _unsupported_endpoint(body):
                logger.info("Unloaded model %s via %s %s", model, method, url)
                return True
            logger.debug("Unload variant %s %s unsupported: %s %s",
                         method, url, r.status_code, body)
        except Exception as e:
            logger.debug("Unload variant %s %s failed: %s", method, url, e)
    logger.warning(
        "Model %s NOT unloaded: server has no unload API. "
        "Enable auto-evict in LM Studio app settings to free VRAM.", model)
    return False


def unload_lmstudio_models(base_url: str, models: list[str]) -> dict[str, bool]:
    """Best-effort unload of several models. Never raises. Returns {model: ok}.

    Also discovers and unloads any additional models that are currently
    loaded on the server (not just the ones in the config list).

    The ``lms`` CLI is only used when the REST API cannot be reached at all.
    If the API answers but refuses to unload a specific model, that is reported
    as ``False`` instead of being papered over by the CLI.
    """
    # Track unload attempts as local AI activity
    try:
        from investment_engine.providers.telemetry import (
            track_local_ai_attempt as _track_local_ai,
        )
        for _ in dict.fromkeys(models):
            _track_local_ai(blocked=False)
    except Exception:
        pass

    # Discover all currently loaded LLM models on the server
    entries: dict[str, Any] = {}
    try:
        entries = v1_models(base_url) or {}
    except Exception:
        entries = {}
    api_available = bool(entries)

    requested = list(dict.fromkeys(models or []))
    discovered: set[str] = set()
    for key, entry in entries.items():
        if not isinstance(entry, dict):
            continue
        if str(entry.get("type") or "llm") != "llm":
            continue
        if entry.get("loaded_instances"):
            discovered.add(key)
    # Deterministic order: configured models first, then discovered ones sorted.
    # A set's iteration order changes with the hash seed, which would make the
    # unload sequence (and its logs) differ between runs.
    all_models = requested + [m for m in sorted(discovered) if m not in requested]

    out: dict[str, bool] = {}
    for model in dict.fromkeys(all_models):  # dedupe, keep order
        if api_available:
            try:
                out[model] = bool(_unload_via_api(base_url, model))
            except Exception:
                out[model] = False
            continue

        # API unreachable: fall back to the `lms` CLI.
        try:
            import subprocess
            res = subprocess.run(
                ["lms", "unload", model],
                capture_output=True, text=True, timeout=30,
            )
            out[model] = res.returncode == 0
            if out[model]:
                logger.info("Unloaded %s via lms CLI", model)
        except Exception:
            out[model] = False
    return out