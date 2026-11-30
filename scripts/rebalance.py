"""Advisory target-position rebalance CLI (never places orders)."""

from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
if str(ROOT) not in sys.path:
    sys.path.insert(0, str(ROOT))

from investment_engine.portfolio import rebalance  # noqa: E402


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--target", required=True, help="JSON file with target_weights.")
    parser.add_argument("--positions", default=None, help="JSON file with current positions.")
    parser.add_argument("--prices", default=None, help="JSON file with prices.")
    parser.add_argument("--cash", type=float, default=0.0)
    parser.add_argument("--equity", type=float, default=0.0)
    parser.add_argument("--output", default=str(ROOT / "reports" / "rebalance.md"))
    args = parser.parse_args(argv)

    target = json.loads(Path(args.target).read_text(encoding="utf-8"))
    positions = json.loads(Path(args.positions).read_text(encoding="utf-8")) if args.positions else {}
    prices = json.loads(Path(args.prices).read_text(encoding="utf-8")) if args.prices else {}
    deltas = rebalance.compute_deltas(
        target_weights=target, positions=positions, prices=prices,
        cash_eur=args.cash, total_equity_eur=args.equity,
    )
    out = Path(args.output)
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text(rebalance.render_markdown(deltas), encoding="utf-8")
    print(f"rebalance: {len(deltas)} symbols → {out}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
