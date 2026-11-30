"""CLI for the advisory strategy health monitor."""

from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
if str(ROOT) not in sys.path:
    sys.path.insert(0, str(ROOT))

from investment_engine.research import strategy_health  # noqa: E402


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--input", default=None, help="JSON input with weights, metrics, thresholds.")
    parser.add_argument("--output", default=str(ROOT / "reports" / "strategy_health.md"))
    args = parser.parse_args(argv)

    payload: dict = {}
    if args.input:
        payload = json.loads(Path(args.input).read_text(encoding="utf-8"))
    result = strategy_health.evaluate(payload)
    out = Path(args.output)
    out.parent.mkdir(parents=True, exist_ok=True)
    lines = [
        "# Strategy health (advisory)",
        "",
        f"Status: {result['status']}",
        f"Risk score: {result['risk_score']['score']:.1f} ({result['risk_score']['color']})",
        "",
    ]
    if result["drifts"]:
        lines.append("## Weight drift")
        for drift in result["drifts"]:
            lines.append(f"- {drift['symbol']}: {drift['current']:.2%} vs {drift['target']:.2%}")
        lines.append("")
    if result["trim_suggestions"]:
        lines.append("## Trim suggestions")
        for item in result["trim_suggestions"]:
            lines.append(f"- {item}")
        lines.append("")
    lines.append("_Advisory only — never executed._")
    out.write_text("\n".join(lines), encoding="utf-8")
    print(f"strategy_health: {result['status']} → {out}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
