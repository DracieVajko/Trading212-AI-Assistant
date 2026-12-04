"""Tests for the advisory filing LLM agent and daily-run wiring (offline)."""

from __future__ import annotations

from pathlib import Path

import pytest

from investment_engine.research import filing_agent, filing_prompts


class _FakeProvider:
    def generate(self, prompt, *, stage, context=None):
        return f"answer for {stage}"


def test_run_filing_agent_ok(monkeypatch) -> None:
    monkeypatch.setattr(
        "investment_engine.providers.generation.generate_with_fallback",
        lambda provider, prompt, settings, tokens=700, stage="filing": "ok answer",
    )
    result = {
        "ticker": "TSLA", "cik": "1", "prompt_ids": ["1", "2"],
        "prompts": [filing_prompts.build_prompt("1", "TSLA"),
                    filing_prompts.build_prompt("2", "TSLA")],
        "evidence": {"revenue": ["revenue 10%"]},
    }
    out = filing_agent.run_filing_agent(result, _FakeProvider())
    assert len(out["answers"]) == 2
    assert all(a["status"] == "OK" for a in out["answers"])
    assert "TSLA" in filing_agent.render_markdown(out)


def test_run_filing_agent_fail_open(monkeypatch) -> None:
    calls = {"n": 0}

    def fake(provider, prompt, settings, tokens=700, stage="filing"):
        calls["n"] += 1
        if calls["n"] == 1:
            raise RuntimeError("provider down")
        return "second ok"

    monkeypatch.setattr(
        "investment_engine.providers.generation.generate_with_fallback", fake
    )
    result = {
        "ticker": "TSLA", "prompt_ids": ["1", "2"],
        "prompts": ["p1", "p2"], "evidence": {},
    }
    out = filing_agent.run_filing_agent(result, _FakeProvider())
    assert out["answers"][0]["status"] == "UNAVAILABLE"
    assert out["answers"][1]["status"] == "OK"
    assert out["unavailable"]


def test_maybe_run_filing_analysis_disabled(monkeypatch, tmp_path) -> None:
    import portfolio_ai_assistant as cli

    monkeypatch.delenv("FILING_ANALYSIS_ENABLED", raising=False)
    monkeypatch.setattr(cli, "ROOT", tmp_path)
    result = {"portfolio_rows": [{"display_symbol": "AAPL", "value_eur": 100}]}
    cli._maybe_run_filing_analysis(result, object(), "run1")
    assert "filing_analysis_reports" not in result


def test_maybe_run_filing_analysis_enabled(monkeypatch, tmp_path) -> None:
    import portfolio_ai_assistant as cli

    monkeypatch.setenv("FILING_ANALYSIS_ENABLED", "1")
    monkeypatch.setenv("FILING_ANALYSIS_MAX_TICKERS", "1")
    monkeypatch.setattr(cli, "ROOT", tmp_path)

    class _Factory:
        @staticmethod
        def create(settings):
            return object()

    monkeypatch.setattr(
        "investment_engine.providers.factory.ProviderFactory", _Factory
    )
    monkeypatch.setattr(
        "investment_engine.research.filings.analyze_filing",
        lambda ticker, n=2: {"ticker": ticker, "prompt_ids": ["1"], "prompts": ["p"], "evidence": {}},
    )
    monkeypatch.setattr(
        "investment_engine.research.filing_agent.run_filing_agent",
        lambda fr, provider, settings, prompt_ids=None: {
            "ticker": fr["ticker"], "answers": [{"prompt_id": "1", "title": "t", "status": "OK", "answer": "a"}],
            "unavailable": [], "disclaimer": "advisory",
        },
    )
    result = {"portfolio_rows": [{"display_symbol": "AAPL", "value_eur": 100}]}
    cli._maybe_run_filing_analysis(result, object(), "run1")
    assert result["filing_analysis_reports"][0]["ticker"] == "AAPL"
    assert (tmp_path / "reports" / "filing_analysis_run1_AAPL.md").is_file()
