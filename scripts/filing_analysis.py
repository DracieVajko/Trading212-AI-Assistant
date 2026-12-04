"""Advisory SEC filing analysis scaffold (prompts + deterministic evidence).

Usage:
  py -3.12 scripts/filing_analysis.py --ticker TSLA --output reports/filing_analysis_TSLA.md
"""

from __future__ import annotations

import argparse
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
if str(ROOT) not in sys.path:
    sys.path.insert(0, str(ROOT))

from investment_engine.research import filings  # noqa: E402


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--ticker", required=True)
    parser.add_argument("--form", default="10-Q")
    parser.add_argument("--count", type=int, default=2)
    parser.add_argument("--output", default=None)
    args = parser.parse_args(argv)

    try:
        result = filings.analyze_filing(args.ticker, form=args.form, n=args.count)
    except ValueError as exc:
        print(str(exc), file=sys.stderr)
        return 1
    out = Path(args.output or ROOT / "reports" / f"filing_analysis_{args.ticker.upper()}.md")
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text(filings.render_markdown(result), encoding="utf-8")
    print(f"filing analysis: {args.ticker.upper()} — {len(result.get('filings') or [])} filings → {out}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
