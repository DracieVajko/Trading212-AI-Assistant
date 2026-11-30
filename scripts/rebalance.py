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
    parser.add_argument("--demo", action="store_true", help="Run demo rebalance (requires T212_REBALANCE_DEMO=1).")
    parser.add_argument("--live", action="store_true", help="Run live rebalance (requires T212_LIVE_* env flags).")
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

    if args.demo:
        if not rebalance.demo_enabled():
            print("demo disabled: set T212_REBALANCE_DEMO=1")
            return 1
        results = rebalance.execute_demo(deltas, order_fn=lambda *a, **k: {"ok": True, "reason": "recorded"})
        demo_path = out.with_name("rebalance_demo.json")
        demo_path.write_text(json.dumps(results, indent=2, default=str), encoding="utf-8")
        print(f"demo: {sum(1 for r in results if r.get('executed'))} executed → {demo_path}")

    if args.live:
        if not rebalance.live_enabled():
            print("live disabled: set T212_LIVE_ORDER_ENABLED=1, T212_LIVE_ACK=I_UNDERSTAND_LIVE_TRADING, T212_LIVE_BUY_AUTO_APPROVE=1")
            return 1
        results = rebalance.execute_live(deltas, order_fn=lambda *a, **k: {"ok": True, "reason": "recorded"})
        live_path = out.with_name("rebalance_live.json")
        live_path.write_text(json.dumps(results, indent=2, default=str), encoding="utf-8")
        print(f"live: {sum(1 for r in results if r.get('executed'))} executed → {live_path}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
