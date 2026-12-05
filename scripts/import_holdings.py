"""Normalize a broker export into local JSON.

Handles generic holdings tables (CSV/JSON/XLSX) and the DEGIRO / XTB ledgers
that only exist as transaction exports. Ledger imports estimate value from the
last traded price; the JSON records that in ``valuation``.

Usage:
  py -3.12 scripts/import_holdings.py --file holdings.csv --out data/manual_holdings.json
  py -3.12 scripts/import_holdings.py --file Transactions.csv --format degiro
  py -3.12 scripts/import_holdings.py --file cash_operations.xlsx --format xtb --symbol-map isin_map.json
"""

from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
if str(ROOT) not in sys.path:
    sys.path.insert(0, str(ROOT))

from investment_engine.brokers import ledger  # noqa: E402
from investment_engine.brokers.manual import load_holdings  # noqa: E402


def _rows(holdings) -> list[dict]:
    return [
        {
            "symbol": h.symbol,
            "quantity": h.quantity,
            "average_price": h.average_price,
            "currency": h.currency,
            "market_value_eur": h.market_value_eur,
            "name": h.name,
            "group": h.group,
        }
        for h in holdings
    ]


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--file", required=True)
    parser.add_argument("--out", default=str(ROOT / "data" / "manual_holdings.json"))
    parser.add_argument(
        "--format",
        default="auto",
        choices=("auto", "generic", "degiro", "xtb"),
    )
    parser.add_argument("--symbol-map", default=None)
    args = parser.parse_args(argv)

    source = Path(args.file)
    try:
        mapping = ledger.load_symbol_map(args.symbol_map)
        result = None
        if args.format in ("degiro", "xtb"):
            result = ledger.load_ledger(source, fmt=args.format)
        elif args.format == "auto":
            try:
                result = ledger.load_ledger(source, fmt="auto")
            except ValueError:
                result = None

        if result is not None:
            holdings = ledger.apply_symbol_map(result.holdings, mapping)
            meta = {
                "format": result.fmt,
                "valuation": "last_trade_price",
                "rows_read": result.rows_read,
                "rows_used": result.rows_used,
                "notes": result.notes,
            }
        else:
            holdings = ledger.apply_symbol_map(
                load_holdings(source, fmt="generic"), mapping
            )
            meta = {
                "format": "generic",
                "valuation": "as_provided",
                "rows_read": len(holdings),
                "rows_used": len(holdings),
                "notes": [],
            }
    except (FileNotFoundError, ValueError) as exc:
        print(str(exc), file=sys.stderr)
        return 1

    payload = {
        "source": source.name,
        **meta,
        "holdings": _rows(holdings),
    }
    out = Path(args.out)
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text(json.dumps(payload, indent=2, ensure_ascii=False), encoding="utf-8")

    print(
        f"holdings: {len(payload['holdings'])} ({meta['format']}, "
        f"rows used {meta['rows_used']}/{meta['rows_read']}) → {out}"
    )
    for note in meta["notes"]:
        print(f"note: {note}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
