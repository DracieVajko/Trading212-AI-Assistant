"""SEC EDGAR 10-Q/10-K fetch and deterministic evidence extraction.

Advisory research only. No price targets, no broker action. The LLM prompts
live in ``filing_prompts.py``; this module supplies the evidence and never
invents a number. Network is mocked in tests.
"""

from __future__ import annotations

import html
import json
import re
import time
from pathlib import Path
from typing import Any

from investment_engine.research import filing_prompts
from investment_engine.research.capex_backlog import extract_capex_backlog

ROOT = Path(__file__).resolve().parents[2]
_CACHE = ROOT / "data" / "cache" / "sec_filings"
SEC_SLEEP = 0.2
TICKERS_URL = "https://www.sec.gov/files/company_tickers.json"


def _user_agent() -> str:
    """SEC requires a declared User-Agent with a real contact address."""
    import os

    ua = str(os.getenv("SEC_USER_AGENT", "") or "").strip()
    if not ua or "change-me" in ua.lower() or "your@email" in ua.lower():
        raise ValueError(
            "Set SEC_USER_AGENT to 'Your Name you@your-domain.tld' "
            "(SEC requires a declared contact User-Agent)"
        )
    return ua


def _get(url: str) -> Any:
    import requests

    response = requests.get(
        url, headers={"User-Agent": _user_agent(), "Accept-Encoding": "gzip, deflate"},
        timeout=30,
    )
    response.raise_for_status()
    time.sleep(SEC_SLEEP)
    return response


def _cached(name: str, loader) -> Any:
    _CACHE.mkdir(parents=True, exist_ok=True)
    path = _CACHE / name
    if path.exists():
        try:
            return json.loads(path.read_text(encoding="utf-8"))
        except (json.JSONDecodeError, OSError):
            pass
    data = loader()
    try:
        path.write_text(json.dumps(data, ensure_ascii=False), encoding="utf-8")
    except OSError:
        pass
    return data


def ticker_to_cik(ticker: str) -> str:
    mapping = _cached("company_tickers.json", lambda: _get(TICKERS_URL).json())
    target = str(ticker or "").strip().upper()
    for entry in mapping.values():
        if str(entry.get("ticker", "")).strip().upper() == target:
            return str(int(entry["cik_str"]))
    raise ValueError(f"ticker not found in SEC company list: {target}")


def list_filings(cik: str, form: str = "10-Q", n: int = 2) -> list[dict[str, Any]]:
    data = _cached(
        f"submissions_{cik}.json",
        lambda: _get(f"https://data.sec.gov/submissions/CIK{int(cik):010d}.json").json(),
    )
    recent = (data.get("filings") or {}).get("recent") or {}
    rows = []
    for name, accession, filed, report in zip(
        recent.get("form", []), recent.get("accessionNumber", []),
        recent.get("filingDate", []), recent.get("reportDate", []),
    ):
        if str(name).upper() == str(form).upper():
            rows.append({"accession": accession, "filing_date": filed, "report_date": report})
    return rows[:max(1, int(n))]


def fetch_filing_text(cik: str, accession: str) -> str:
    base = f"https://www.sec.gov/Archives/edgar/data/{int(cik)}/{str(accession).replace('-', '')}/"
    index = _get(base + "index.json").json()
    items = ((index.get("directory") or {}).get("item") or [])
    docs = [
        str(item.get("name", "")) for item in items
        if str(item.get("name", "")).lower().endswith((".htm", ".html"))
    ]
    if not docs:
        raise RuntimeError(f"no HTML filing document at {base}")
    docs.sort()
    raw = _get(base + docs[0]).text
    text = re.sub(r"(?is)<(script|style).*?</\1>", " ", raw)
    text = re.sub(r"(?s)<[^>]+>", " ", text)
    return re.sub(r"\s+", " ", html.unescape(text)).strip()


def _snippets(text: str, terms: tuple[str, ...], limit: int = 3, width: int = 400) -> list[str]:
    out: list[str] = []
    lowered = text.lower()
    for term in terms:
        start = lowered.find(term.lower())
        if start < 0:
            continue
        out.append(text[max(0, start - 80): start + width])
        if len(out) >= limit:
            break
    return out


def extract_evidence(text: str) -> dict[str, Any]:
    """Deterministic snippets; LLM may interpret, never invent."""
    evidence: dict[str, Any] = {
        "revenue": _snippets(text, ("revenue by", "disaggregation of revenue", "net sales")),
        "guidance": _snippets(text, ("outlook", "guidance", "capital expenditures")),
        "risk_factors": _snippets(text, ("item 1a", "risk factors")),
        "cash_flow": _snippets(text, ("cash from operations", "operating activities", "capital expenditures")),
        "customer_concentration": _snippets(text, ("one customer", "customer accounted", "10% of")),
    }
    evidence["capex"] = extract_capex_backlog(text)
    return evidence


def analyze_filing(ticker: str, form: str = "10-Q", n: int = 2, max_chars: int = 8000) -> dict[str, Any]:
    cik = ticker_to_cik(ticker)
    filings = list_filings(cik, form=form, n=n)
    if not filings:
        return {"ticker": str(ticker).upper(), "cik": cik, "filings": [], "prompts": [], "evidence": {}}
    texts = [fetch_filing_text(cik, item["accession"]) for item in filings]
    evidence = extract_evidence(" ".join(texts))
    return {
        "ticker": str(ticker).upper(),
        "cik": cik,
        "filings": filings,
        "prompt_ids": [p["id"] for p in filing_prompts.PROMPTS],
        "prompts": [filing_prompts.build_prompt(p["id"], str(ticker).upper()) for p in filing_prompts.PROMPTS],
        "evidence": evidence,
        "filing_text_chars": sum(len(t) for t in texts),
        "context_truncated": sum(len(t) for t in texts) > max_chars,
    }


def render_markdown(result: dict[str, Any]) -> str:
    lines = [
        f"# Filing analysis — {result.get('ticker', '?')}",
        "",
        f"CIK: {result.get('cik', '?')}",
        "",
        "Advisory research only. No price targets, no orders.",
        "",
    ]
    filings = result.get("filings") or []
    if not filings:
        lines.append(f"No {result.get('form', '10-Q')} filings found.")
        return "\n".join(lines)
    lines.append("## Filings")
    lines.append("")
    for item in filings:
        lines.append(f"- {item.get('filing_date')} (report {item.get('report_date')}) — {item.get('accession')}")
    lines.append("")
    lines.append("## Evidence snippets (deterministic)")
    lines.append("")
    for name, value in (result.get("evidence") or {}).items():
        if isinstance(value, list):
            lines.append(f"### {name}")
            for snippet in value:
                lines.append(f"> {snippet}")
            lines.append("")
        elif isinstance(value, dict):
            lines.append(f"### {name}: {json.dumps(value, ensure_ascii=False)}")
            lines.append("")
    lines.append("## Prompts")
    lines.append("")
    for prompt in (result.get("prompts") or []):
        lines.append(f"- {prompt}")
    return "\n".join(lines)
