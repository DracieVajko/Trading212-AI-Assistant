"""Broker CLI: inspect accounts and, with explicit confirmation, place orders.

Read paths are always available. Orders are a two-step flow: run the command
without ``--confirm`` to see the ticket, then repeat it with ``--confirm``.

Usage:
  py -3.12 scripts/broker.py list
  py -3.12 scripts/broker.py status --broker alpaca
  py -3.12 scripts/broker.py positions --broker manual --holdings data/manual_holdings.json
  py -3.12 scripts/broker.py orders --broker alpaca --limit 20
  py -3.12 scripts/broker.py order --broker alpaca --symbol AAPL --qty 1 --side buy --confirm
"""

from __future__ import annotations

import argparse
import json
import os
import sys
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parents[1]
if str(ROOT) not in sys.path:
    sys.path.insert(0, str(ROOT))

from investment_engine.brokers import BROKERS, get_broker  # noqa: E402
from investment_engine.brokers.base import (  # noqa: E402
    BrokerConfigError,
    BrokerOrderError,
)
from investment_engine.brokers.registry import BROKER_STATUS  # noqa: E402

CONFIG_PATH = ROOT / "portfolio_config.json"


def _config() -> dict:
    if not CONFIG_PATH.is_file():
        return {}
    try:
        data = json.loads(CONFIG_PATH.read_text(encoding="utf-8"))
    except (json.JSONDecodeError, OSError):
        return {}
    return data.get("settings", {}) if isinstance(data, dict) else {}


def build_adapter(broker: str, holdings: str | None = None):
    """Construct an adapter using the local non-secret config as defaults."""
    kwargs: dict[str, Any] = {}
    if broker in ("manual", "file", "csv", "excel") and holdings:
        kwargs["holdings_path"] = holdings
    if broker in ("alpaca", "saxo"):
        environment = str(_config().get("broker_environment") or "paper").lower()
        env_name = "ALPACA_PAPER" if broker == "alpaca" else "SAXO_PAPER"
        if environment == "live" and not os.getenv(env_name):
            kwargs["paper"] = False
    return get_broker(broker, **kwargs)


def _adapter(args: argparse.Namespace):
    adapter = build_adapter(args.broker, args.holdings)
    if getattr(adapter, "verification", "") == "unverified":
        print(
            f"warning: {args.broker} is implemented from vendor docs and mocked "
            "tests only; verify every result before relying on it",
            file=sys.stderr,
        )
    return adapter


def _print(data: Any, as_json: bool) -> None:
    if as_json:
        print(json.dumps(data, indent=2, ensure_ascii=False, default=str))
        return
    if isinstance(data, dict):
        for key, value in data.items():
            print(f"{key}: {value}")
    elif isinstance(data, list):
        if not data:
            print("(none)")
        for item in data:
            print(item)
    else:
        print(data)


def _summary(adapter) -> dict[str, Any]:
    summary = adapter.account_summary()
    return {
        "broker": summary.broker,
        "environment": summary.environment,
        "verification": getattr(adapter, "verification", "unknown"),
        "total_equity_eur": summary.total_equity_eur,
        "cash_eur": summary.cash_eur,
        "positions": len(summary.positions),
        "notes": summary.notes,
    }


def main(argv: list[str] | None = None) -> int:
    common = argparse.ArgumentParser(add_help=False)
    common.add_argument("--broker", default=argparse.SUPPRESS)
    common.add_argument("--holdings", default=argparse.SUPPRESS)
    common.add_argument("--json", action="store_true", default=argparse.SUPPRESS)

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--broker", default=None)
    parser.add_argument("--holdings", default=None)
    parser.add_argument("--json", action="store_true")
    sub = parser.add_subparsers(dest="command", required=True)
    sub.add_parser("list", parents=[common])
    sub.add_parser("status", parents=[common])
    sub.add_parser("positions", parents=[common])
    orders = sub.add_parser("orders", parents=[common])
    orders.add_argument("--limit", type=int, default=50)
    sub.add_parser("clock", parents=[common])
    order = sub.add_parser("order", parents=[common])
    order.add_argument("--symbol", required=True)
    order.add_argument("--qty", type=float, required=True)
    order.add_argument("--side", default="buy")
    order.add_argument("--type", default="market", choices=("market", "bracket"))
    order.add_argument("--stop", type=float, default=None)
    order.add_argument("--target", type=float, default=None)
    order.add_argument("--confirm", action="store_true")
    args = parser.parse_args(argv)
    if not args.broker:
        args.broker = str(_config().get("broker") or "alpaca").strip().lower()

    if args.command == "list":
        if args.json:
            _print(
                {
                    name: {
                        "description": description,
                        "verification": BROKER_STATUS.get(name, "unknown"),
                    }
                    for name, description in BROKERS.items()
                },
                True,
            )
        else:
            for name, description in BROKERS.items():
                print(f"{name} [{BROKER_STATUS.get(name, 'unknown')}]: {description}")
        return 0

    try:
        adapter = _adapter(args)
        if args.command == "status":
            _print(_summary(adapter), args.json)
            return 0
        if args.command == "positions":
            rows = [
                {
                    "symbol": h.symbol,
                    "quantity": h.quantity,
                    "average_price": h.average_price,
                    "currency": h.currency,
                    "market_value_eur": h.market_value_eur,
                }
                for h in adapter.positions()
            ]
            _print(rows, args.json)
            return 0
        if args.command == "orders":
            _print(adapter.order_history(limit=args.limit), args.json)
            return 0
        if args.command == "clock":
            if not hasattr(adapter, "market_clock"):
                print(f"{args.broker}: no market clock", file=sys.stderr)
                return 1
            _print(adapter.market_clock(), args.json)
            return 0
        if args.command == "order":
            ticket = {
                "broker": args.broker,
                "symbol": str(args.symbol).upper(),
                "side": args.side,
                "quantity": args.qty,
                "type": args.type,
                "stop": args.stop,
                "target": args.target,
            }
            if args.type == "bracket" and (args.stop is None or args.target is None):
                print("order: bracket needs --stop and --target", file=sys.stderr)
                return 1
            if not args.confirm:
                print("PREVIEW (no order placed). Re-run with --confirm to send:")
                _print(ticket, args.json)
                return 0
            if args.type == "bracket":
                result = adapter.place_bracket(
                    args.symbol, args.qty, args.stop, args.target, side=args.side
                )
            else:
                result = adapter.place_market_order(
                    args.symbol, args.qty, side=args.side
                )
            _print(result, args.json)
            return 0
    except (BrokerConfigError, BrokerOrderError, FileNotFoundError, ValueError) as exc:
        print(f"broker: {exc}", file=sys.stderr)
        return 1
    return 1


if __name__ == "__main__":
    raise SystemExit(main())
