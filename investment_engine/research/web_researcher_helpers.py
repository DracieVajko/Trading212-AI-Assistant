from __future__ import annotations

import asyncio
import json
import logging
import re
from dataclasses import asdict, dataclass
from datetime import date, datetime, timezone
from pathlib import Path
from typing import Any

logger = logging.getLogger(__name__)


# =============================================================================
# Data Classes
# =============================================================================

@dataclass
class EarningsEvent:
    symbol: str
    company: str
    date: str  # ISO format
    time: str  # "bmo" | "amc" | "unknown"
    eps_estimate: float | None = None
    eps_actual: float | None = None
    revenue_estimate: float | None = None
    revenue_actual: float | None = None
    market_cap: str | None = None
    eps_surprise_pct: str | None = None
    revenue_surprise_pct: str | None = None
    one_day_change_pct: str | None = None
    source: str = ""
    fetched_at: str = ""

    def to_dict(self) -> dict:
        return asdict(self)


@dataclass
class MarketMover:
    symbol: str
    name: str
    price: float
    change_pct: float
    volume: int | None = None
    market_cap: float | None = None
    source: str = ""
    fetched_at: str = ""

    def to_dict(self) -> dict:
        return asdict(self)


@dataclass
class TradingViewSymbolData:
    """Complete data for a single symbol from TradingView."""
    symbol: str
    exchange: str
    price: float | None = None
    change_pct: float | None = None
    key_facts_today: str | None = None
    technicals_rating: str | None = None  # Strong sell, Sell, Neutral, Buy, Strong buy
    analyst_rating: str | None = None     # Strong sell, Sell, Neutral, Buy, Strong buy
    # Financials (4 quadrants)
    financials_performance: dict | None = None
    financials_revenue_to_profit: dict | None = None
    financials_debt_coverage: dict | None = None
    financials_earnings: dict | None = None
    # Market movers categories
    source: str = ""
    fetched_at: str = ""

    def to_dict(self) -> dict:
        return asdict(self)


@dataclass
class FinQuotaData:
    symbol: str
    metrics: list[str]
    news: list[str]
    source: str = ""
    fetched_at: str = ""

    def to_dict(self) -> dict:
        return asdict(self)


# =============================================================================
# Web Researcher
# =============================================================================



_TV_WS = r"[\s\ufeff|]*"
_TV_RATINGS = ("Strong Buy", "Buy", "Neutral", "Sell", "Strong Sell")


def extract_tv_text_signals(page_text: str, symbol: str) -> dict:
    """Extract TradingView signals from rendered body text (pure function).

    Selector-proof fallback: matches the stable text blocks (header quote,
    gauge summaries, key-facts carousel) instead of CSS classes. Never raises.
    Returns any subset of {price, change_pct, technicals_rating,
    analyst_rating, key_facts_today}.
    """
    out: dict = {}
    try:
        text = str(page_text or "")
        if not text:
            return out
        # TradingView renders U+2212 MINUS / U+2013-2014 dashes / NBSPs
        # ("-1.11%"); normalize so ASCII patterns match (probed 2026-10-10).
        text = (text.replace("\u2212", "-").replace("\u2013", "-")
                    .replace("\u2014", "-").replace("\u00a0", " "))
        sym = re.escape(str(symbol or "").strip().upper())
        # Header quote: "AAPL 341.07 USD +5.15 +1.53%" (first 2000 chars).
        head = text[:2000]
        m = re.search(sym + _TV_WS + r"([\d,\.]+)" + _TV_WS + r"([A-Z]{3})", head)
        if m:
            try:
                out["price"] = float(m.group(1).replace(",", ""))
            except (TypeError, ValueError):
                pass
            m2 = re.search(r"([+-][\d,\.]+%)", head[m.end():m.end() + 40])
            if m2:
                out["change_pct"] = m2.group(1)
        # Gauge summaries. Tight local windows on purpose: a loose pattern can
        # match a label in one block with the rating of another ("Analyst
        # rating" tab text followed 89 chars later by the Technicals gauge).
        # [^|] never crosses a "|" block separator.
        _gauge = r"\|\s*(Strong Buy|Buy|Neutral|Sell|Strong Sell)"
        m = re.search(r"Technicals\s*[\W_]+\s*Summarizing[^|]{0,150}" + _gauge,
                      text, re.IGNORECASE)
        if m:
            out["technicals_rating"] = m.group(1)
        m = re.search(r"Analyst rating\s*[\W_]+\s*An aggregate view[^|]{0,150}" + _gauge,
                      text, re.IGNORECASE)
        if m:
            out["analyst_rating"] = m.group(1)
        # Technicals subpage layout (live 2026-10-10): standalone "Summary"
        # heading followed by the overall gauge value ("Summary\nBuy"), plus
        # counter rows ("Sell 3 / Neutral 10 / Buy 13"). No "Summarizing..."
        # sentence exists anymore — the patterns above cannot match there.
        if "technicals_rating" not in out:
            m = re.search(r"\nSummary\s*\n\s*(Strong buy|Buy|Neutral|Sell|Strong sell)\b",
                          text, re.IGNORECASE)
            if m:
                out["technicals_rating"] = m.group(1)
        # Key-facts carousel: "Key facts today | fact1. | fact2. | N | ...".
        # Counters ("| 1 |") are dropped; up to 3 facts are kept.
        m = re.search(r"Key facts today", text)
        if m:
            segment = text[m.end():m.end() + 1500]
            parts = [p.strip(" |;\u2014-\u2013") for p in segment.split("|")]
            facts = [p for p in parts
                     if len(p) > 25 and not re.fullmatch(r"[\d\s.,%\-–—]+", p)
                     and re.search(r"[.!?]\s*$", p)]
            if facts:
                out["key_facts_today"] = "; ".join(facts[:3])[:600]
    except Exception as exc:
        logger.debug("TV text signal extraction failed: %s", type(exc).__name__)
    return out


# -------------------------------------------------------------------------
# Synchronous wrappers
# -------------------------------------------------------------------------
def run_web_research(coro):
    """Run async web research in sync context."""
    try:
        loop = asyncio.get_event_loop()
    except RuntimeError:
        loop = asyncio.new_event_loop()
        asyncio.set_event_loop(loop)
    return loop.run_until_complete(coro)


def fetch_finviz_earnings_sync(days_ahead: int = 7) -> list[EarningsEvent]:
    async def _run():
        async with WebResearcher() as researcher:
            return await researcher.fetch_finviz_earnings(days_ahead)
    return run_web_research(_run())


def fetch_all_earnings_sync(days_ahead: int = 7) -> list[EarningsEvent]:
    async def _run():
        async with WebResearcher() as researcher:
            return await researcher.fetch_all_earnings(days_ahead)
    return run_web_research(_run())


def fetch_tradingview_symbols_sync(
    symbols: list[tuple[str, str]],
    include_financials: bool = True,
    headless: bool = True,
    timeout_ms: int = 30000,
    max_concurrent: int = 1,
) -> list[TradingViewSymbolData]:
    """Sync entry for the automatic sweep: one TradingView page load per symbol.

    Serial by default (max_concurrent=1) to stay polite. Raises RuntimeError
    when playwright/browser is missing — callers MUST catch and degrade.
    """
    async def _run():
        async with WebResearcher(headless=headless, timeout_ms=timeout_ms,
                                 max_concurrent=max_concurrent) as researcher:
            return await researcher.fetch_tradingview_symbols_batch(symbols, include_financials)
    return run_web_research(_run())


if __name__ == "__main__":
    import sys
    logging.basicConfig(level=logging.INFO)

    if len(sys.argv) > 1 and sys.argv[1] == "record":
        output = sys.argv[2] if len(sys.argv) > 2 else "recorded_session.py"
        start_url = sys.argv[3] if len(sys.argv) > 3 else "https://www.tradingview.com/"
        asyncio.run(WebResearcher(headless=False).record_session(output, start_url))
    else:
        earnings = fetch_all_earnings_sync(7)
        print(f"Fetched {len(earnings)} earnings events:")
        for e in earnings[:10]:
            print(f"  {e.symbol} ({e.company}) - {e.date} {e.time} [{e.source}]")