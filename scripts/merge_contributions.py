"""Merge customer contribution packs into the owner's collection.

Usage:
  py -3.12 scripts/merge_contributions.py --path contributions [--dry-run]
"""

from __future__ import annotations

import argparse
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
if str(ROOT) not in sys.path:
    sys.path.insert(0, str(ROOT))

from investment_engine.product.contributions import merge_contribution  # noqa: E402


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--path", required=True, help="Contribution zip or a directory of zips.")
    parser.add_argument("--db", default=str(ROOT / "data" / "training_pack.db"))
    parser.add_argument("--dry-run", action="store_true")
    args = parser.parse_args(argv)

    source = Path(args.path)
    packs = sorted(source.glob("contribution_*.zip")) if source.is_dir() else [source]
    if not packs:
        print("no contribution packs found")
        return 1
    total = 0
    for pack in packs:
        summary = merge_contribution(pack, target_db=args.db, dry_run=args.dry_run)
        total += summary["inserted"]
        print(
            f"{pack.name}: contributor={summary['contributor_id'][:8]} "
            f"signals={summary['signal_outcomes']} decisions={summary['decision_outcomes']} "
            f"inserted={summary['inserted']}"
        )
    print(f"merged: {total} rows")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
