"""Tests for advisory filing prompts and EDGAR scaffold (offline)."""

from __future__ import annotations

from pathlib import Path

from investment_engine.research import filing_prompts, filings


def test_prompt_library_has_seven_prompts() -> None:
    assert len(filing_prompts.PROMPTS) == 7
    for item in filing_prompts.PROMPTS:
        assert filing_prompts.EVIDENCE_RULE in item["prompt"]
        assert item["title"] and item["data"]


def test_build_prompt_replaces_company() -> None:
    prompt = filing_prompts.build_prompt("1", "TSLA")
    assert "TSLA" in prompt
    assert "[COMPANY]" not in prompt


def test_unknown_prompt_id() -> None:
    try:
        filing_prompts.build_prompt("99")
    except ValueError:
        pass
    else:
        raise AssertionError("unknown id must be rejected")


def test_user_agent_requires_contact(monkeypatch) -> None:
    monkeypatch.delenv("SEC_USER_AGENT", raising=False)
    try:
        filings._user_agent()
    except ValueError:
        pass
    else:
        raise AssertionError("missing SEC_USER_AGENT must be rejected")
    monkeypatch.setenv("SEC_USER_AGENT", "Test User test@example.com")
    assert filings._user_agent() == "Test User test@example.com"


def test_extract_evidence_deterministic() -> None:
    text = (
        "Item 1A Risk Factors.Competition may increase. "
        "Revenue by business: automotive 90 percent, energy 10 percent. "
        "One customer accounted for 12% of receivables. "
        "Cash from operations was 1,000 million. Capital expenditures were 200 million."
    )
    ev = filings.extract_evidence(text)
    assert ev["revenue"]
    assert ev["risk_factors"]
    assert ev["customer_concentration"]
    assert ev["capex"]["found"] is True


def test_analyze_filing_mocked_network(tmp_path, monkeypatch) -> None:
    class FakeResponse:
        def __init__(self, data=None, text_value=""):
            self._data = data
            self.text = text_value

        def json(self):
            return self._data

        def raise_for_status(self):
            return None

    def fake_get(url: str):
        if "company_tickers" in url:
            return FakeResponse({"1": {"cik_str": 320193, "ticker": "AAPL", "title": "Apple"}})
        if "submissions" in url:
            return FakeResponse({"filings": {"recent": {
                "form": ["10-Q", "10-Q", "8-K"],
                "accessionNumber": ["0001-26-000001", "0001-26-000002", "0001-26-000003"],
                "filingDate": ["2026-08-01", "2026-05-01", "2026-09-01"],
                "reportDate": ["2026-06-30", "2026-03-31", "2026-09-01"],
            }}})
        if url.endswith("index.json"):
            return FakeResponse({"directory": {"item": [{"name": "q.htm"}]}})
        return FakeResponse(text_value="<html>Item 1A Risk Factors. One customer 12%.</html>")

    monkeypatch.setattr(filings, "_CACHE", tmp_path / "cache")
    monkeypatch.setattr(filings, "_get", fake_get)
    result = filings.analyze_filing("AAPL")
    assert result["cik"] == "320193"
    assert len(result["filings"]) == 2
    assert len(result["prompts"]) == 7
    assert result["evidence"]["customer_concentration"]
    md = filings.render_markdown(result)
    assert "AAPL" in md and "Prompts" in md


def test_skill_attaches_filing_prompts() -> None:
    from investment_engine.skills.equity_research_analyst import skill

    rows = [{
        "display_symbol": "AAPL", "ticker": "AAPL", "signal": "HOLD",
        "external_mapping_status": "VERIFIED",
    }]
    out = skill.run({
        "portfolio_rows": rows,
        "filing_analysis": {"ticker": "AAPL", "prompts": ["p1", "p2"]},
    })
    assert out["data"]["filing_prompts"] == ["p1", "p2"]
    assert out["data"]["filing_ticker"] == "AAPL"


def test_cli_writes_report(tmp_path, monkeypatch) -> None:
    from scripts import filing_analysis as cli

    fake = {
        "ticker": "TSLA", "cik": "1", "filings": [], "prompts": [],
        "evidence": {}, "prompt_ids": [],
    }
    monkeypatch.setattr(cli.filings, "analyze_filing", lambda *a, **k: fake)
    out = tmp_path / "report.md"
    code = cli.main(["--ticker", "TSLA", "--output", str(out)])
    assert code == 0
    assert out.is_file()
