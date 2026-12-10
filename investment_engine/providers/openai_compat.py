"""Generic OpenAI-compatible cloud provider.

One implementation for any service that speaks ``POST /chat/completions`` with
a bearer key: Groq, OmniRoute and similar. The display name is what appears in
chain logs and telemetry; the key is never logged.
"""

from __future__ import annotations

import os

import requests

from .base import BaseLLMProvider


class OpenAICompatProvider(BaseLLMProvider):
    """Chat-completions client for OpenAI-compatible endpoints."""

    #: True for loopback servers (kept in the chain even without a key).
    local = False

    def __init__(
        self,
        display_name: str,
        *,
        api_key: str | None = None,
        model: str,
        base_url: str,
        max_output_tokens: int = 8192,
        temperature: float = 0.15,
        timeout: tuple[float, float] = (10, 120),
        extra_headers: dict[str, str] | None = None,
    ) -> None:
        self._name = str(display_name)
        self.api_key = api_key or ""
        self.model = model
        self.base_url = base_url.rstrip("/")
        self.max_output_tokens = int(max_output_tokens)
        self.temperature = float(temperature)
        self.timeout = timeout
        self.extra_headers = dict(extra_headers or {})

    @property
    def name(self) -> str:
        return self._name

    def generate(self, prompt: str, *, stage: str, context: dict | None = None) -> str:
        if not self.api_key:
            return f"[{stage}] {self._name} provider is not configured."

        model = (context or {}).get("model", self.model) if context else self.model
        payload = {
            "model": model,
            "messages": [
                {"role": "system", "content": f"You are the {stage} stage of the investment engine."},
                {"role": "user", "content": prompt},
            ],
            "temperature": self.temperature,
            "max_tokens": min(self.max_output_tokens, 8192),
        }
        headers = {
            "Authorization": f"Bearer {self.api_key}",
            "Content-Type": "application/json",
            **self.extra_headers,
        }
        try:
            response = requests.post(
                f"{self.base_url}/chat/completions",
                json=payload,
                headers=headers,
                timeout=self.timeout,
            )
            response.raise_for_status()
            data = response.json()
            choices = data.get("choices") or []
            if not choices:
                return f"[{stage}] {self._name} returned no choices."
            content = (choices[0].get("message") or {}).get("content", "")
            text = str(content).strip()
            return text or f"[{stage}] {self._name} returned empty response."
        except requests.exceptions.HTTPError as exc:
            status = exc.response.status_code if exc.response is not None else ""
            body = exc.response.text[:300] if exc.response is not None else str(exc)
            raise RuntimeError(f"{self._name} HTTP {status}: {body}") from exc
        except Exception as exc:
            raise RuntimeError(f"{self._name} error: {type(exc).__name__}") from exc


def from_env(
    display_name: str,
    *,
    key_env: str,
    model_env: str,
    base_env: str,
    default_model: str,
    default_base: str,
    max_output_tokens: int = 8192,
) -> OpenAICompatProvider:
    """Build from environment variables (values never logged)."""
    return OpenAICompatProvider(
        display_name,
        api_key=os.getenv(key_env, ""),
        model=os.getenv(model_env, default_model) or default_model,
        base_url=os.getenv(base_env, default_base) or default_base,
        max_output_tokens=max_output_tokens,
    )
