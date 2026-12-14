"""Import a training pack into data/training_pack.db (customer side).

Usage:
  py -3.12 scripts/import_training_pack.py --pack training_pack_v2026-12-02.zip
"""

from __future__ import annotations

import argparse
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
if str(ROOT) not in sys.path:
    sys.path.insert(0, str(ROOT))

from investment_engine.product.training_pack import import_pack  # noqa: E402


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--pack", required=True, nargs="+",
                        help="One or more pack zips; all are merged into the same DB.")
    parser.add_argument("--db", default=str(ROOT / "data" / "training_pack.db"))
    parser.add_argument("--dry-run", action="store_true")
    parser.add_argument("--license", default=None, help="Optional license.json")
    args = parser.parse_args(argv)

    for pack in args.pack:
        summary = import_pack(
            pack, target_db=args.db, dry_run=args.dry_run, license_path=args.license
        )
        print(
            f"pack {summary['pack_version']}: signals={summary['signal_outcomes']} "
            f"scores={summary['trade_scores']} decisions={summary['decision_outcomes']} "
            f"strategies={summary['strategy_runs']} inserted={summary['inserted']} "
            f"dry_run={summary['dry_run']}"
        )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
