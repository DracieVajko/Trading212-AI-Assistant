"""Read-only shape probe for a broker adapter, safe to paste into a PR.

It reports *which fields* an adapter filled, never their values: no balances,
no quantities, no account ids. Run it against a paper/simulation account when
an adapter built from vendor docs misbehaves, and attach the JSON to the issue.

Usage:
  py -3.12 scripts/broker_smoke.py --broker alpaca
  py -3.12 scripts/broker_smoke.py --broker ibkr --out smoke_ibkr.json
  py -3.12 scripts/broker_smoke.py --broker saxo --include-symbols
"""

from __future__ import annotations

import argparse
import json
import re
import sys
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parents[1]
if str(ROOT) not in sys.path:
    sys.path.insert(0, str(ROOT))

from investment_engine.brokers.base import BrokerConfigError, BrokerOrderError  # noqa: E402
from scripts.broker import build_adapter  # noqa: E402


def _redact(text: Any) -> str:
    """Drop digit runs (account ids, values) and truncate."""
    return re.sub(r"\d{3,}", "<n>", str(text))[:200]


def _shape(value: Any, depth: int = 0) -> Any:
    if isinstance(value, dict):
        if depth >= 3:
            return "dict"
        return {str(key): _shape(item, depth + 1) for key, item in list(value.items())[:40]}
    if isinstance(value, (list, tuple)):
        return [_shape(value[0], depth + 1)] if value else []
    if isinstance(value, str):
        return f"str({len(value)})"
    if isinstance(value, bool):
        return "bool"
    if isinstance(value, (int, float)):
        return "number"
    return type(value).__name__


def _positions_report(positions: list) -> dict[str, Any]:
    return {
        "count": len(positions),
        "with_average_price": sum(1 for h in positions if h.average_price is not None),
        "with_market_value": sum(
            1 for h in positions if h.market_value_eur is not None
        ),
        "currencies": sorted({str(h.currency) for h in positions}),
        "symbols_have_length": sorted({len(str(h.symbol)) for h in positions}),
    }


def probe(adapter: Any, include_symbols: bool = False) -> dict[str, Any]:
    report: dict[str, Any] = {
        "broker": getattr(adapter, "name", "?"),
        "verification": getattr(adapter, "verification", "unknown"),
        "environment": getattr(adapter, "environment", "?"),
        "supports_orders": bool(getattr(adapter, "supports_orders", False)),
    }
    configured = getattr(adapter, "configured", None)
    if callable(configured):
        try:
            report["configured"] = bool(configured())
        except Exception as exc:
            report["configured"] = None
            report["config_error"] = _redact(exc)

    report["checks"] = {}
    checks = report["checks"]

    try:
        summary = adapter.account_summary()
        entry = {
            "ok": True,
            "positions": len(summary.positions),
            "total_equity_nonzero": bool(summary.total_equity_eur),
            "cash_nonzero": bool(summary.cash_eur),
            "notes": len(summary.notes),
            **_positions_report(summary.positions),
        }
        if include_symbols:
            entry["symbols"] = [h.symbol for h in summary.positions]
        checks["account_summary"] = entry
    except Exception as exc:
        checks["account_summary"] = {
            "ok": False,
            "error": type(exc).__name__,
            "message": _redact(exc),
        }

    try:
        positions = adapter.positions()
        entry = {"ok": True, **_positions_report(positions)}
        if include_symbols:
            entry["symbols"] = [h.symbol for h in positions]
        checks["positions"] = entry
    except Exception as exc:
        checks["positions"] = {
            "ok": False,
            "error": type(exc).__name__,
            "message": _redact(exc),
        }

    try:
        orders = adapter.order_history(limit=5) if hasattr(adapter, "order_history") else []
        first = orders[0] if orders else {}
        checks["order_history"] = {
            "ok": True,
            "count": len(orders),
            "fields_present": sorted(k for k, v in first.items() if v is not None),
            "statuses": sorted({str(o.get("status")) for o in orders if o.get("status")}),
        }
    except Exception as exc:
        checks["order_history"] = {
            "ok": False,
            "error": type(exc).__name__,
            "message": _redact(exc),
        }

    if hasattr(adapter, "market_clock"):
        try:
            clock = adapter.market_clock()
            checks["market_clock"] = {
                "ok": True,
                "shape": _shape(clock),
                "is_open": bool(clock.get("is_open")),
            }
        except Exception as exc:
            checks["market_clock"] = {
                "ok": False,
                "error": type(exc).__name__,
                "message": _redact(exc),
            }
    return report


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--broker", default="alpaca")
    parser.add_argument("--holdings", default=None)
    parser.add_argument("--out", default=None)
    parser.add_argument("--include-symbols", action="store_true")
    args = parser.parse_args(argv)

    try:
        adapter = build_adapter(args.broker, args.holdings)
        report = probe(adapter, include_symbols=args.include_symbols)
    except (BrokerConfigError, BrokerOrderError, FileNotFoundError, ValueError) as exc:
        print(f"broker_smoke: {_redact(exc)}", file=sys.stderr)
        return 1

    text = json.dumps(report, indent=2, ensure_ascii=False)
    if args.out:
        Path(args.out).write_text(text + "\n", encoding="utf-8")
        print(f"report: {args.out}")
    else:
        print(text)

    checks = report.get("checks", {})
    failed = [name for name, entry in checks.items() if not entry.get("ok")]
    if failed:
        print(f"failed checks: {', '.join(failed)}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
