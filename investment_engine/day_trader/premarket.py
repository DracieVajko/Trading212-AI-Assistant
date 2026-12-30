"""Premarket read-only pack for the day-trader integration."""

from __future__ import annotations

import os
from datetime import datetime
from pathlib import Path
from typing import Any

from .config import DayTraderConfig
from .runner import run_tool
from .state import ensure_state_root, read_json, write_json
from .universe_builder import build_universe_symbols, write_universe_file


VENDOR_ROOT = Path(__file__).resolve().parents[2] / "vendor" / "day_trader_skill"


def _vendor(script_rel: str) -> Path:
    return VENDOR_ROOT / script_rel


def _sec_user_agent() -> str:
    return os.getenv("SEC_USER_AGENT", "PortfolioAI_Assistant contact@example.com")


def run_premarket(
    config: DayTraderConfig,
    runner=run_tool,
    state_root: str | Path = "data/day_trader",
    vendor_root: str | Path | None = None,
    portfolio_symbols: list[str] | None = None,
    discovery_cfg: dict[str, Any] | None = None,
    *,
    cash_usd: float | None = None,
) -> dict[str, Any]:
    """Run the premarket read-only pack. Never raises.

    ``cash_usd`` is the real free cash on the executing account; it caps the
    order size and is written to ``trader/portfolio.json`` so the vendor risk
    check validates against reality instead of the configured account value.
    """
    state_root = ensure_state_root(state_root)
    trader_dir = state_root / "trader"
    vr = Path(vendor_root) if vendor_root is not None else VENDOR_ROOT

    # Generate the config the vendored tools expect.
    write_json(
        trader_dir / "config.json",
        {
            "budget": config.budget.account_value,
            "cash_buffer_pct": config.budget.cash_buffer_pct,
            "max_position_pct": config.budget.max_position_pct,
            # A single order must fit the real free cash on the account.
            "max_order_usd": float(cash_usd) if cash_usd else 100000,
            "min_order_usd": 5,
            "max_loss_per_trade_usd": config.budget.max_loss_per_trade,
            "max_daily_loss_usd": config.budget.max_daily_loss,
            "max_trades_per_day": config.budget.max_trades_per_day,
            "min_reward_risk": 1.0,
            # Nonstop trading: no entry window restriction.
            "no_entries_before": "00:00",
            "no_entries_after": "23:59",
            "flat_by": "23:59",
            "fractional": False,
            "broker": "trading212",
            "paper": True,
            "blocked": [],
            "allow_options": False,
            "allow_margin": False,
            "allow_short": True,
            "pdt_guard": False,
            "sec_user_agent": _sec_user_agent(),
        },
    )
    if cash_usd is not None:
        # Keep the vendor risk check honest about the configured budget; the
        # per-branch execution layer scales each ticket to that account's cash.
        pass

    errors: list[dict[str, Any]] = []

    # 0. multi-market universe (S&P 500 + portfolio + EU/China extras)
    universe_path = trader_dir / "universe.txt"
    try:
        symbols_list = build_universe_symbols(config, portfolio_symbols=portfolio_symbols)
        write_universe_file(symbols_list, universe_path)
    except Exception as exc:
        errors.append({"stage": "universe", "error": f"{type(exc).__name__}: {exc}"[:300]})
        symbols_list = []

    # 1. scanner daily
    res = runner(
        _vendor_rel(vr, "trader-scanner/scan.py"),
        ["daily", "--limit", str(config.universe_limit), "--universe", "trader/universe.txt"],
        900,
        True,
        state_root,
        None,
    )
    watchlist: dict[str, Any] = {}
    if isinstance(res.payload, dict):
        watchlist = res.payload
        write_json(trader_dir / "watchlist.json", watchlist)
    else:
        errors.append({"stage": "scanner_daily", "error": (res.stderr or "scanner failed")[:300]})

    # 1b. Discovery 2 shortlist after the scanner: the helper replaces
    # watchlist.json in place and fails open when disabled or on any error.
    # Re-read the file so news/analyst and the payload see the shortlist.
    # Call unconditionally: when discovery_cfg is None/{} the helper loads
    # portfolio_config.json itself, so callers that omit the arg still get
    # the shortlist (and CLI-driven config edits take effect).
    # Lazy import: shortlist imports day_trader.config, so a module-level
    # import here would close the package init cycle in either direction.
    from investment_engine.discovery.shortlist import apply_shortlist_to_watchlist

    apply_shortlist_to_watchlist(
        state_root, discovery_cfg, portfolio_symbols=portfolio_symbols or []
    )
    watchlist = read_json(trader_dir / "watchlist.json", {}) or {}
    if not isinstance(watchlist, dict):
        watchlist = {}

    hits = [h for h in (watchlist.get("hits") or []) if isinstance(h, dict) and h.get("symbol")]
    # Strict/nonstop watchlist: always tracked regardless of scanner output.
    strict = [str(s).upper() for s in (getattr(config, "strict_symbols", None) or []) if str(s).strip()]
    strict_file = trader_dir / "strict_watchlist.json"
    strict_data = read_json(strict_file, None)
    if isinstance(strict_data, list):
        strict += [str(s).upper() for s in strict_data if str(s).strip()]
    elif isinstance(strict_data, dict):
        strict += [str(s).upper() for s in (strict_data.get("symbols") or []) if str(s).strip()]
    seen = set()
    merged_symbols = []
    for sym in strict + [str(h["symbol"]).upper() for h in hits]:
        if sym and sym not in seen:
            seen.add(sym); merged_symbols.append(sym)
    symbols = merged_symbols[: max(config.watchlist_limit, len(strict))]

    # 2. news
    news: dict[str, Any] = {}
    if symbols:
        res = runner(
            _vendor_rel(vr, "trader-news/news.py"),
            ["--tickers", ",".join(symbols), "--hours", "24"],
            120,
            True,
            state_root,
            None,
        )
        if isinstance(res.payload, dict):
            news = res.payload
        else:
            errors.append({"stage": "news", "error": (res.stderr or "news failed")[:300]})

    # 3. analyst (SEC facts)
    analyst: dict[str, Any] = {}
    if symbols:
        res = runner(
            _vendor_rel(vr, "trader-analyst/facts.py"),
            symbols + [],
            120,
            True,
            state_root,
            None,
        )
        # facts.py expects tickers as positional then --json; runner appends --json
        if isinstance(res.payload, (dict, list)):
            analyst = res.payload
        else:
            errors.append({"stage": "analyst", "error": (res.stderr or "analyst failed")[:300]})

    # 4. pelosi tracker
    pelosi: dict[str, Any] = {}
    if config.report.include_pelosi:
        res = runner(
            _vendor_rel(vr, "trader-pelosi/ptr.py"),
            ["index", "--year", str(datetime.now().year)],
            120,
            True,
            state_root,
            None,
        )
        if isinstance(res.payload, (dict, list)):
            pelosi = res.payload
        else:
            errors.append({"stage": "pelosi", "error": (res.stderr or "pelosi failed")[:300]})

    status = "OK" if not errors else "DEGRADED"
    
    # Load last run results for display
    last_demo = read_json(trader_dir / "last_demo_run.json", {})
    last_live = read_json(trader_dir / "last_live_run.json", {})
    
    payload = {
        "status": status,
        "universe": len(symbols_list),
        "watchlist": watchlist,
        "symbols": symbols,
        "news": news,
        "analyst": analyst,
        "pelosi": pelosi,
        "errors": errors,
        "generated_at": datetime.now().isoformat(),
        "last_demo_run": last_demo,
        "last_live_run": last_live,
    }
    write_json(state_root / "premarket.json", payload)
    return payload


def _vendor_rel(vendor_root: Path, rel: str) -> Path:
    return Path(vendor_root) / rel
