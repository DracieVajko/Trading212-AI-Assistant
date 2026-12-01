from __future__ import annotations
__all__ = ['_news_cache_path', '_normalize_query', 'resolve_news_params', '_item_to_cache_dict', '_item_from_cache_dict', '_clone_items', '_read_file_cache', '_load_file_cache_entry', '_save_file_cache_entry', 'clear_news_file_cache', 'NewsItem', '_slovak_status', '_slovak_hard_failure', 'reset_news_state', '_collapse_near_duplicates', 'analyze_news_sentiment', 'extract_key_topics', '_item_title', '_item_url', '_item_source', '_item_published_dt', '_format_age', '_annotate_news_item', 'format_headline', '_sort_tier_recency', 'news_headlines_block', 'symbol_sentiment_line', 'news_items_to_dict', 'source_tier', 'canonical_url', 'news_dedupe_key', '_is_index_clickbait', '_record_published_dt', '_strip_url', 'sanitize_news_item', '_record_links', 'filter_decision_news', 'extract_catalysts', 'score_feed_quality', 'logger', 'DEFAULT_MAX_AGE_HOURS', 'DEFAULT_MIN_RELEVANCE', 'DEFAULT_MAX_ARTICLES', 'NEWS_CACHE_TTL_SECONDS', 'NEWS_CACHE_FILENAME', '_MACRO_KEYS', 'MACRO_QUERY_MAP', '_POS_KW', '_NEG_KW', '_FILE_LOCK']

import hashlib
import json
import logging
import os
import time
import re
import threading
from dataclasses import dataclass, replace
from datetime import datetime, timedelta, timezone
from email.utils import parsedate_to_datetime
from pathlib import Path
from urllib.parse import quote_plus, urlparse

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


def _news_cache_path():
    override = os.getenv("NEWS_CACHE_PATH", "").strip()
    if override:
        return Path(override)
    try:
        root = Path(__file__).resolve().parents[2]
        return root / "data" / "cache" / NEWS_CACHE_FILENAME
    except Exception:
        return Path("data") / "cache" / NEWS_CACHE_FILENAME

def _normalize_query(query):
    return re.sub(r"\s+", " ", str(query or "").strip().lower())

def resolve_news_params(settings=None, settings_dict=None, **overrides):
    """Single source for news thresholds.

    Precedence: explicit overrides, settings market_regime news, defaults.
    """
    mr_news = {}
    src = settings_dict if settings_dict is not None else settings
    try:
        if src is not None:
            if isinstance(src, dict):
                mr = src.get("market_regime", {}) or {}
                if isinstance(mr, dict):
                    mr_news = dict(mr.get("news", {}) or {})
                if not mr_news and isinstance(src.get("news"), dict):
                    mr_news = dict(src.get("news") or {})
            else:
                mr = getattr(src, "market_regime", None)
                if isinstance(mr, dict):
                    mr_news = dict(mr.get("news", {}) or {})
                elif mr is not None:
                    mr_news = dict(getattr(mr, "news", {}) or {})
                if not mr_news and hasattr(src, "__dict__"):
                    try:
                        d = dict(getattr(src, "__dict__", {}) or {})
                        mr2 = d.get("market_regime", {}) or {}
                        if isinstance(mr2, dict):
                            mr_news = dict(mr2.get("news", {}) or {})
                    except Exception:
                        pass
    except Exception:
        mr_news = {}
    max_age = overrides.get("max_age_hours", mr_news.get("max_age_hours", DEFAULT_MAX_AGE_HOURS))
    min_rel = overrides.get("min_relevance", mr_news.get("min_relevance_score", mr_news.get("min_relevance", DEFAULT_MIN_RELEVANCE)))
    max_art = overrides.get("max_articles", mr_news.get("max_articles_per_symbol", mr_news.get("max_articles", DEFAULT_MAX_ARTICLES)))
    try:
        max_age = int(max_age)
    except (TypeError, ValueError):
        max_age = DEFAULT_MAX_AGE_HOURS
    try:
        min_rel = int(min_rel)
    except (TypeError, ValueError):
        min_rel = DEFAULT_MIN_RELEVANCE
    try:
        max_art = int(max_art)
    except (TypeError, ValueError):
        max_art = DEFAULT_MAX_ARTICLES
    return {"max_age_hours": max_age, "min_relevance": min_rel, "max_articles": max_art}

def _item_to_cache_dict(item):
    return {
        "title": item.title, "url": item.url, "source": item.source,
        "published_dt": item.published_dt.isoformat(), "published_str": item.published_str,
        "relevance_score": item.relevance_score, "content_hash": item.content_hash,
        "query": item.query,
    }

def _item_from_cache_dict(d):
    try:
        dt = datetime.fromisoformat(str(d.get("published_dt", "")).replace("Z", "+00:00"))
        if dt.tzinfo is None:
            dt = dt.replace(tzinfo=timezone.utc)
        return NewsItem(
            title=str(d.get("title", "")), url=str(d.get("url", "")),
            source=str(d.get("source", "unknown")), published_dt=dt,
            published_str=str(d.get("published_str", dt.date().isoformat())),
            relevance_score=int(d.get("relevance_score", 0) or 0),
            content_hash=str(d.get("content_hash", "")), query=str(d.get("query", "")),
        )
    except Exception:
        return None

def _clone_items(items):
    return [replace(it) for it in items]

def _read_file_cache():
    path = _news_cache_path()
    try:
        if not path.exists():
            return {}
        raw = json.loads(path.read_text(encoding="utf-8"))
        return raw if isinstance(raw, dict) else {}
    except Exception:
        return {}

def _load_file_cache_entry(normalized_query):
    with _FILE_LOCK:
        data = _read_file_cache()
        entry = data.get(normalized_query)
        if not isinstance(entry, dict):
            return None
        try:
            fetched_at = datetime.fromisoformat(str(entry.get("fetched_at", "")).replace("Z", "+00:00"))
            if fetched_at.tzinfo is None:
                fetched_at = fetched_at.replace(tzinfo=timezone.utc)
        except Exception:
            return None
        age = (datetime.now(timezone.utc) - fetched_at).total_seconds()
        if age > NEWS_CACHE_TTL_SECONDS:
            return None
        raw_items = entry.get("items", [])
        if not isinstance(raw_items, list):
            return None
        items = [it for d in raw_items if isinstance(d, dict) for it in [_item_from_cache_dict(d)] if it is not None]
        return items if items else None

def _save_file_cache_entry(normalized_query, items):
    path = _news_cache_path()
    try:
        with _FILE_LOCK:
            data = _read_file_cache()
            data[normalized_query] = {
                "fetched_at": datetime.now(timezone.utc).isoformat(),
                "items": [_item_to_cache_dict(it) for it in items],
            }
            try:
                path.parent.mkdir(parents=True, exist_ok=True)
            except Exception:
                pass
            path.write_text(json.dumps(data, indent=2, default=str), encoding="utf-8")
    except Exception as exc:
        logger.debug("News file cache save failed for %r: %s", normalized_query, exc)

def clear_news_file_cache():
    """Remove the JSON file cache (tests / forced refresh)."""
    try:
        with _FILE_LOCK:
            path = _news_cache_path()
            if path.exists():
                path.unlink()
    except Exception:
        pass

from dataclasses import dataclass


_INJECTION_RES = (
    r"(?i)\bignore\s+(all\s+)?previous\s+instructions\b",
    r"(?i)\byou are now\b",
    r"(?i)^\s*system\s*:",
    r"(?i)jailbreak",
    r"(?i)reveal\s+(your|the)\s+(system\s+)?prompt",
)
_ZERO_WIDTH_RE = re.compile("[\u200b\u200c\u200d\ufeff]")
_BASE64_BLOB_RE = re.compile(r"^[A-Za-z0-9+/=\s]{200,}$")

_CATALYST_MONTHS = {
    "january": 1, "jan": 1, "february": 2, "feb": 2, "march": 3, "mar": 3,
    "april": 4, "apr": 4, "may": 5, "june": 6, "jun": 6, "july": 7, "jul": 7,
    "august": 8, "aug": 8, "september": 9, "sep": 9, "sept": 9, "october": 10,
    "oct": 10, "november": 11, "nov": 11, "december": 12, "dec": 12,
}
_CATALYST_RE = re.compile(
    r"\b(January|February|March|April|May|June|July|August|September|October|"
    r"November|December|Jan|Feb|Mar|Apr|May|Jun|Jul|Aug|Sep|Sept|Oct|Nov|Dec)"
    r"\s+(\d{1,2})(?:st|nd|rd|th)?(?:\s*,?\s*(\d{4}))?\b",
    re.IGNORECASE,
)

_TIER_1_SOURCES = frozenset({
    "REUTERS", "ASSOCIATED PRESS", "AP", "BLOOMBERG", "WALL STREET JOURNAL",
    "FINANCIAL TIMES", "CNBC",
})
_OFFICIAL_RE = None
_INDEX_CLICKBAIT_RE = None


@dataclass
class NewsItem:
    title: str
    url: str
    source: str
    published_dt: datetime
    published_str: str
    relevance_score: int
    content_hash: str
    query: str

def _slovak_status(exc: Exception) -> int | None:
    """HTTP status of a requests failure, else None."""
    try:
        return int(getattr(getattr(exc, "response", None), "status_code", 0) or 0) or None
    except (TypeError, ValueError):
        return None

def _slovak_hard_failure(exc: Exception) -> bool:
    """403/404 mean the feed is gone/blocked: disable the site for the run."""
    return _slovak_status(exc) in (403, 404)

def reset_news_state(fetcher=None):
    """Per-report-run reset hook: clears _seen_hashes and per-run query cache.

    Call at run start: reset_news_state(fetcher). None is a no-op
    (file cache is TTL-based, not per-run).
    """
    if fetcher is not None:
        try:
            fetcher.reset_run_state()
        except Exception:
            pass

def _collapse_near_duplicates(items):
    """Collapse items sharing a news_dedupe_key, keeping highest tier then recency."""
    if not items:
        return items
    best: dict[str, Any] = {}
    for it in items:
        dt = _item_published_dt(it)
        key = news_dedupe_key(_item_title(it), _item_source(it),
                              (dt.date().isoformat() if isinstance(dt, datetime) else ""), _item_url(it))
        prev = best.get(key)
        if prev is None:
            best[key] = it
            continue
        try:
            t_prev = source_tier(_item_source(prev), _item_url(prev))
            t_cur = source_tier(_item_source(it), _item_url(it))
        except Exception:
            t_prev = t_cur = 2
        if t_cur < t_prev:
            best[key] = it
        elif t_cur == t_prev:
            d_prev = _item_published_dt(prev)
            d_cur = _item_published_dt(it)
            if isinstance(d_cur, datetime) and (not isinstance(d_prev, datetime) or d_cur > d_prev):
                best[key] = it
    return list(best.values())

def analyze_news_sentiment(news_items):
    """Aggregate sentiment from news headlines."""
    if not news_items:
        return {
            "sentiment": "NEUTRAL",
            "score": 50,
            "count": 0,
            "positive_signals": 0,
            "negative_signals": 0,
            "key_topics": [],
            "latest_headline": None,
        }

    positive_kw = [
        "beat", "raise", "upgrade", "strong", "growth", "record", "bullish",
        "outperform", "buy", "surge", "rally", "gain", "profit", "positive",
        "optimistic", "confident",
    ]
    negative_kw = [
        "miss", "cut", "downgrade", "weak", "decline", "loss", "bearish",
        "underperform", "sell", "risk", "fall", "drop", "crash",
        "plunge", "warn", "concern", "negative", "pessimistic",
    ]

    pos_count = neg_count = 0
    for item in news_items:
        title = item.title.lower()
        pos_count += sum(1 for kw in positive_kw if kw in title)
        neg_count += sum(1 for kw in negative_kw if kw in title)

    total = pos_count + neg_count
    if total == 0:
        sentiment_score = 50
    else:
        sentiment_score = 50 + (pos_count - neg_count) / total * 50

    # Extract key topics (simple noun phrase extraction)
    topics = extract_key_topics(news_items)

    return {
        "sentiment": "POSITIVE" if sentiment_score > 60 else "NEGATIVE" if sentiment_score < 40 else "NEUTRAL",
        "score": round(sentiment_score, 1),
        "count": len(news_items),
        "positive_signals": pos_count,
        "negative_signals": neg_count,
        "key_topics": topics,
        "latest_headline": news_items[0].title if news_items else None,
    }

def extract_key_topics(news_items, max_topics=5):
    """Extract key topics from news headlines."""
    # Simple approach: find capitalized words/phrases that appear multiple times
    import re
    from collections import Counter

    all_text = " ".join(item.title for item in news_items)
    # Find potential entities (capitalized words, 2-3 word phrases)
    words = re.findall(r"\b[A-Z][a-z]+(?:\s+[A-Z][a-z]+){0,2}\b", all_text)
    # Filter common words
    stopwords = {
        "The", "A", "An", "And", "Or", "But", "In", "On", "At", "To", "For",
        "Of", "With", "By", "From", "As", "Is", "Was", "Are", "Were", "Be",
        "Been", "Being", "Have", "Has", "Had", "Do", "Does", "Did", "Will",
        "Would", "Could", "Should", "May", "Might", "Must", "Can", "Stock",
        "Stocks", "Market", "Markets", "Trading", "Trader", "Investor", "Investors",
        "Company", "Companies", "Business", "Report", "Reports", "News", "Analysis",
    }
    filtered = [w for w in words if w not in stopwords and len(w) > 2]
    counted = Counter(filtered).most_common(max_topics)
    return [topic for topic, _ in counted]

def _item_title(item):
    if isinstance(item, dict):
        return str(item.get("title", "") or "")
    return str(getattr(item, "title", "") or "")

def _item_url(item):
    if isinstance(item, dict):
        return str(item.get("url", "") or "")
    return str(getattr(item, "url", "") or "")

def _item_source(item):
    if isinstance(item, dict):
        return str(item.get("source", "") or "unknown")
    return str(getattr(item, "source", "") or "unknown")

def _item_published_dt(item):
    if isinstance(item, dict):
        val = item.get("published_dt", item.get("published"))
        if isinstance(val, datetime):
            return val if val.tzinfo else val.replace(tzinfo=timezone.utc)
        try:
            parsed = parsedate_to_datetime(str(val or "").strip())
            return parsed if parsed.tzinfo else parsed.replace(tzinfo=timezone.utc)
        except (TypeError, ValueError):
            pass
        try:
            parsed = datetime.fromisoformat(str(val or "").strip().replace("Z", "+00:00"))
            return parsed if parsed.tzinfo else parsed.replace(tzinfo=timezone.utc)
        except (TypeError, ValueError):
            return None
    val2 = getattr(item, "published_dt", None)
    if isinstance(val2, datetime):
        return val2 if val2.tzinfo else val2.replace(tzinfo=timezone.utc)
    return None

def _format_age(published_dt, now=None):
    if published_dt is None:
        return "unknown age"
    ref = now if isinstance(now, datetime) else datetime.now(timezone.utc)
    if ref.tzinfo is None:
        ref = ref.replace(tzinfo=timezone.utc)
    dt = published_dt if published_dt.tzinfo else published_dt.replace(tzinfo=timezone.utc)
    secs = max((ref - dt).total_seconds(), 0)
    if secs < 3600:
        return f"{max(int(secs // 60), 1)}m ago"
    if secs < 86400:
        return f"{int(secs // 3600)}h ago"
    return f"{int(secs // 86400)}d ago"

def _annotate_news_item(item, now=None):
    """Lite per-item enrichment: domain, tier, sentiment/confidence, age."""
    title = _item_title(item)
    url = _item_url(item)
    source = _item_source(item)
    try:
        domain = (urlparse(url).netloc or "").lower().strip()
        domain = domain.removeprefix("www.")
        domain = domain or "unknown"
    except Exception:
        domain = "unknown"
    try:
        tier = source_tier(source, url)
    except Exception:
        tier = 3
    low = title.lower()
    pos = sum(1 for kw in _POS_KW if kw in low)
    neg = sum(1 for kw in _NEG_KW if kw in low)
    total = pos + neg
    if total == 0:
        sentiment = "NEUTRAL"
        confidence = 0.0
    elif pos > neg:
        sentiment = "POSITIVE"
        confidence = abs(pos - neg) / total
    elif neg > pos:
        sentiment = "NEGATIVE"
        confidence = abs(pos - neg) / total
    else:
        sentiment = "NEUTRAL"
        confidence = 0.0
    pub_dt = _item_published_dt(item)
    age = _format_age(pub_dt, now)
    return {
        "domain": domain, "tier": tier, "sentiment": sentiment,
        "confidence": round(float(confidence), 4), "age": age, "published_dt": pub_dt,
    }

def format_headline(item, now=None):
    """One-line headline: title (domain, tierN, SENTIMENT conf, age)."""
    ann = _annotate_news_item(item, now)
    title = _item_title(item).strip()
    return f"{title} ({ann['domain']}, tier{ann['tier']}, {ann['sentiment']} {ann['confidence']:.2f}, {ann['age']})"

def _sort_tier_recency(items):
    def _key(it):
        ann = _annotate_news_item(it)
        dt = ann.get("published_dt")
        ts = dt.timestamp() if isinstance(dt, datetime) else 0.0
        return (int(ann.get("tier", 3)), -ts)
    return sorted(items, key=_key)

def news_headlines_block(news_by_symbol, per_symbol=3, now=None):
    """Headline block owned by this module: tier-then-recency, capped, URL kept."""
    per_symbol = max(1, min(int(per_symbol or 3), 3))
    lines = []
    for sym in sorted((news_by_symbol or {}).keys()):
        entries = list((news_by_symbol or {}).get(sym) or [])
        entries = [e for e in entries if _item_url(e).strip()]
        if not entries:
            continue
        for item in _sort_tier_recency(entries)[:per_symbol]:
            lines.append(f"- {sym}: {format_headline(item, now)} -- {_item_url(item).strip()}")
    return "\n".join(lines) if lines else "None"

def symbol_sentiment_line(symbol, items):
    """One-line sentiment for prompt injection.

    Example: Sentiment: POSITIVE 72 (5+/1-, topics: Blackwell, guidance).
    """
    norm = []
    datetime.now(timezone.utc)
    for it in items or []:
        if isinstance(it, NewsItem):
            norm.append(it)
        elif isinstance(it, dict):
            # Phase 5: undated items must not borrow "now" (that would fake
            # freshness); they are excluded from sentiment aggregation.
            dt = _item_published_dt(it)
            if dt is None:
                continue
            norm.append(
                NewsItem(
                    title=str(it.get("title", "")), url=str(it.get("url", "")),
                    source=str(it.get("source", "unknown")), published_dt=dt,
                    published_str=dt.date().isoformat(),
                    relevance_score=int(it.get("relevance_score", 0) or 0),
                    content_hash=str(it.get("content_hash", "")),
                    query=str(it.get("query", "")),
                )
            )
    agg = analyze_news_sentiment(norm)
    topics = agg.get("key_topics", []) or []
    topics_s = ", ".join(topics) if topics else "n/a"
    try:
        score_n = round(float(agg.get("score", 50)))
    except (TypeError, ValueError):
        score_n = 50
    return (
        f"Sentiment: {agg.get('sentiment', 'NEUTRAL')} {score_n} "
        f"({agg.get('positive_signals', 0)}+/{agg.get('negative_signals', 0)}-, topics: {topics_s})"
    )

def news_items_to_dict(items):
    """Convert NewsItem list to dict for JSON serialization (enriched)."""
    out = []
    for item in items:
        ann = _annotate_news_item(item)
        out.append(
            {
                "title": item.title, "url": item.url, "source": item.source,
                "published": item.published_str,
                "published_dt": item.published_dt.isoformat(),
                "relevance_score": item.relevance_score,
                "content_hash": item.content_hash, "query": item.query,
                "domain": ann["domain"], "tier": ann["tier"],
                "item_sentiment": ann["sentiment"],
                "item_confidence": ann["confidence"], "age": ann["age"],
            }
        )
    return out

def source_tier(source, url=""):
    """Quality tier: 0 official IR/regulatory/exchange, 1 wire, 2 pub, 3 other."""
    global _OFFICIAL_RE
    if _OFFICIAL_RE is None:
        _OFFICIAL_RE = re.compile(
            r"investor.?relations|\bir\b|sec\.gov|exchange|regulatory|regulatory filing", re.IGNORECASE)
    s = (source or "").strip()
    if _OFFICIAL_RE.search(f"{s} {url or ''}"):
        return 0
    if s.upper() in _TIER_1_SOURCES:
        return 1
    if s and s.lower() not in ("unknown", "google news"):
        return 2
    return 3

def canonical_url(url):
    """Canonical URL for dedupe: lowercase scheme/host/path, no query/fragment."""
    from urllib.parse import urlparse
    try:
        parts = urlparse((url or "").strip())
        if not parts.scheme.startswith("http") or not parts.netloc:
            return ""
        return f"{parts.scheme.lower()}://{parts.netloc.lower()}{parts.path.rstrip('/') or '/'}"
    except Exception:
        return ""

def news_dedupe_key(title, publisher, pub_date, url=None):
    """Dedupe key: canonical URL when available, else title+publisher+date."""
    curl = canonical_url(url)
    if curl:
        return f"url:{curl}"
    norm = lambda v: re.sub(r"\s+", " ", str(v or "").strip().lower())
    return f"meta:{norm(title)}|{norm(publisher)}|{norm(pub_date)}"

def _is_index_clickbait(title):
    global _INDEX_CLICKBAIT_RE
    if _INDEX_CLICKBAIT_RE is None:
        _INDEX_CLICKBAIT_RE = re.compile(
            r"s&\s?p\s*500|\bspy\b|\bvoo\b|\bqqq\b|dow\s*jones|index\s*(fund|etf)", re.IGNORECASE)
    return bool(_INDEX_CLICKBAIT_RE.search(title or ""))

def _record_published_dt(record):
    """Parse a fetched record publication time (datetime or ISO string)."""
    val = (record or {}).get("published_dt", (record or {}).get("published"))
    if isinstance(val, datetime):
        return val if val.tzinfo else val.replace(tzinfo=timezone.utc)
    try:
        parsed = parsedate_to_datetime(str(val or "").strip())
        return parsed if parsed.tzinfo else parsed.replace(tzinfo=timezone.utc)
    except (TypeError, ValueError):
        pass
    try:
        parsed = datetime.fromisoformat(str(val or "").strip().replace("Z", "+00:00"))
        return parsed if parsed.tzinfo else parsed.replace(tzinfo=timezone.utc)
    except (TypeError, ValueError):
        return None

def _strip_url(url: str) -> str:
    """Drop query string and fragment (tracking params, exfil channels)."""
    try:
        text = str(url or "").strip()
        text = text.split("#", 1)[0].split("?", 1)[0].strip()
        return text
    except Exception:
        return ""

def sanitize_news_item(title: str, url: str, source: str = "") -> dict:
    """Scrub one scraped news item before it reaches model/state/logs.

    - Strips zero-width characters (hidden-text channel).
    - Drops URL query strings and fragments.
    - Detects prompt-injection shapes; suspected items return NO verbatim
      text (only a hash), and callers must drop them, never store them.
    Pure; never raises.
    """
    import hashlib

    out = {"title": "", "url": "", "source_id": "", "injection_suspected": False,
           "text_hash": ""}
    try:
        raw_title = str(title or "")
        raw_url = str(url or "")
        out["text_hash"] = hashlib.sha256(
            (raw_title + "\n" + raw_url).encode("utf-8", "replace")).hexdigest()[:16]
        clean = _ZERO_WIDTH_RE.sub("", raw_title).strip()
        suspected = any(re.search(pat, clean) for pat in _INJECTION_RES)
        if not suspected and _BASE64_BLOB_RE.match(clean):
            suspected = True
        out["injection_suspected"] = bool(suspected)
        if suspected:
            return out
        out["title"] = clean
        out["url"] = _strip_url(raw_url)
        out["source_id"] = re.sub(r"[^a-z0-9]+", "-",
                                  str(source or "unknown").strip().lower()).strip("-")
        return out
    except Exception:
        return out

def _record_links(
    title,
    symbol_key,
    owned,
    constituents,
    watchlist,
    earnings,
    names,
):
    """Held exposures a record links to (explicit references only).

    Returns a set of (ticker, quality) tuples where quality is:
      - "direct": company name confirmed in the title (or symbol key exact match
        for a long ticker), OR
      - "indirect": only a symbol substring match (query association, not
        company evidence), OR
      - "macro": macro bucket (SPY/BTC/TRUMP) without a held link.
    Single-letter tickers (C, O) link via symbol key only, never title scan.
    """
    links: set[tuple[str, str]] = set()
    key = (symbol_key or "").strip().upper()
    universe = set(owned) | set(constituents) | set(watchlist) | set(earnings)
    upper_title = (title or "").upper()
    if key and key in universe and len(key) != 2:
        # Symbol-key match is DIRECT only when the company name also appears
        # in the title, OR the ticker is long/unambiguous (>= 6 chars).
        # Otherwise it is a query association, not company evidence.
        company = (names or {}).get(key, "")
        names_provided = bool(names)
        if (not names_provided) or (company and len(str(company)) >= 5 and str(company).upper() in upper_title) or len(key) >= 6:
            links.add((key, "direct"))
        else:
            links.add((key, "indirect"))
    for disp in universe:
        if len(disp) <= 2:
            continue  # never bare-title-scan short tickers (C, O, AI, ...)
        if re.search(r"\b" + re.escape(disp) + r"\b", upper_title):
            # Symbol substring match: direct only if the company name also
            # appears (or the symbol is long enough to be unambiguous).
            company = (names or {}).get(disp, "")
            if (not (names or {})) or (company and len(str(company)) >= 5 and str(company).upper() in upper_title):
                links.add((disp, "direct"))
            else:
                links.add((disp, "indirect"))
    for disp, company in (names or {}).items():
        if disp in universe and company and len(str(company)) >= 5 \
                and str(company).upper() in upper_title:
            links.add((disp, "direct"))
    return links

def filter_decision_news(
    news_by_symbol,
    *,
    owned=None,
    constituents=None,
    watchlist=None,
    earnings=None,
    names=None,
    relevance_min=30,
    max_age_hours=48,
    now=None,
    macro_keys=("MACRO", "CRYPTO-MACRO", "TRUMP", "SPY", "BTC"),
    include_macro_unlinked=True,
    min_tier_for_unlinked=1,
    stats: dict | None = None,
):
    """Central decision-news filter for the daily brief.

    Phase 5 policy: decision-relevant items are at most 48h old. Keeps fetched
    records newer than max_age_hours tied to an owned position, a held PIE
    constituent, a watchlist candidate, or an earnings event. Older materials
    belong to explicitly labelled BACKGROUND sets (see research.corpus).
    Macro records (SPY, BTC, TRUMP) are included even without held links
    if from tier 0-1 sources (official/wire).

    When ``stats`` is given, it is filled with per-stage dropout counts
    (input/title_url/relevance/age/link/output) so runs can log exactly
    where candidate news is rejected.
    """
    owned = {str(x).strip().upper() for x in (owned or set()) if x}
    constituents = {str(x).strip().upper() for x in (constituents or set()) if x}
    watchlist = {str(x).strip().upper() for x in (watchlist or set()) if x}
    earnings = {str(x).strip().upper() for x in (earnings or set()) if x}
    held = set(owned) | set(constituents)
    now_utc = now if isinstance(now, datetime) else datetime.now(timezone.utc)
    if now_utc.tzinfo is None:
        now_utc = now_utc.replace(tzinfo=timezone.utc)
    if isinstance(news_by_symbol, dict):
        flat = [(k, r) for k, recs in news_by_symbol.items() for r in (recs or [])]
    else:
        flat = [(r.get("symbol_key", r.get("symbol", "")), r) for r in (news_by_symbol or [])]

    best = {}
    _st = {"input": 0, "no_title_url": 0, "below_relevance": 0,
           "too_old": 0, "unlinked": 0, "kept": 0}
    for symbol_key, record in flat:
        if not isinstance(record, dict):
            continue
        _st["input"] += 1
        title = str(record.get("title", "") or "").strip()
        url = str(record.get("url", "") or "").strip()
        source = str(record.get("source", "") or "unknown").strip()
        if not title or not canonical_url(url):
            _st["no_title_url"] += 1
            continue
        # Security gate (T12): instruction-bearing items never reach the
        # model, brief, state or logs — only their hash is retained.
        _san = sanitize_news_item(title, url, source)
        if _san["injection_suspected"]:
            _st["quarantined"] = _st.get("quarantined", 0) + 1
            continue
        title, url = _san["title"], _san["url"]
        if not title or not url:
            _st["no_title_url"] += 1
            continue
        try:
            relevance = int(record.get("relevance_score", 0) or 0)
        except (TypeError, ValueError):
            relevance = 0
        if relevance < relevance_min:
            _st["below_relevance"] += 1
            continue
        pub_dt = _record_published_dt(record)
        if pub_dt is None or (now_utc - pub_dt) >= timedelta(hours=max_age_hours):
            _st["too_old"] += 1
            continue
        links = _record_links(title, symbol_key, owned, constituents, watchlist, earnings, names or {})
        # Phase 5: a query/symbol association alone is NOT direct company
        # evidence. Keep the item only when at least one link is "direct"
        # (company name in text) OR a macro unlinked exception applies.
        # Indirect-only items stay in background (link_quality preserved).
        _direct_links = {lk for lk in links if isinstance(lk, tuple) and lk[1] == "direct"}
        _indirect_links = {lk for lk in links if isinstance(lk, tuple) and lk[1] == "indirect"}
        _macro_links = {lk for lk in links if isinstance(lk, tuple) and lk[1] == "macro"}
        sym_upper = str(symbol_key or "").strip().upper()
        is_macro = sym_upper in macro_keys
        if not links and is_macro and include_macro_unlinked:
            tier = source_tier(source, url)
            if tier <= min_tier_for_unlinked:
                links = {(sym_upper, "macro")}
                _macro_links = links
            else:
                _st["unlinked"] += 1
                continue
        elif not links:
            _st["unlinked"] += 1
            continue
        # Drop weak matches: only indirect links and no macro exception.
        # Only applies when company names were provided for verification.
        if _indirect_links and not _direct_links and not _macro_links and (names or {}):
            # Check if any indirect link has a company name in the title
            _has_name_match = False
            for _lk in _indirect_links:
                _disp = _lk[0]
                _company = (names or {}).get(_disp, "")
                if _company and len(str(_company)) >= 5 and str(_company).upper() in title.upper():
                    _has_name_match = True
                    break
            if not _has_name_match:
                _st["unlinked"] += 1
                continue
        tier = source_tier(source, url)
        # Preserve link quality for the downstream brief.
        _link_quality = "direct" if _direct_links else ("indirect" if _indirect_links else "macro")
        key = news_dedupe_key(title, source, pub_dt.date().isoformat(), url)
        cand = {"title": title, "url": url, "source": source, "published_dt": pub_dt,
                "tier": tier, "links": sorted({lk[0] for lk in links}),
                "link_quality": _link_quality}
        prev = best.get(key)
        if prev is None or tier < prev["tier"] or (tier == prev["tier"] and pub_dt > prev["published_dt"]):
            best[key] = cand
    ranked = sorted(best.values(), key=lambda r: (r["tier"], -r["published_dt"].timestamp()))
    out = []
    for r in ranked:
        age_h = (now_utc - r["published_dt"]).total_seconds() / 3600.0
        age = f"{int(age_h)}h ago" if age_h >= 1 else f"{max(int(age_h * 60), 1)}m ago"
        linked = ", ".join(r["links"])
        if r["links"] and set(r["links"]) & set(earnings):
            why = f"Why it matters: earnings window approaching for {linked} held in the portfolio."
        elif len([t for t in r["links"] if t in held]) >= 2:
            why = f"Why it matters: broad-market development touching {linked} held positions."
        elif "MACRO" in r["links"]:
            why = "Why it matters: macro development relevant to portfolio positioning."
        else:
            why = f"Why it matters: directly references {linked} held in the portfolio."
        out.append({"title": r["title"], "url": r["url"], "source": r["source"],
                    "published": r["published_dt"].strftime("%Y-%m-%d %H:%M UTC"),
                    "age": age, "tier": r["tier"], "links": r["links"],
                    "link_quality": r.get("link_quality", "unconfirmed"),
                    "why": why})
    _st["kept"] = len(out)
    if stats is not None and isinstance(stats, dict):
        stats.update(_st)
    return out

def extract_catalysts(items, *, now=None, max_days: int = 120) -> list[dict]:
    """Explicit future dates in linked news titles, per ticker.

    V1 (informational only): turns "GTA VI Nov 19 release" linked to TTWO
    into {"ticker": "TTWO", "date": "2026-11-19", ...}. Year is explicit or
    inferred (this year when still ahead, else next). Past dates, missing
    dates and non-ticker links (MACRO) are skipped. Pure, never raises.
    """
    from datetime import date as _date
    from datetime import datetime as _dt

    try:
        today = (_dt.now(timezone.utc).date() if now is None
                 else (now.date() if isinstance(now, _dt) else now))
    except Exception:
        return []
    try:
        horizon = int(max_days)
    except (TypeError, ValueError):
        horizon = 120
    out: list[dict] = []
    seen: set[tuple[str, str]] = set()
    for item in items or []:
        try:
            if not isinstance(item, dict):
                continue
            title = str(item.get("title", "") or "")
            if not title:
                continue
            m = _CATALYST_RE.search(title)
            if not m:
                continue
            month = _CATALYST_MONTHS.get(str(m.group(1)).lower(), 0)
            day = int(m.group(2))
            year = int(m.group(3)) if m.group(3) else today.year
            try:
                event = _date(year, month, day)
            except ValueError:
                continue  # e.g. Feb 30
            if event < today and not m.group(3):
                try:
                    event = _date(year + 1, month, day)
                except ValueError:
                    continue
            delta = (event - today).days
            if delta < 0 or delta > horizon:
                continue
            for ticker in item.get("links", []) or []:
                tick = str(ticker or "").strip().upper()
                if not tick or tick == "MACRO":
                    continue
                if (tick, event.isoformat()) in seen:
                    continue
                seen.add((tick, event.isoformat()))
                out.append({"ticker": tick, "date": event.isoformat(),
                            "title": title,
                            "url": str(item.get("url", "") or "")})
        except Exception:
            continue
    out.sort(key=lambda e: (e["date"], e["ticker"]))
    return out

def score_feed_quality(items, now=None):
    """Re-score relevance with source tier weight, freshness decay and
    cross-source corroboration.

    Mutates ``relevance_score`` in place and returns ``items`` sorted by
    (score desc, published_dt desc). Never raises.
    """
    if not items:
        return items
    ref = now if isinstance(now, datetime) else datetime.now(timezone.utc)
    if ref.tzinfo is None:
        ref = ref.replace(tzinfo=timezone.utc)

    TIER_WEIGHT = {0: 1.25, 1: 1.15, 2: 1.0, 3: 0.85}

    buckets: dict[str, set[str]] = {}
    for it in items:
        dt = _item_published_dt(it)
        if not isinstance(dt, datetime):
            dt = ref
        if dt.tzinfo is None:
            dt = dt.replace(tzinfo=timezone.utc)
        key = news_dedupe_key(_item_title(it), _item_source(it), dt.date().isoformat(), _item_url(it))
        src = (_item_source(it) or "").strip().lower() or "unknown"
        buckets.setdefault(key, set()).add(src)

    for it in items:
        try:
            if isinstance(it, dict):
                base = int(it.get("relevance_score", 0) or 0)
            else:
                base = int(getattr(it, "relevance_score", 0) or 0)
        except (TypeError, ValueError):
            base = 0
        src = _item_source(it)
        url = _item_url(it)
        try:
            tier = int(source_tier(src, url))
        except Exception:
            tier = 3
        tw = TIER_WEIGHT.get(tier, 1.0)
        dt = _item_published_dt(it)
        if isinstance(dt, datetime):
            if dt.tzinfo is None:
                dt = dt.replace(tzinfo=timezone.utc)
            age_h = max((ref - dt).total_seconds() / 3600.0, 0.0)
        else:
            age_h = 24.0
            dt = ref
        freshness = max(0.3, 1.0 - age_h / 48.0)
        key = news_dedupe_key(_item_title(it), src, (dt.date().isoformat() if isinstance(dt, datetime) else ""), url)
        n_sources = len(buckets.get(key, {src.strip().lower() or "unknown"}))
        corroboration = 1.0 + 0.15 * max(0, n_sources - 1)
        if corroboration > 1.45:
            corroboration = 1.45
        new_score = int(round(base * tw * freshness * corroboration))
        if new_score > 100:
            new_score = 100
        if new_score < 0:
            new_score = 0
        try:
            if isinstance(it, dict):
                it["relevance_score"] = new_score
            else:
                it.relevance_score = new_score
        except Exception:
            pass

    def _keyfn(x):
        try:
            sc = int(x.get("relevance_score", 0) if isinstance(x, dict) else getattr(x, "relevance_score", 0) or 0)
        except (TypeError, ValueError):
            sc = 0
        dt = _item_published_dt(x)
        ts = 0.0
        if isinstance(dt, datetime):
            ts = (dt if dt.tzinfo else dt.replace(tzinfo=timezone.utc)).timestamp()
        return (sc, ts)

    items.sort(key=_keyfn, reverse=True)
    return items

