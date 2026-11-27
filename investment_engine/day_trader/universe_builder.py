"""Build the day-trader universe: S&P 500 + portfolio + EU/China extras."""

from __future__ import annotations

from pathlib import Path
from typing import Any, Iterable, Mapping

from .config import DayTraderConfig


def build_universe_symbols(
    config: DayTraderConfig,
    portfolio_symbols: Iterable[str] | None = None,
    discovery_cfg: Mapping[str, Any] | None = None,
) -> list[str]:
    """Return the ordered, deduplicated tracked universe for the scanner.

    Delegates to ``discovery.universe.build_tracked_universe`` so the day trader
    and Discovery 2 share one list. ``discovery_cfg`` is optional so existing
    callers that pass only ``config`` keep working unchanged.
    """
    from investment_engine.discovery.universe import build_tracked_universe

    return build_tracked_universe(
        config, discovery_cfg=discovery_cfg, portfolio_symbols=portfolio_symbols
    )


def write_universe_file(symbols: Iterable[str], path: str | Path) -> Path:
    """Write the scanner's ``SYMBOL|Name`` universe format."""
    path = Path(path)
    path.parent.mkdir(parents=True, exist_ok=True)
    lines = [f"{s}|{s}" for s in symbols]
    path.write_text("\n".join(lines) + ("\n" if lines else ""), encoding="utf-8")
    return path
