"""universe.py — Build stock universe for discovery.

Fetches S&P 500 (and optionally Nasdaq-100) tickers from Wikipedia.
Falls back to a hardcoded list if network is unavailable.
"""

from __future__ import annotations

import json
import logging
from pathlib import Path
from typing import TYPE_CHECKING, Any, Iterable, List, Mapping, Set

if TYPE_CHECKING:
    from investment_engine.day_trader.config import DayTraderConfig

logger = logging.getLogger(__name__)

# Local (gitignored) config; never a secret file. Production reads only the
# settings.discovery2 section from it.
DEFAULT_CONFIG_PATH = Path(__file__).resolve().parents[2] / "portfolio_config.json"

_DISCOVERY2_DEFAULTS: dict[str, Any] = {
    "enabled": True,
    "shortlist_size": 8,
    "sector_etfs_enabled": True,
    "manual_tickers": [],
}


def _fresh_discovery2_defaults() -> dict[str, Any]:
    """Return a new mutable defaults dict (no shared nested list)."""
    return {**_DISCOVERY2_DEFAULTS, "manual_tickers": []}

# Fallback universe (top 50 liquid US stocks) — used when Wikipedia is unreachable
_FALLBACK_UNIVERSE = [
    "AAPL", "MSFT", "NVDA", "AMZN", "GOOGL", "META", "TSLA", "BRK-B", "AVGO", "JPM",
    "LLY", "V", "UNH", "XOM", "MA", "JNJ", "PG", "HD", "MRK", "COST",
    "ABBV", "CVX", "BAC", "KO", "PEP", "ADBE", "WMT", "CRM", "MCD", "NFLX",
    "TMO", "ACN", "ABT", "LIN", "DHR", "ORCL", "TXN", "NEE", "PM", "CAT",
    "RTX", "UPS", "LOW", "INTU", "AMGN", "IBM", "GS", "BLK", "ISRG", "MDT",
]

# EU stocks (liquid EU listings) — for international diversification
_EU_UNIVERSE = [
    "EXI2.DE", "VWCE.DE", "VWS.CO", "IBE.MC", "RWE.DE", "ENR.DE", "LOM.DE", "SAP.DE",
    "ASML.AS", "MC.PA", "TTE.PA", "SIE.DE", "AIR.PA", "BNP.PA", "ADYEN.AS", "DSY.PA",
    "RI.PA", "SU.PA", "OR.PA", "SAF.PA", "VIV.PA", "ORANGE.PA", "DG.PA", "CAP.PA",
    "UG.PA", "RMS.PA", "KER.PA", "STLA.PA", "VIV.PA", "MGGT.L", "HSBA.L", "HSBA.L",
    "BP.L", "AZN.L", "GSK.L", "VOD.L", "BT-A.L", "VOD.L", "TSCO.L", "SGE.L",
    "BARC.L", "LSEG.L", "HSBA.L", "UBSG.SW", "ZURN.SW", "NESN.SW", "ROG.SW",
    "NOVN.SW", "LONN.SW", "UBSG.SW", "ZURN.SW", "ADEN.SW", "SWX.SW",
]

# EU/China ETFs and major international ETFs
_ETF_UNIVERSE = [
    "VWCE.DE", "IWDA.L", "VUAA.L", "VUSA.L", "VUAG.L", "EQQQ.L", "VUAG.L",
    "CSPX.L", "VUAG.L", "VUSA.L", "VUAG.L", "EQQQ.L", "VWRA.L", "VWRL.L",
    "VWRA.L", "VWRL.L", "IWDA.L", "EIMI.L", "VUAG.L", "VUSA.L", "VUAG.L",
    "IWDA.L", "VWRA.L", "VWRL.L",
]

# Chinese stocks (liquid US/EU listings)
_CHINA_UNIVERSE = [
    "BABA", "JD", "PDD", "NIO", "BIDU", "TCEHY", "0700.HK", "9988.HK",
    "3690.HK", "2318.HK", "1398.HK", "2318.HK", "939.HK", "1398.HK",
    "0700.HK", "9988.HK", "3690.HK", "2318.HK", "1398.HK", "939.HK",
]

# Sector ETF bundle for Discovery 2. Grouped by theme but exposed as one flat
# list; EXI2.DE already lives in _EU_UNIVERSE and stays there.
SECTOR_ETF_UNIVERSE: list[str] = [
    # technology
    "SMH", "XLK", "VGT", "QQQ",
    # fuels / oil
    "XLE", "VDE", "XOP",
    # electricity / utilities
    "XLU", "VPU",
    # pharma
    "XLV", "XPH", "PJP",
    # defense
    "ITA", "SHLD",
    # global
    "VWCE.DE", "IWDA.L", "VWRA.L", "EIMI.L", "SPY",
]


def _fetch_sp500() -> list[str]:
    """Fetch S&P 500 tickers from Wikipedia. Returns empty list on failure."""
    try:
        import io
        import pandas as pd
        import requests
        url = "https://en.wikipedia.org/wiki/List_of_S%26P_500_companies"
        headers = {"User-Agent": "Mozilla/5.0 (compatible; PortfolioAI/1.0)"}
        html = requests.get(url, headers=headers, timeout=20).text
        tables = pd.read_html(io.StringIO(html))
        if tables and len(tables) > 0:
            df = tables[0]
            tickers = df["Symbol"].tolist() if "Symbol" in df.columns else []
            # Clean: replace dots with dashes (BRK.B -> BRK-B)
            tickers = [str(t).replace(".", "-").strip() for t in tickers if t]
            logger.info("universe: fetched %d S&P 500 tickers from Wikipedia", len(tickers))
            return tickers
    except Exception as exc:
        logger.warning("universe: Wikipedia S&P 500 fetch failed: %s", type(exc).__name__)
    return []


def _fetch_nasdaq100() -> list[str]:
    """Fetch Nasdaq-100 tickers from Wikipedia. Returns empty list on failure."""
    try:
        import io
        import pandas as pd
        import requests
        url = "https://en.wikipedia.org/wiki/Nasdaq-100"
        headers = {"User-Agent": "Mozilla/5.0 (compatible; PortfolioAI/1.0)"}
        html = requests.get(url, headers=headers, timeout=20).text
        tables = pd.read_html(io.StringIO(html))
        if tables:
            for t in tables:
                if "Ticker" in t.columns:
                    tickers = t["Ticker"].tolist()
                    tickers = [str(t).replace(".", "-").strip() for t in tickers if t]
                    logger.info("universe: fetched %d Nasdaq-100 tickers", len(tickers))
                    return tickers
    except Exception as exc:
        logger.warning("universe: Wikipedia Nasdaq-100 fetch failed: %s", type(exc).__name__)
    return []


def build_universe(
    include_sp500: bool = True,
    include_nasdaq100: bool = False,
    include_eu: bool = True,
    include_china: bool = True,
    include_etfs: bool = True,
    min_market_cap: float = 1e9,
    exclude_tickers: set[str] | None = None,
) -> list[str]:
    """Build a deduplicated list of tickers for discovery screening.

    Args:
        include_sp500: Include S&P 500 constituents.
        include_nasdaq100: Include Nasdaq-100 constituents.
        include_eu: Include EU stocks (Germany, France, Spain, etc.).
        include_china: Include Chinese stocks (US/EU listings).
        include_etfs: Include major ETFs (VWCE, SPY, QQQ, etc.).
        min_market_cap: Minimum market cap filter (best-effort, requires yfinance).
        exclude_tickers: Tickers to exclude (e.g., already held).

    Returns:
        List of unique ticker symbols.
    """
    exclude = {t.upper() for t in (exclude_tickers or set())}
    universe: set[str] = set()

    if include_sp500:
        sp500 = _fetch_sp500()
        if sp500:
            universe.update(sp500)
        else:
            universe.update(_FALLBACK_UNIVERSE)

    if include_nasdaq100:
        ndx = _fetch_nasdaq100()
        if ndx:
            universe.update(ndx)

    if include_eu:
        universe.update(_EU_UNIVERSE)

    if include_china:
        universe.update(_CHINA_UNIVERSE)

    if include_etfs:
        universe.update(_ETF_UNIVERSE)

    # Remove excluded
    universe -= exclude

    # Sort for deterministic order
    result = sorted(universe)
    logger.info(
        "universe: built %d tickers (sp500=%s, ndx=%s, eu=%s, china=%s, etfs=%s, excluded=%d)",
        len(result), include_sp500, include_nasdaq100, include_eu, include_china,
        include_etfs, len(exclude),
    )
    return result


def load_discovery_cfg(path: str | Path | None = None) -> dict[str, Any]:
    """Load ``settings.discovery2`` from a local portfolio_config.json.

    This is the production-side reader; it deliberately has no dependency on
    ``scripts/``. A missing, unreadable or malformed file yields safe defaults
    so a local config problem never blocks a run. Only the four known keys are
    returned; unrelated settings are ignored (and never written back).
    """
    cfg = _fresh_discovery2_defaults()
    target = Path(path) if path is not None else DEFAULT_CONFIG_PATH
    try:
        raw = json.loads(target.read_text(encoding="utf-8"))
    except (OSError, UnicodeError, json.JSONDecodeError) as exc:
        logger.debug(
            "discovery2: cannot read %s (%s); using defaults", target, type(exc).__name__
        )
        return cfg

    settings = raw.get("settings") if isinstance(raw, dict) else None
    d2 = settings.get("discovery2") if isinstance(settings, dict) else None
    if not isinstance(d2, dict):
        return cfg

    if "enabled" in d2:
        cfg["enabled"] = bool(d2["enabled"])
    if "shortlist_size" in d2:
        try:
            size = int(d2["shortlist_size"])
        except (TypeError, ValueError):
            size = 0
        if size > 0:
            cfg["shortlist_size"] = size
    if "sector_etfs_enabled" in d2:
        cfg["sector_etfs_enabled"] = bool(d2["sector_etfs_enabled"])
    if isinstance(d2.get("manual_tickers"), list):
        manual: list[str] = []
        seen: set[str] = set()
        for item in d2["manual_tickers"]:
            sym = str(item).strip().upper()
            if sym and sym not in seen:
                seen.add(sym)
                manual.append(sym)
        cfg["manual_tickers"] = manual
    return cfg


def _safe_display(symbol: str) -> str:
    try:
        from investment_engine.portfolio.symbols import to_display_symbol
        return to_display_symbol(symbol)
    except Exception:
        return str(symbol).split("_")[0].upper()


def _safe_yahoo(symbol: str, display: str) -> str | None:
    try:
        from investment_engine.portfolio.symbols import to_yahoo_symbol
        return to_yahoo_symbol(symbol, display)
    except Exception:
        return None


def build_tracked_universe(
    config: "DayTraderConfig",
    discovery_cfg: Mapping[str, Any] | None = None,
    portfolio_symbols: Iterable[str] | None = None,
) -> list[str]:
    """Build the single tracked universe shared by Discovery 2 and day trader.

    Reserved entries — manual tickers and, when enabled, the sector ETF bundle
    — are added first and are never excluded by automatic sources. Extras,
    portfolio holdings and automatic sources then fill the remaining slots up
    to ``config.universe.max_symbols``. If the reserved set itself is larger
    than the cap, the effective cap expands to the reserved count and a
    warning is logged. ``discovery_cfg`` is optional: when omitted, the local
    config (or its safe defaults) is used, so existing day-trader call sites
    keep working without changes.
    """
    cfg = load_discovery_cfg() if discovery_cfg is None else discovery_cfg

    ordered: list[str] = []
    seen: set[str] = set()

    def add(sym: Any) -> None:
        if sym is None:
            return
        s = str(sym).strip()
        if not s:
            return
        key = s.upper()
        if key in seen:
            return
        seen.add(key)
        ordered.append(s)

    # 1) reserved entries: user-managed manual tickers and the sector ETF
    # bundle. They lead the list so a large automatic fetch cannot push them
    # past the cap.
    for sym in cfg.get("manual_tickers", []) or []:
        add(sym)
    if cfg.get("sector_etfs_enabled", True):
        for sym in SECTOR_ETF_UNIVERSE:
            add(sym)
    reserved_count = len(ordered)

    # 2) explicit extras (ETFs, EU, China, etc.).
    for sym in config.universe.extra_symbols or []:
        add(sym)

    # 3) portfolio holdings (converted to Yahoo symbols).
    if config.universe.include_portfolio and portfolio_symbols:
        for sym in portfolio_symbols:
            if not sym:
                continue
            display = _safe_display(str(sym))
            yahoo = _safe_yahoo(str(sym), display)
            add(yahoo or display)

    # 4) automatic sources (S&P 500 / Nasdaq-100 + bundled EU/China/ETF lists).
    if config.universe.include_sp500 or config.universe.include_nasdaq100:
        try:
            for sym in build_universe(
                include_sp500=config.universe.include_sp500,
                include_nasdaq100=config.universe.include_nasdaq100,
            ):
                add(sym)
        except Exception as exc:
            logger.warning("Universe fetch failed: %s", type(exc).__name__)

    cap = max(1, int(config.universe.max_symbols or 500))
    if reserved_count > cap:
        logger.warning(
            "discovery2: reserved tickers (%d) exceed max_symbols (%d); expanding cap",
            reserved_count, cap,
        )
        cap = reserved_count
    return ordered[:cap]
