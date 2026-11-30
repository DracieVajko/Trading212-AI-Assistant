"""One-off backfill of daily bars into the local price store.

Usage:
  py -3.12 scripts/backfill_prices.py --symbols AAPL MSFT --start 2024-01-01
  py -3.12 scripts/backfill_prices.py --from-universe --start 2024-01-01

Never places orders and never reads secrets. Network use is explicit: this
is a manual maintenance command, not part of the scheduled run.
"""

from __future__ import annotations

import argparse
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
if str(ROOT) not in sys.path:
    sys.path.insert(0, str(ROOT))

from investment_engine.research import price_store  # noqa: E402


def _universe_symbols() -> list[str]:
    from investment_engine.day_trader.config import DayTraderConfig
    from investment_engine.discovery.universe import build_tracked_universe, load_discovery_cfg

    return list(build_tracked_universe(DayTraderConfig(), discovery_cfg=load_discovery_cfg()))


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--symbols", nargs="+", default=[], help="Tickers to backfill.")
    parser.add_argument("--from-universe", action="store_true", help="Use the tracked universe.")
    parser.add_argument("--start", required=True, help="Start date YYYY-MM-DD.")
    parser.add_argument("--end", default=None, help="End date YYYY-MM-DD (default: today).")
    parser.add_argument("--source", default="yfinance", help="Source label stored with bars.")
    args = parser.parse_args()

    symbols = [s.upper() for s in args.symbols]
    if args.from_universe:
        symbols.extend(s.upper() for s in _universe_symbols())
    symbols = sorted(set(symbols))
    if not symbols:
        parser.error("provide --symbols or --from-universe")

    total = 0
    failed: list[str] = []
    for symbol in symbols:
        frame = price_store.fetch_bars(symbol, args.start, args.end)
        if frame.empty:
            failed.append(symbol)
            print(f"{symbol}: no data")
            continue
        count = price_store.upsert_bars(
            symbol,
            frame,
            source=args.source,
            adjusted=bool(frame.attrs.get("adjusted", False)),
        )
        total += count
        print(f"{symbol}: {count} bars")
    print(f"total: {total} bars across {len(symbols) - len(failed)} symbols")
    if failed:
        print("failed: " + ", ".join(failed))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
