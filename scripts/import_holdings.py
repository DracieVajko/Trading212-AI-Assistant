"""Normalize an Excel/CSV/JSON holdings export into local JSON.

Usage:
  py -3.12 scripts/import_holdings.py --file holdings.csv --out data/manual_holdings.json
"""

from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
if str(ROOT) not in sys.path:
    sys.path.insert(0, str(ROOT))

from investment_engine.brokers.manual import load_holdings  # noqa: E402


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--file", required=True)
    parser.add_argument("--out", default=str(ROOT / "data" / "manual_holdings.json"))
    args = parser.parse_args(argv)

    try:
        holdings = load_holdings(args.file)
    except (FileNotFoundError, ValueError) as exc:
        print(str(exc), file=sys.stderr)
        return 1
    rows = [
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
    out = Path(args.out)
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text(json.dumps(rows, indent=2, ensure_ascii=False), encoding="utf-8")
    print(f"holdings: {len(rows)} → {out}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
