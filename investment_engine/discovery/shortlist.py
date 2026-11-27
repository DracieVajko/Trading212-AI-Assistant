"""Light Discovery 2 shortlist: score the tracked universe and pick a few symbols.

This module only decides *what to look at*. It never rates an entry, produces an
order or talks to a broker. Data comes from Yahoo spark (3 months of daily
closes, in batches of 20); every network or data failure degrades to fewer
candidates and is logged, never raised into the day-trader run.
"""

from __future__ import annotations

import json
import logging
import os
from collections.abc import Iterable, Mapping, Sequence
from datetime import datetime, timezone
from pathlib import Path
from typing import Any
from urllib.parse import quote

import requests

from investment_engine.day_trader.config import DayTraderConfig
from investment_engine.day_trader.state import read_json, write_json

from .universe import DEFAULT_CONFIG_PATH, build_tracked_universe, load_discovery_cfg

logger = logging.getLogger(__name__)

SPARK_BATCH_SIZE = 20
SPARK_RANGE = "3mo"
SPARK_INTERVAL = "1d"
YAHOO_HOSTS = (
    "https://query2.finance.yahoo.com",
    "https://query1.finance.yahoo.com",
)
MIN_CLOSES = 60
PRICE_FLOOR = 5.0
MIN_DOLLAR_VOLUME = 5_000_000.0
MOMENTUM_LOOKBACK = 20
# A 20-day gain of 10% is worth the full +2 momentum points.
MOMENTUM_FULL_SCORE_RETURN = 0.10
MAX_SCORE = 10.0
PATTERN_BONUS = 2.0


def _symbol(value: Any) -> str:
    """Normalise a display/Yahoo ticker to its uppercase comparison form."""
    return str(value or "").strip().upper()


def _yahoo_symbol(value: Any) -> str:
    """Yahoo uses dashes where display symbols use dots (BRK.B -> BRK-B)."""
    return _symbol(value).replace(".", "-")


def _as_float(value: Any) -> float | None:
    try:
        result = float(value)
    except (TypeError, ValueError):
        return None
    return result if result == result and result not in (float("inf"), float("-inf")) else None


def _spark_path(batch: Sequence[str]) -> str:
    symbols = quote(",".join(_yahoo_symbol(s) for s in batch), safe=",-")
    return (
        f"/v7/finance/spark?symbols={symbols}"
        f"&range={SPARK_RANGE}&interval={SPARK_INTERVAL}"
    )


def _parse_spark(doc: Any, wanted: Mapping[str, str]) -> dict[str, dict]:
    """Convert one spark answer to ``{our symbol: closes/liquidity dict}``."""
    spark = doc.get("spark") if isinstance(doc, dict) else None
    if not isinstance(spark, dict):
        raise ValueError("unexpected Yahoo spark response")

    out: dict[str, dict] = {}
    for item in spark.get("result") or []:
        if not isinstance(item, dict):
            continue
        responses = item.get("response") or []
        if not responses:
            continue
        result = responses[0] if isinstance(responses[0], dict) else {}
        meta = result.get("meta") if isinstance(result.get("meta"), dict) else {}
        yahoo = _symbol(item.get("symbol") or meta.get("symbol"))
        sym = wanted.get(yahoo, yahoo.replace("-", "."))
        quote_data = ((result.get("indicators") or {}).get("quote") or [{}])[0] or {}

        closes: list[float] = []
        for value in quote_data.get("close") or []:
            number = _as_float(value)
            if number is not None:
                closes.append(number)

        price = _as_float(meta.get("regularMarketPrice"))
        if price is None and closes:
            price = closes[-1]
        if price is None:
            price = 0.0

        volume = _as_float(meta.get("regularMarketVolume"))
        if volume is None:
            volumes = [
                v for v in (_as_float(x) for x in (quote_data.get("volume") or []))
                if v is not None
            ]
            volume = sum(volumes) / len(volumes) if volumes else 0.0
        out[sym] = {"closes": closes, "avg_dollar_volume": price * volume}

    error = spark.get("error")
    if error and not out:
        raise ValueError(f"Yahoo spark: {error.get('description') or error.get('code') or error}")
    return out


def _default_loader(batch: Sequence[str]) -> dict[str, dict]:
    """Fetch one spark batch. query2 first, query1 on any failure."""
    wanted = {_yahoo_symbol(s): _symbol(s) for s in batch}
    path = _spark_path(batch)
    last_error: Exception | None = None
    for host in YAHOO_HOSTS:
        try:
            response = requests.get(
                host + path,
                timeout=20,
                headers={"User-Agent": "Mozilla/5.0 (compatible; PortfolioAI/1.0)"},
            )
            response.raise_for_status()
            return _parse_spark(response.json(), wanted)
        except Exception as exc:
            last_error = exc
            logger.debug("shortlist: spark request to %s failed (%s)", host, type(exc).__name__)
    raise last_error or RuntimeError("spark request failed")


def load_closes(
    symbols: Sequence[str],
    loader=None,
) -> dict[str, dict]:
    """Fetch daily closes in spark batches of 20.

    ``loader`` is an optional injection seam: it receives a batch (list of
    symbols) and returns ``{symbol: {"closes": [...], "avg_dollar_volume": n}}``.
    A failing batch is logged and skipped; the remaining symbols are still
    returned.
    """
    requested: list[str] = []
    seen: set[str] = set()
    for item in symbols or []:
        sym = _symbol(item)
        if sym and sym not in seen:
            seen.add(sym)
            requested.append(sym)
    if not requested:
        return {}

    fetch = loader if loader is not None else _default_loader
    result: dict[str, dict] = {}
    for start in range(0, len(requested), SPARK_BATCH_SIZE):
        batch = requested[start:start + SPARK_BATCH_SIZE]
        try:
            fetched = fetch(list(batch)) or {}
        except Exception as exc:
            logger.warning(
                "shortlist: spark batch failed for %s (%s); skipping batch",
                ",".join(batch), type(exc).__name__,
            )
            continue
        for sym, data in (fetched or {}).items():
            key = _symbol(sym)
            if key not in seen or not isinstance(data, dict):
                continue
            closes: list[float] = []
            for value in data.get("closes") or []:
                number = _as_float(value)
                if number is not None:
                    closes.append(number)
            adv = _as_float(data.get("avg_dollar_volume")) or 0.0
            result[key] = {"closes": closes, "avg_dollar_volume": adv}
    return result


def score_symbol(
    symbol: str,
    data: dict,
    is_manual: bool,
    held: bool = False,
    pattern_hit: bool = False,
) -> dict:
    """Score one symbol from 3 months of closes (0..10), never raise.

    Weights: close > SMA50 +1.5, fast MA above slow MA +1.5, 20-day return
    scaled 0..+2 (10% gain = full marks), dollar volume >= 5M +1, scanner
    pattern hit +2. Rejects have score 0 and carry a machine-readable reason;
    a rejected manual ticker is still forced into the shortlist by
    :func:`select_shortlist`.
    """
    sym = _symbol(symbol)
    values = data if isinstance(data, dict) else {}
    closes: list[float] = []
    for value in values.get("closes") or []:
        number = _as_float(value)
        if number is not None:
            closes.append(number)

    def row(status: str, score: float, reasons: list[str], reason: str = "") -> dict:
        return {
            "symbol": sym,
            "score": round(max(0.0, min(MAX_SCORE, score)), 4),
            "max_score": MAX_SCORE,
            "status": status,
            "reason": reason,
            "reasons": reasons,
            "source": "manual" if is_manual else "automatic",
            "held": bool(held),
            "pattern_hit": bool(pattern_hit),
        }

    if len(closes) < MIN_CLOSES:
        return row("REJECT", 0.0, ["insufficient_data"], "insufficient_data")
    if closes[-1] < PRICE_FLOOR:
        return row("REJECT", 0.0, ["price_below_floor"], "price_below_floor")

    score = 0.0
    reasons: list[str] = []
    last = closes[-1]
    sma50 = sum(closes[-50:]) / 50
    sma20 = sum(closes[-MOMENTUM_LOOKBACK:]) / MOMENTUM_LOOKBACK

    if last > sma50:
        score += 1.5
        reasons.append("close_above_sma50")
    # Spark yields ~63 daily bars, so SMA200 is usually unavailable. Use the
    # longest available fast/slow pair (SMA20 vs SMA50) in that case.
    if len(closes) >= 200:
        fast_above_slow = sma50 > sum(closes[-200:]) / 200
    else:
        fast_above_slow = sma20 > sma50
    if fast_above_slow:
        score += 1.5
        reasons.append("trend")

    if len(closes) > MOMENTUM_LOOKBACK:
        baseline = closes[-MOMENTUM_LOOKBACK - 1]
        if baseline > 0:
            change = last / baseline - 1.0
            momentum = min(2.0, max(0.0, change / MOMENTUM_FULL_SCORE_RETURN * 2.0))
            if momentum > 0:
                score += momentum
                reasons.append("momentum")

    adv = _as_float(values.get("avg_dollar_volume")) or 0.0
    if adv >= MIN_DOLLAR_VOLUME:
        score += 1.0
        reasons.append("liquidity")

    if pattern_hit:
        score += PATTERN_BONUS
        reasons.append("pattern_hit")

    return row("OK", score, reasons)


def select_shortlist(
    scores: Sequence[dict],
    manual_tickers: Sequence[str],
    size: int,
    watchlist_limit: int,
) -> list[dict]:
    """Manual tickers first (forced), then the best automatic candidates.

    ``size`` caps automatic picks only. ``watchlist_limit`` caps the final
    list, but expands when the manual count is larger so a manual ticker is
    never dropped.
    """
    manual: list[str] = []
    manual_set: set[str] = set()
    for item in manual_tickers or []:
        sym = _symbol(item)
        if sym and sym not in manual_set:
            manual_set.add(sym)
            manual.append(sym)

    rows: dict[str, dict] = {}
    for item in scores or []:
        if not isinstance(item, dict):
            continue
        sym = _symbol(item.get("symbol"))
        if not sym:
            continue
        candidate = dict(item)
        candidate["symbol"] = sym
        candidate["source"] = "manual" if sym in manual_set else candidate.get("source", "automatic")
        existing = rows.get(sym)
        if existing is None or (sym in manual_set and existing.get("source") != "manual"):
            rows[sym] = candidate

    manual_rows: list[dict] = []
    for sym in manual:
        row = rows.get(sym)
        if row is None:
            row = {
                "symbol": sym, "score": 0.0, "status": "REJECT",
                "reason": "missing_data", "reasons": ["missing_data"],
                "source": "manual", "held": False, "pattern_hit": False,
            }
        row = dict(row)
        row["source"] = "manual"
        manual_rows.append(row)

    automatic = [
        row for sym, row in rows.items()
        if sym not in manual_set and row.get("status", "OK") == "OK"
    ]
    automatic.sort(key=lambda r: (-(_as_float(r.get("score")) or 0.0), r["symbol"]))

    try:
        limit = max(1, int(watchlist_limit or 20))
    except (TypeError, ValueError):
        limit = 20
    if len(manual_rows) > limit:
        logger.warning(
            "shortlist: manual tickers (%d) exceed watchlist_limit (%d); expanding limit",
            len(manual_rows), limit,
        )
        limit = len(manual_rows)

    auto_target = max(0, int(size or 0))
    selected = list(manual_rows)
    auto_added = 0
    for row in automatic:
        if auto_added >= auto_target or len(selected) >= limit:
            break
        selected.append(row)
        auto_added += 1
    return selected


def write_shortlist(state_root: str | Path, rows: list[dict], size: int) -> Path:
    """Write ``<state_root>/trader/discovery_shortlist.json`` and return its path."""
    from investment_engine.day_trader.state import ensure_state_root

    root = ensure_state_root(state_root)
    path = root / "trader" / "discovery_shortlist.json"
    write_json(path, {
        "generated_at": datetime.now(timezone.utc).isoformat(),
        "size": int(size),
        "tickers": list(rows),
    })
    return path


def _load_day_trader_config() -> DayTraderConfig:
    """Read day-trader settings from the local (non-secret) portfolio config."""
    raw: Any = {}
    try:
        raw = json.loads(DEFAULT_CONFIG_PATH.read_text(encoding="utf-8"))
    except (OSError, UnicodeError, json.JSONDecodeError):
        pass
    settings = raw.get("settings") if isinstance(raw, dict) else None
    settings = settings if isinstance(settings, dict) else {}
    return DayTraderConfig.from_mapping(settings.get("day_trader") or {})


def _atomic_write_json(path: Path, payload: Any) -> None:
    """Replace a JSON file without ever leaving a half-written watchlist."""
    path.parent.mkdir(parents=True, exist_ok=True)
    tmp = path.with_name(path.name + ".tmp")
    tmp.write_text(json.dumps(payload, indent=2, ensure_ascii=False, default=str), encoding="utf-8")
    os.replace(tmp, path)


def apply_shortlist_to_watchlist(
    state_root: str | Path,
    discovery_cfg: Mapping[str, Any] | None = None,
    held: Iterable[str] = (),
    portfolio_symbols: Iterable[str] | None = None,
    *,
    config: DayTraderConfig | None = None,
    loader=None,
) -> dict[str, Any]:
    """Replace ``trader/watchlist.json`` hits with the Discovery 2 shortlist.

    ``config`` and ``loader`` are optional injection seams for tests/callers;
    production uses the local portfolio config and the default spark loader.
    Any failure is logged and leaves the scanner watchlist untouched (fail
    open to today's behaviour).
    """
    root = Path(state_root)
    path = root / "trader" / "watchlist.json"
    current = read_json(path, {})
    if not isinstance(current, dict):
        current = {}
    existing_hits = [
        h for h in (current.get("hits") or [])
        if isinstance(h, dict) and h.get("symbol")
    ] if isinstance(current.get("hits"), list) else []
    existing_symbols = [_symbol(h["symbol"]) for h in existing_hits]

    try:
        cfg = dict(load_discovery_cfg())
        if discovery_cfg:
            cfg.update(discovery_cfg)
        if not cfg.get("enabled", True):
            return {"applied": False, "symbols": existing_symbols, "reason": "disabled"}

        dt_config = config if config is not None else _load_day_trader_config()
        manual: list[str] = []
        manual_set: set[str] = set()
        for item in cfg.get("manual_tickers") or []:
            sym = _symbol(item)
            if sym and sym not in manual_set:
                manual_set.add(sym)
                manual.append(sym)

        universe = build_tracked_universe(
            dt_config,
            discovery_cfg=cfg,
            portfolio_symbols=portfolio_symbols,
        )
        data = load_closes(universe, loader=loader)
        held_set = {_symbol(s) for s in (held or [])}
        hit_set = set(existing_symbols)
        scores = [
            score_symbol(
                sym,
                data.get(sym, {}),
                sym in manual_set,
                held=sym in held_set,
                pattern_hit=sym in hit_set,
            )
            for sym in universe
        ]
        size = int(cfg.get("shortlist_size") or 8)
        rows = select_shortlist(scores, manual, size, dt_config.watchlist_limit)
        if not rows:
            logger.warning("shortlist: no candidates; keeping scanner watchlist")
            return {"applied": False, "symbols": existing_symbols, "reason": "no_candidates"}

        write_shortlist(root, rows, size)

        old_by_symbol: dict[str, dict] = {}
        for hit in existing_hits:
            key = _symbol(hit["symbol"])
            old_by_symbol.setdefault(key, hit)
        new_hits: list[dict] = []
        for row in rows:
            sym = row["symbol"]
            hit = dict(old_by_symbol.get(sym, {}))
            hit["symbol"] = sym
            hit.update({
                "score": row.get("score"),
                "status": row.get("status"),
                "reason": row.get("reason", ""),
                "reasons": list(row.get("reasons") or []),
                "source": row.get("source"),
                "held": bool(row.get("held")),
                "pattern_hit": bool(row.get("pattern_hit")),
            })
            new_hits.append(hit)

        updated = dict(current)
        updated["hits"] = new_hits
        updated["symbols"] = [row["symbol"] for row in rows]
        _atomic_write_json(path, updated)
        return {"applied": True, "symbols": list(updated["symbols"]), "reason": "ok"}
    except Exception as exc:
        logger.warning(
            "shortlist: apply failed (%s: %s); keeping scanner watchlist",
            type(exc).__name__, str(exc)[:200],
        )
        return {
            "applied": False,
            "symbols": existing_symbols,
            "reason": f"{type(exc).__name__}: {exc}"[:200],
        }
