"""Export a sanitized training pack (author side).

Usage:
  py -3.12 scripts/export_training_pack.py --out training_pack/v2026-12-02
"""

from __future__ import annotations

import argparse
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
if str(ROOT) not in sys.path:
    sys.path.insert(0, str(ROOT))

from investment_engine.product.training_pack import export_pack  # noqa: E402


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", default=str(ROOT / "training_pack"))
    parser.add_argument("--signals-db", default=str(ROOT / "data" / "portfolio_signals.db"))
    parser.add_argument("--decisions", default=str(ROOT / "history" / "decision_outcomes.jsonl"))
    parser.add_argument("--scores", default=str(ROOT / "history" / "scores.jsonl"))
    parser.add_argument("--research-db", default=str(ROOT / "data" / "research.db"))
    parser.add_argument("--version", default=None)
    args = parser.parse_args(argv)

    result = export_pack(
        args.out,
        signals_db=args.signals_db,
        decisions_jsonl=args.decisions,
        scores_jsonl=args.scores,
        research_db=args.research_db,
        pack_version=args.version,
    )
    counts = result["manifest"]["counts"]
    print(f"pack: {result['zip']}")
    print(f"rows: {counts}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
