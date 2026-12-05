"""Broker-less general assistant: local holdings + permanent watchlist.

Reads an Excel/CSV/JSON holdings export (normalized by
``scripts/import_holdings.py``) and the local watchlist; writes a deterministic
Markdown brief. No broker, no API keys, no orders.
"""

from __future__ import annotations

import argparse
import json
import sys
from datetime import datetime
from pathlib import Path

ROOT = Path(__file__).resolve().parent
if str(ROOT) not in sys.path:
    sys.path.insert(0, str(ROOT))

from investment_engine.brokers import ManualBrokerAdapter, load_holdings  # noqa: E402

DISCLAIMER = "Advisory research only. No orders, no broker connection, no guaranteed returns."


def _config_tickers(config_path: Path) -> list[str]:
    if not config_path.is_file():
        return []
    try:
        data = json.loads(config_path.read_text(encoding="utf-8"))
    except (json.JSONDecodeError, OSError):
        return []
    settings = data.get("settings", {}) if isinstance(data, dict) else {}
    out: list[str] = []

    def add(values) -> None:
        if isinstance(values, list):
            out.extend(str(v).strip().upper() for v in values if str(v).strip())

    watch = settings.get("watchlist")
    if isinstance(watch, list):
        add(watch)
    elif isinstance(watch, dict):
        add(watch.get("manual_tickers"))
    discovery = settings.get("discovery2")
    if isinstance(discovery, dict):
        add(discovery.get("manual_tickers"))
    return out


def _render(holdings, watch: list[str], cash_eur: float) -> str:
    total = sum(h.market_value_eur or 0.0 for h in holdings) + cash_eur
    lines = [
        "# General portfolio brief",
        "",
        f"Generated: {datetime.now().astimezone().strftime('%Y-%m-%d %H:%M %Z')}",
        "",
        DISCLAIMER,
        "",
        f"Total value: EUR {total:,.2f} (cash EUR {cash_eur:,.2f})",
        "",
    ]
    if holdings:
        lines.extend([
            "## Holdings",
            "",
            "| Symbol | Quantity | Avg price | Currency | Value EUR | Weight |",
            "|---|---|---|---|---|---|",
        ])
        for h in sorted(holdings, key=lambda x: x.market_value_eur or 0.0, reverse=True):
            value = h.market_value_eur or 0.0
            weight = (value / total * 100.0) if total else 0.0
            lines.append(
                f"| {h.symbol} | {h.quantity:g} | "
                f"{'' if h.average_price is None else f'{h.average_price:.4f}'} | "
                f"{h.currency} | {value:,.2f} | {weight:.2f}% |"
            )
        concentrated = [
            h for h in holdings
            if total and (h.market_value_eur or 0.0) / total * 100.0 > 10.0
        ]
        if concentrated:
            lines.extend(["", "## Concentration > 10%", ""])
            lines.extend(
                f"- {h.symbol}: {(h.market_value_eur or 0.0) / total * 100.0:.2f}%"
                for h in concentrated
            )
    else:
        lines.extend(["## Holdings", "", "No holdings loaded."])

    lines.extend(["", "## Permanent watchlist", ""])
    if watch:
        lines.extend(f"- {symbol}" for symbol in watch)
    else:
        lines.append("(empty)")
    lines.append("")
    return "\n".join(lines)


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--config", default=str(ROOT / "portfolio_config.json"))
    parser.add_argument("--holdings", default=str(ROOT / "data" / "manual_holdings.json"))
    parser.add_argument("--watch", nargs="*", default=[])
    parser.add_argument("--cash", type=float, default=0.0)
    parser.add_argument("--output", default=str(ROOT / "reports" / "general"))
    parser.add_argument("--notify", action="store_true")
    args = parser.parse_args(argv)

    holdings = []
    holdings_path = Path(args.holdings)
    if holdings_path.is_file():
        try:
            holdings = load_holdings(holdings_path)
        except (ValueError, OSError) as exc:
            print(f"general: holdings skipped: {exc}", file=sys.stderr)
    adapter = ManualBrokerAdapter(holdings=holdings, cash_eur=args.cash)
    watch = _config_tickers(Path(args.config))
    for symbol in args.watch:
        value = str(symbol).strip().upper()
        if value and value not in watch:
            watch.append(value)

    out_dir = Path(args.output)
    out_dir.mkdir(parents=True, exist_ok=True)
    stamp = datetime.now().strftime("%Y-%m-%d")
    text = _render(adapter.positions(), watch, args.cash)
    out = out_dir / f"general_brief_{stamp}.md"
    out.write_text(text, encoding="utf-8")

    summary = adapter.account_summary()
    payload = {
        "generated_at": datetime.now().astimezone().isoformat(),
        "broker": summary.broker,
        "environment": summary.environment,
        "total_equity_eur": summary.total_equity_eur,
        "cash_eur": summary.cash_eur,
        "holdings": [
            {
                "symbol": h.symbol,
                "quantity": h.quantity,
                "average_price": h.average_price,
                "currency": h.currency,
                "market_value_eur": h.market_value_eur,
            }
            for h in adapter.positions()
        ],
        "watchlist": watch,
        "notes": summary.notes,
    }
    js = out_dir / f"general_brief_{stamp}.json"
    js.write_text(json.dumps(payload, indent=2, ensure_ascii=False), encoding="utf-8")
    print(
        f"general brief: holdings={len(holdings)} watch={len(watch)} -> {out} (+ json)"
    )

    if args.notify:
        try:
            from investment_engine.notifications import notify_summary

            notify_summary("Portfolio general brief", text[:1500])
        except Exception as exc:
            print(f"general: notification skipped: {type(exc).__name__}", file=sys.stderr)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
