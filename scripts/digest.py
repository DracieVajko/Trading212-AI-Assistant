"""Build the one-page daily digest from an existing analysis JSON.

Usage:
  py -3.12 scripts/digest.py --analysis reports/current/portfolio_analysis.json
  py -3.12 scripts/digest.py --analysis ... --notify
"""

from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
if str(ROOT) not in sys.path:
    sys.path.insert(0, str(ROOT))

from investment_engine.reporting import digest as digest_mod  # noqa: E402


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--analysis", default=str(ROOT / "reports" / "current" / "portfolio_analysis.json")
    )
    parser.add_argument("--out", default=str(ROOT / "reports" / "digest"))
    parser.add_argument("--date", default=None)
    parser.add_argument("--notify", action="store_true")
    args = parser.parse_args(argv)

    analysis_path = Path(args.analysis)
    if not analysis_path.is_file():
        print(f"digest: analysis not found: {analysis_path}", file=sys.stderr)
        return 1
    analysis = json.loads(analysis_path.read_text(encoding="utf-8"))
    digest = digest_mod.build_digest(
        analysis,
        orders=digest_mod.collect_orders(session_date=args.date),
        links={"analysis": str(analysis_path)},
    )
    paths = digest_mod.write_digest(digest, args.out, date=args.date)
    print(f"digest: {paths['markdown']}")
    if args.notify:
        try:
            from investment_engine.notifications import notify_summary

            notify_summary(
                f"Portfolio digest ({digest.get('run_id', '?')})",
                digest_mod.render_markdown(digest)[:1500],
            )
        except Exception as exc:
            print(f"digest: notification skipped: {type(exc).__name__}", file=sys.stderr)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
