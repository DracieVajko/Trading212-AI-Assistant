"""CLI for the advisory signal outcome scorecard."""

from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
if str(ROOT) not in sys.path:
    sys.path.insert(0, str(ROOT))

from investment_engine.research import signal_scorecard  # noqa: E402


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--db", default=str(signal_scorecard.DEFAULT_DB_PATH))
    parser.add_argument("--output", default=str(ROOT / "reports" / "signal_scorecard.md"))
    parser.add_argument("--json", default=None, help="Optional JSON output path.")
    parser.add_argument("--horizons", default="1,5,20")
    args = parser.parse_args(argv)

    horizons = tuple(int(part) for part in args.horizons.split(",") if part.strip())
    card = signal_scorecard.compute_scorecard(args.db, horizons)
    out = Path(args.output)
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text(signal_scorecard.render_markdown(card), encoding="utf-8")
    if args.json:
        json_path = Path(args.json)
        json_path.parent.mkdir(parents=True, exist_ok=True)
        json_path.write_text(json.dumps(card, indent=2, default=str), encoding="utf-8")
    print(f"scorecard: signals={card['total_signals']} → {out}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
