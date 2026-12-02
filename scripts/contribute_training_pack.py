"""Export an opt-in contribution pack from your local training data.

Usage:
  py -3.12 scripts/contribute_training_pack.py --consent --out contributions
"""

from __future__ import annotations

import argparse
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
if str(ROOT) not in sys.path:
    sys.path.insert(0, str(ROOT))

from investment_engine.product.contributions import export_contribution  # noqa: E402


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--consent", action="store_true", help="Explicit consent to share anonymized rows.")
    parser.add_argument("--out", default=str(ROOT / "contributions"))
    parser.add_argument("--contributor-id", default=None)
    parser.add_argument("--state", default=str(ROOT / "data" / "contribution_state.json"))
    args = parser.parse_args(argv)

    if not args.consent:
        print("refused: pass --consent to share anonymized training rows")
        return 1
    result = export_contribution(
        args.out,
        consent=True,
        contributor_id=args.contributor_id,
        state_path=args.state,
    )
    print(f"contribution: {result['zip']}")
    print(f"rows: {result['manifest']['counts']}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
