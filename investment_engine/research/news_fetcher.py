from __future__ import annotations

from investment_engine.research.news_helpers import (
    NewsItem,
    _clone_items,
    _collapse_near_duplicates,
    _load_file_cache_entry,
    _normalize_query,
    _record_links,
    _save_file_cache_entry,
    _slovak_hard_failure,
    _slovak_status,
    _sort_tier_recency,
    news_items_to_dict,
    resolve_news_params,
)

import hashlib
import logging
import os
import time
import threading
from datetime import datetime, timedelta, timezone
from email.utils import parsedate_to_datetime
from pathlib import Path
from urllib.parse import quote_plus

import feedparser
import requests

logger = logging.getLogger(__name__)


# ---------------------------------------------------------------------------
# Single-source news params. Precedence (highest first):
# 1. explicit call-site args, 2. settings market_regime news dict,
# 3. built-in defaults below (kept for backward compatibility).
# settings keys: max_age_hours, min_relevance_score, max_articles_per_symbol.
# ---------------------------------------------------------------------------
DEFAULT_MAX_AGE_HOURS = 48
DEFAULT_MIN_RELEVANCE = 60
DEFAULT_MAX_ARTICLES = 5

NEWS_CACHE_TTL_SECONDS = int(os.getenv("NEWS_CACHE_TTL_SECONDS", "3600"))
NEWS_CACHE_FILENAME = "news_google_rss.json"

_MACRO_KEYS = ("SPY", "BTC", "TRUMP")

MACRO_QUERY_MAP = {
    "SPY": ["S&P 500 market outlook", "S&P 500 Fed rate outlook"],
    "BTC": ["Bitcoin price outlook", "Bitcoin ETF flows"],
    "TRUMP": ["Trump tariffs trade policy", "Trump economy markets", "Trump regulation stocks"],
}

_POS_KW = [
    "beat", "raise", "upgrade", "strong", "growth", "record", "bullish",
    "outperform", "buy", "surge", "rally", "gain", "profit", "positive",
    "optimistic", "confident",
]
_NEG_KW = [
    "miss", "cut", "downgrade", "weak", "decline", "loss", "bearish",
    "underperform", "sell", "risk", "fall", "drop", "crash",
    "plunge", "warn", "concern", "negative", "pessimistic",
]

_FILE_LOCK = threading.Lock()


class StrictNewsFetcher:
    """
    Fetches news with STRICT temporal validation.
    - Parses actual publication date (not feed date)
    - Deduplicates by content hash across ALL queries
    - Filters by relevance score
    - Returns only verified recent items
    """

    def __init__(
        self,
        max_age_hours=48,
        min_relevance=60,
        timeout=8,
        max_articles_per_symbol=5,
        enable_file_cache=True,
        cache_path=None,
    ):
        self.max_age = timedelta(hours=max_age_hours)
        self.max_age_hours = max_age_hours
        self.min_relevance = min_relevance
        self.timeout = timeout
        self.max_articles_per_symbol = max_articles_per_symbol
        self.enable_file_cache = enable_file_cache
        self._cache_path_override = Path(cache_path) if cache_path else None
        self._seen_hashes = set()
        self._lock = threading.Lock()
        self._query_cache = {}
        self._session = requests.Session()
        self._session.headers.update({"User-Agent": "PortfolioAI/2.0"})
        # Slovak sites with a hard failure (HTTP 403/404) stay disabled rest of run.
        self._slovak_disabled: set[str] = set()

    @classmethod
    def from_settings(cls, settings=None, **overrides):
        """Build a fetcher from settings market_regime news (see precedence note)."""
        params = resolve_news_params(settings, **overrides)
        timeout = overrides.get("timeout", 8)
        try:
            timeout = int(timeout)
        except (TypeError, ValueError):
            timeout = 8
        return cls(
            max_age_hours=params["max_age_hours"],
            min_relevance=params["min_relevance"],
            timeout=timeout,
            max_articles_per_symbol=params["max_articles"],
        )

    def fetch_for_symbol(
        self,
        symbol,
        name,
        limit=5,
        extra_queries=None,
        sector=None,
    ):
        """Fetch and strictly filter news for a symbol."""
        queries = self._build_queries(symbol, name, extra_queries, sector=sector)

        all_items = []
        for query in queries:
            items = self._fetch_google_news(query)
            for item in items:
                item.query = query
            all_items.extend(items)

        # Deduplicate by content hash (global across all queries)
        unique_items = self._deduplicate(all_items)

        # Strict temporal filter
        cutoff = datetime.now(timezone.utc) - self.max_age
        recent_items = [item for item in unique_items if item.published_dt >= cutoff]

        # Relevance scoring
        scored = self._score_relevance(recent_items, symbol, name)
        filtered = [item for item in scored if item.relevance_score >= self.min_relevance]

        # Sort by relevance * recency
        filtered.sort(key=lambda x: (x.relevance_score, x.published_dt), reverse=True)

        return filtered[:limit]

    def fetch_market_news(
        self,
        queries,
        limit_per_query=3,
    ):
        """Fetch news for multiple market-wide queries."""
        results = {}
        for query in queries:
            items = self._fetch_google_news(query)
            for item in items:
                item.query = query
            # Deduplicate globally
            unique = self._deduplicate(items)
            cutoff = datetime.now(timezone.utc) - self.max_age
            recent = [item for item in unique if item.published_dt >= cutoff]
            scored = self._score_generic_relevance(recent)
            filtered = [item for item in scored if item.relevance_score >= self.min_relevance]
            filtered = _collapse_near_duplicates(filtered)
            filtered.sort(key=lambda x: (x.relevance_score, x.published_dt), reverse=True)
            results[query] = filtered[:limit_per_query]
        return results

    def _build_queries(
        self,
        symbol,
        name,
        extra_queries,
        sector=None,
    ):
        base = [
            f"\"{name}\" {symbol} stock earnings",
            f"\"{name}\" {symbol} guidance",
            f"{symbol} stock price target analyst",
            f"{symbol} earnings call transcript",
        ]
        if sector:
            try:
                from investment_engine.research.sector_templates import (
                    build_dynamic_search_queries,
                )
                base.extend(build_dynamic_search_queries(symbol, sector))
            except Exception as exc:
                logger.debug("Dynamic sector queries unavailable for %s/%s: %s", symbol, sector, exc)
        if extra_queries:
            base.extend(extra_queries)
        return base

    def _fetch_google_news(self, query):
        nq = _normalize_query(query)
        with self._lock:
            cached = self._query_cache.get(nq)
            if cached is not None:
                return _clone_items(cached)
        if self.enable_file_cache:
            file_items = _load_file_cache_entry(nq)
            if file_items is not None:
                with self._lock:
                    self._query_cache[nq] = _clone_items(file_items)
                return _clone_items(file_items)
        url = f"https://news.google.com/rss/search?q={quote_plus(query)}&hl=en-US&gl=US&ceid=US:en"
        resp = None
        for attempt in range(3):
            try:
                resp = self._session.get(url, timeout=self.timeout)
                status = getattr(resp, 'status_code', 200)
                if status == 429:
                      try:
                          wait = int(resp.headers.get('Retry-After', '') or '')
                      except (TypeError, ValueError):
                          wait = 0
                      if wait <= 0:
                          wait = min(2 ** attempt * 2, 10)
                      wait = min(wait, 30)
                      logger.warning("Google News 429 (attempt %d/3); sleeping %ds", attempt + 1, wait)
                      time.sleep(wait)
                      continue
                status = getattr(resp, 'status_code', 200)
                if status >= 500:
                    time.sleep(min(2 ** attempt, 10))
                    continue
                resp.raise_for_status()
                break
            except Exception as e:
                logger.warning("News fetch failed for '%s' (attempt %d/3): %s", query, attempt + 1, e)
                if attempt < 2:
                    time.sleep(min(2 ** attempt, 10))
                    continue
                return []
        if resp is None:
            return []
        try:
            feed = feedparser.parse(resp.content)
        except Exception as e:
            logger.warning("News parse failed for '%s': %s", query, e)
            return []

        items = []
        for entry in feed.entries:
            try:
                pub_dt = self._parse_date(entry)
                if not pub_dt:
                    continue

                title = entry.get("title", "").strip()
                link = entry.get("link", "").strip()
                source = entry.get("source", {}).get("title", "unknown").strip()

                if title and link:
                    content_hash = hashlib.md5(f"{title}{link}".encode(), usedforsecurity=False).hexdigest()[:16]
                    items.append(
                        NewsItem(
                            title=title,
                            url=link,
                            source=source,
                            published_dt=pub_dt,
                            published_str=pub_dt.date().isoformat(),
                            relevance_score=0,
                            content_hash=content_hash,
                            query=query,
                        )
                    )
            except Exception as e:
                logger.debug("Failed parsing news entry: %s", e)
                continue
        with self._lock:
            self._query_cache[nq] = _clone_items(items)
        if self.enable_file_cache and items:
            _save_file_cache_entry(nq, items)
        return items

    def _parse_date(self, entry):
        """Parse publication date from multiple possible fields."""
        for field in ("published_parsed", "updated_parsed", "created_parsed"):
            if hasattr(entry, field) and getattr(entry, field):
                try:
                    return datetime(*getattr(entry, field)[:6], tzinfo=timezone.utc)
                except Exception:
                    continue
        for field in ("published", "updated", "created"):
            val = entry.get(field, "")
            if val:
                try:
                    return parsedate_to_datetime(val).astimezone(timezone.utc)
                except Exception:
                    continue
        return None

    def _deduplicate(self, items):
        unique = []
        with self._lock:
            for item in items:
                if item.content_hash not in self._seen_hashes:
                    self._seen_hashes.add(item.content_hash)
                    unique.append(item)
        return unique

    def _score_relevance(
        self,
        items,
        symbol,
        name,
    ):
        symbol_upper = symbol.upper()
        name_upper = name.upper()

        keywords_high = {
            symbol_upper: 30,
            name_upper: 30,
            "earnings": 25,
            "guidance": 25,
            "upgrade": 20,
            "downgrade": 20,
            "target": 15,
            "beat": 20,
            "miss": 20,
            "raise": 15,
            "cut": 15,
        }
        keywords_med = {
            "revenue": 10,
            "profit": 10,
            "margin": 10,
            "dividend": 10,
            "buyback": 10,
            "acquisition": 15,
            "merger": 15,
            "partnership": 10,
        }
        keywords_low = {
            "stock": 5,
            "shares": 5,
            "market": 3,
            "trading": 3,
            "investor": 3,
        }

        for item in items:
            text = f"{item.title} {item.source}".upper()
            score = 0
            for kw, val in keywords_high.items():
                if kw in text:
                    score += val
            for kw, val in keywords_med.items():
                if kw in text:
                    score += val
            for kw, val in keywords_low.items():
                if kw in text:
                    score += val
            # Penalize generic/noisy sources
            source_upper = item.source.upper()
            if source_upper in {"STOCKTWITS", "REDDIT", "TWITTER", "X.COM"}:
                score = int(score * 0.7)
            elif source_upper in {"YAHOO FINANCE", "GOOGLE FINANCE"}:
                score = int(score * 0.9)
            item.relevance_score = min(score, 100)
        return items

    def _score_generic_relevance(self, items):
        keywords = {
            "fed": 20,
            "federal reserve": 20,
            "inflation": 15,
            "interest rate": 15,
            "cpi": 15,
            "ppi": 15,
            "gdp": 15,
            "unemployment": 10,
            "earnings": 15,
            "guidance": 15,
            "recession": 15,
            "rally": 10,
            "selloff": 10,
            "crash": 10,
        }
        for item in items:
            text = f"{item.title} {item.source}".upper()
            score = 0
            for kw, val in keywords.items():
                if kw in text:
                    score += val
            item.relevance_score = min(score, 100)
        return items



    def reset_run_state(self):
        """Clear per-run dedupe and query caches (call at each report run start)."""
        with self._lock:
            self._seen_hashes.clear()
            self._query_cache.clear()

    def clear_cache(self):
        """Clear deduplication cache (call between report runs)."""
        self.reset_run_state()

    # -----------------------------------------------------------------
    # Slovak news sites (Aktuality, Pravda, TERAZ/TASR, Google News SK).
    # Verified live 2026-09-26 (all HTTP 200 + XML). SME's rss.sme.sk
    # endpoint is dead (HTTP 403, robots-blocked) and was removed;
    # Pravda moved from /rss/ (404) to /spravy/rss/xml (200).
    # -----------------------------------------------------------------

    def fetch_slovak_news(self, symbols: list[str] | None = None,
                          companies: list[str] | None = None) -> list[NewsItem]:
        """Fetch news from Slovak news sites.

        Filters by symbols/company names if provided.
        """
        import feedparser as _fp
        cutoff = datetime.now(timezone.utc) - self.max_age
        all_items: list[NewsItem] = []
        _slovak_sites = [
            ("Aktuality", "https://www.aktuality.sk/rss/"),
            ("Pravda", "https://www.pravda.sk/spravy/rss/xml"),
            ("TERAZ", "https://www.teraz.sk/rss/vsetky-spravy.rss"),
            ("Google News", "https://news.google.com/rss?hl=sk&gl=SK&ceid=SK:sk"),
        ]
        for source_name, rss_url in _slovak_sites:
            if source_name in self._slovak_disabled:
                continue
            try:
                resp = self._session.get(rss_url, timeout=self.timeout)
                resp.raise_for_status()
                feed = _fp.parse(resp.content)
            except Exception as exc:
                if _slovak_hard_failure(exc):
                    self._slovak_disabled.add(source_name)
                    logger.warning("Slovak source unavailable: %s (HTTP %s); "
                                   "disabled for the rest of the run",
                                   source_name, _slovak_status(exc))
                else:
                    logger.debug("Slovak news fetch failed for %s: %s", source_name, exc)
                continue
            for entry in feed.entries:
                try:
                    pub_dt = self._parse_date(entry)
                    if pub_dt is None or pub_dt < cutoff:
                        continue
                    title = entry.get("title", "").strip()
                    link = entry.get("link", "").strip()
                    if not title or not link:
                        continue
                    if symbols or companies:
                        text = title.upper()
                        if symbols and not any(s.upper() in text for s in symbols):
                            continue
                        if companies and not any(c.upper() in text for c in companies):
                            continue
                    all_items.append(NewsItem(
                        title=title, url=link, source=source_name,
                        published_dt=pub_dt,
                        published_str=pub_dt.strftime("%Y-%m-%d %H:%M"),
                        relevance_score=0,
                        content_hash=hashlib.md5(f"{title}{link}".encode(), usedforsecurity=False).hexdigest()[:16],
                        query="slovak_news",
                    ))
                except Exception:
                    continue
        return all_items

    # -----------------------------------------------------------------
    # Reddit search
    # -----------------------------------------------------------------

    def fetch_reddit_search(self, queries: list[str], limit_per_query: int = 5
                            ) -> list[NewsItem]:
        """Search Reddit for relevant news and discussions."""
        cutoff = datetime.now(timezone.utc) - self.max_age
        all_items: list[NewsItem] = []
        for query in queries:
            try:
                url = f"https://www.reddit.com/search.json?q={quote_plus(query)}&limit={limit_per_query}&t=day"
                resp = self._session.get(url, timeout=self.timeout)
                resp.raise_for_status()
                data = resp.json()
            except Exception:
                continue
            for post in data.get("data", {}).get("children", []):
                try:
                    d = post.get("data", {})
                    title = d.get("title", "").strip()
                    permalink = d.get("permalink", "")
                    link = f"https://reddit.com{permalink}" if permalink else d.get("url", "")
                    created_utc = d.get("created_utc", 0)
                    pub_dt = datetime.fromtimestamp(created_utc, tz=timezone.utc)
                    if pub_dt < cutoff:
                        continue
                    source = f"r/{d.get('subreddit', '')}"
                    all_items.append(NewsItem(
                        title=title, url=link, source=source,
                        published_dt=pub_dt,
                        published_str=pub_dt.strftime("%Y-%m-%d %H:%M"),
                        relevance_score=0,
                        content_hash=hashlib.md5(f"{title}{link}".encode(), usedforsecurity=False).hexdigest()[:16],
                        query=query,
                    ))
                except Exception:
                    continue
        return all_items

    # -----------------------------------------------------------------
    # Trump tracking with categorized keywords
    # -----------------------------------------------------------------

    def fetch_trump_tracking(self) -> dict[str, list[NewsItem]]:
        """Fetch Trump-specific news categorized by topic area.

        Categories: tariffs, greenland, mining, rare_earths, regulation, economy.
        """
        _trump_categories = {
            "tariffs": ["Trump tariffs trade policy", "Trump import duty stock market"],
            "greenland": ["Trump Greenland rare earth minerals", "Trump Arctic strategic minerals"],
            "mining": ["Trump mining drilling policy", "Trump mineral extraction stocks"],
            "rare_earths": ["Trump rare earth critical minerals", "Trump strategic minerals supply chain"],
            "regulation": ["Trump regulation deregulation stocks", "Trump SEC policy market"],
            "economy": ["Trump economy markets fiscal policy", "Trump tax trade GDP inflation"],
        }
        results: dict[str, list[NewsItem]] = {}
        for category, queries in _trump_categories.items():
            items = self.fetch_market_news(queries, limit_per_query=3)
            merged: list[NewsItem] = []
            for q_items in items.values():
                merged.extend(q_items)
            results[category] = merged[:5]
        return results

def fetch_macro_news(
    fetcher=None,
    symbols=("SPY", "BTC", "TRUMP"),
    limit_per_query=3,
):
    """Macro path: route SPY/BTC/TRUMP through fetch_market_news."""
    fetcher = fetcher or StrictNewsFetcher()
    out = {}
    for sym in symbols:
        key = str(sym or "").strip().upper()
        queries = MACRO_QUERY_MAP.get(key, [key])
        try:
            res = fetcher.fetch_market_news(queries, limit_per_query=limit_per_query)
        except Exception as exc:
            logger.debug("Macro news fetch failed for %s: %s", key, exc)
            continue
        merged = []
        for q_items in res.values():
            merged.extend(q_items)
        merged.sort(key=lambda x: (x.relevance_score, x.published_dt), reverse=True)
        if merged:
            out[key] = merged[:limit_per_query]
    return out

def validate_idea_with_news(
    ticker,
    name="",
    *,
    fetcher=None,
    limit=3,
    min_relevance=30,
    max_age_hours=72,
    names=None,
):
    """Validate one discovery idea against recent news.

    main.py hookup signature:
        validate_idea_with_news(ticker, name="", *, fetcher=None, limit=3,
                                min_relevance=30, max_age_hours=72) -> dict
    Returns ticker, name, supported, evidence, urls, url, confidence, items.
    Matching uses _record_links (symbol-key plus company-name), never a bare
    literal TICKER-substring scan.
    """
    sym = str(ticker or "").strip().upper()
    company = str(name or sym)
    if not sym or sym == "UNKNOWN":
        return {"ticker": sym, "name": company, "supported": False, "evidence": [],
                "urls": [], "url": None, "confidence": "none", "items": []}
    fetcher = fetcher or StrictNewsFetcher(min_relevance=min_relevance)
    try:
        fetched = fetcher.fetch_for_symbol(sym, company, limit=max(1, min(int(limit or 3), 3)))
    except Exception as exc:
        logger.debug("validate_idea_with_news fetch failed for %s: %s", sym, exc)
        return {"ticker": sym, "name": company, "supported": False, "evidence": [],
                "urls": [], "url": None, "confidence": "none", "items": []}
    cutoff = datetime.now(timezone.utc) - timedelta(hours=max_age_hours)
    universe_names = dict(names or {})
    universe_names.setdefault(sym, company)
    kept = []
    for item in fetched or []:
        try:
            rel = int(getattr(item, "relevance_score", 0) or 0)
        except (TypeError, ValueError):
            rel = 0
        if rel < min_relevance:
            continue
        pub = getattr(item, "published_dt", None)
        if not isinstance(pub, datetime) or pub < cutoff:
            continue
        links = _record_links(
            getattr(item, "title", ""), sym,
            {sym}, set(), set(), set(), universe_names,
        )
        if links:
            kept.append(item)
    kept = _sort_tier_recency(kept)[: max(1, min(int(limit or 3), 3))]
    evidence = [k.title for k in kept]
    urls = [k.url for k in kept if k.url]
    return {
        "ticker": sym, "name": company, "supported": bool(kept),
        "evidence": evidence, "urls": urls, "url": urls[0] if urls else None,
        "confidence": "high" if len(kept) >= 2 else ("medium" if kept else "none"),
        "items": news_items_to_dict(kept),
    }

