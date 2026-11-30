"""CLI for the advisory data freshness and gap report."""

from __future__ import annotations

import argparse
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
if str(ROOT) not in sys.path:
    sys.path.insert(0, str(ROOT))

from investment_engine.research import data_health  # noqa: E402


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--symbols", nargs="+", default=[])
    parser.add_argument("--db", default=str(data_health.DEFAULT_DB_PATH))
    parser.add_argument("--as-of", default=None)
    parser.add_argument("--failed-tickers", nargs="*", default=[])
    parser.add_argument("--output", default=str(ROOT / "reports" / "data_health"))
    args = parser.parse_args(argv)

    if not args.symbols:
        parser.error("provide at least one --symbols")

    report = data_health.check_symbols(
        args.symbols, db_path=args.db, as_of=args.as_of, failed_tickers=args.failed_tickers
    )
    base = Path(args.output)
    data_health.write_report(report, base.with_suffix(".json"), base.with_suffix(".md"))
    print(f"data_health: {len(report['symbols'])} symbols → {base}.json/.md")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
