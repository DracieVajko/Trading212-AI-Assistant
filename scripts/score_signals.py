"""Score recorded trade signals against forward returns (offline, idempotent).

Usage:
  py -3.12 scripts/score_signals.py [--horizons 1,5,20] [--benchmark SPY]
                                    [--limit N] [--dry-run]
                                    [--signals-db PATH] [--prices-db PATH]

Reads local bars only; never fetches, never places orders.
"""

from __future__ import annotations

import argparse
import sqlite3
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
if str(ROOT) not in sys.path:
    sys.path.insert(0, str(ROOT))

from investment_engine import storage  # noqa: E402
from investment_engine.research import outcomes, price_store  # noqa: E402


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--horizons", default="1,5,20", help="Comma-separated business-day horizons.")
    parser.add_argument("--benchmark", default="SPY", help="Benchmark symbol in the price store.")
    parser.add_argument("--limit", type=int, default=None, help="Maximum number of signals to process.")
    parser.add_argument("--dry-run", action="store_true", help="Compute without writing.")
    parser.add_argument(
        "--retry-missing",
        action="store_true",
        help="Recompute signals whose outcomes have status missing_data (e.g. after a price backfill).",
    )
    parser.add_argument(
        "--signals-db",
        default=str(ROOT / "data" / "portfolio_signals.db"),
        help="Signals/outcomes SQLite path.",
    )
    parser.add_argument(
        "--prices-db",
        default=str(ROOT / "data" / "market_data.db"),
        help="Local OHLCV SQLite path.",
    )
    args = parser.parse_args(argv)

    horizons = tuple(int(piece) for piece in args.horizons.split(",") if piece.strip())
    if not horizons:
        parser.error("--horizons must contain at least one integer")

    signals_db = Path(args.signals_db)
    storage._connect(signals_db).close()  # ensure tables + migrations exist
    with sqlite3.connect(str(signals_db)) as conn:
        conn.row_factory = sqlite3.Row
        if args.retry_missing:
            sql = (
                "SELECT DISTINCT t.id, t.ticker, t.timestamp FROM trade_signals t "
                "JOIN signal_outcomes o ON o.signal_id = t.id "
                "WHERE o.status = 'missing_data' ORDER BY t.id"
            )
        else:
            sql = (
                "SELECT id, ticker, timestamp FROM trade_signals t "
                "WHERE NOT EXISTS (SELECT 1 FROM signal_outcomes o WHERE o.signal_id = t.id) "
                "ORDER BY id"
            )
        if args.limit is not None:
            sql += " LIMIT ?"
            rows = conn.execute(sql, (args.limit,)).fetchall()
        else:
            rows = conn.execute(sql).fetchall()

    benchmark_bars = price_store.get_bars(args.benchmark, db_path=args.prices_db)
    processed = inserted = skipped = missing = missing_benchmark = 0
    for row in rows:
        bars = price_store.get_bars(row["ticker"], db_path=args.prices_db)
        scored = outcomes.score_signal(
            {"id": row["id"], "as_of": row["timestamp"]},
            bars,
            benchmark_bars,
            horizons=horizons,
        )
        processed += 1
        for record in scored:
            if record["status"] == "missing_data":
                missing += 1
            elif record["status"] == "missing_benchmark":
                missing_benchmark += 1
            if not args.dry_run:
                written = storage.store_signal_outcome(
                    signal_id=int(record["signal_id"]),
                    horizon_days=int(record["horizon_days"]),
                    actual_return=record["actual_return"],
                    benchmark_return=record["benchmark_return"],
                    excess_return=record["excess"],
                    status=str(record["status"]),
                    db_path=str(signals_db),
                    replace=args.retry_missing,
                )
                if written:
                    inserted += 1
                else:
                    skipped += 1

    mode = "DRY-RUN" if args.dry_run else "WRITE"
    print(
        f"score_signals [{mode}]: processed={processed} inserted={inserted} "
        f"skipped={skipped} missing_data={missing} "
        f"missing_benchmark={missing_benchmark} horizons={list(horizons)}"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
