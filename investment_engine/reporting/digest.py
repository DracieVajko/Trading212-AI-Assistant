"""One-page daily digest: everything a human needs in one place.

Reads the run result (or portfolio_analysis.json) and the day-trader audit
databases. Never places orders; order rows are read-only history.
"""

from __future__ import annotations

import json
import sqlite3
from datetime import datetime
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parents[2]
DEFAULT_OUT = ROOT / "reports" / "digest"
DISCLAIMER = "Advisory research only. No guaranteed returns."

_ORDER_COLUMNS = (
    "session_date", "symbol", "side", "quantity", "order_type",
    "status", "broker_order_id", "created_at",
)


def collect_orders(
    live_db: str | Path = ROOT / "data" / "day_trader" / "audit_live.db",
    demo_db: str | Path = ROOT / "data" / "day_trader" / "audit.db",
    session_date: str | None = None,
) -> list[dict[str, Any]]:
    """Read the latest (or given) session's order intents from both accounts."""
    out: list[dict[str, Any]] = []
    for mode, path in (("live", Path(live_db)), ("demo", Path(demo_db))):
        if not path.is_file():
            continue
        try:
            conn = sqlite3.connect("file:" + str(path) + "?mode=ro", uri=True)
            conn.row_factory = sqlite3.Row
            try:
                date = session_date
                if not date:
                    row = conn.execute(
                        "SELECT MAX(session_date) AS d FROM order_intents"
                    ).fetchone()
                    date = row["d"] if row else None
                if not date:
                    continue
                rows = conn.execute(
                    "SELECT session_date, symbol, side, quantity, order_type, "
                    "status, broker_order_id, created_at FROM order_intents "
                    "WHERE session_date = ? ORDER BY id",
                    (date,),
                ).fetchall()
                for row in rows:
                    item = {key: row[key] for key in _ORDER_COLUMNS}
                    item["mode"] = mode
                    out.append(item)
            finally:
                conn.close()
        except sqlite3.Error:
            continue
    return out


def _top_holdings(rows: list[dict[str, Any]], limit: int = 10) -> list[dict[str, Any]]:
    def value(row: dict[str, Any]) -> float:
        for key in ("market_value", "value_eur", "market_value_eur"):
            try:
                return float(row.get(key) or 0.0)
            except (TypeError, ValueError):
                continue
        return 0.0

    ranked = sorted(
        (r for r in rows if isinstance(r, dict)), key=value, reverse=True
    )[:limit]
    out = []
    for row in ranked:
        out.append({
            "symbol": row.get("display_symbol") or row.get("ticker") or "?",
            "company": row.get("company") or row.get("company_name") or "",
            "signal": row.get("signal") or "HOLD",
            "value_eur": round(value(row), 2),
            "weight_pct": row.get("weight"),
            "pnl_pct": row.get("pnl_pct"),
        })
    return out


def build_digest(
    analysis: dict[str, Any],
    orders: list[dict[str, Any]] | None = None,
    links: dict[str, str] | None = None,
) -> dict[str, Any]:
    meta = analysis.get("brief_metadata") or {}
    regime = analysis.get("market_regime") or {}
    implications = regime.get("implications") or {}
    monitoring = analysis.get("monitoring_items") or []
    earnings = analysis.get("earnings_7d") or {}
    return {
        "run_id": analysis.get("run_id"),
        "generated_at": meta.get("generated_at")
        or datetime.now().astimezone().isoformat(),
        "run_status": analysis.get("run_status"),
        "recon_status": meta.get("recon_status"),
        "stance": str(meta.get("stance") or "").replace("*", "").strip(),
        "regime": {
            "regime": regime.get("regime"),
            "confidence": regime.get("confidence"),
            "action": implications.get("portfolio_action"),
            "message": implications.get("message"),
        },
        "holdings": _top_holdings(analysis.get("portfolio_rows") or []),
        "monitoring": [
            {
                "symbol": m.get("display"),
                "presentation": m.get("presentation"),
                "triggers": m.get("triggers"),
                "urgency": m.get("urgency"),
            }
            for m in (monitoring[:10] if isinstance(monitoring, list) else [])
            if isinstance(m, dict)
        ],
        "earnings_7d": earnings,
        "orders": orders or [],
        "links": links or {},
        "disclaimer": DISCLAIMER,
    }


def render_markdown(digest: dict[str, Any]) -> str:
    lines = [
        f"# Daily digest — {digest.get('run_id', '?')}",
        "",
        f"Generated: {digest.get('generated_at', '?')}",
        f"Status: {digest.get('run_status') or 'n/a'} | "
        f"Reconciliation: {digest.get('recon_status') or 'n/a'}",
        "",
        f"Stance: {digest.get('stance') or 'n/a'}",
    ]
    regime = digest.get("regime") or {}
    lines.append(
        f"Regime: {regime.get('regime') or 'n/a'} "
        f"({regime.get('confidence') if regime.get('confidence') is not None else 'n/a'})"
    )
    if regime.get("message"):
        lines.append(f"Action: {regime.get('message')}")
    lines.append("")

    holdings = digest.get("holdings") or []
    if holdings:
        lines.extend([
            "## Top holdings",
            "",
            "| Symbol | Signal | Value EUR | Weight | P&L |",
            "|---|---|---|---|---|",
        ])
        for h in holdings:
            weight = h.get("weight_pct")
            pnl = h.get("pnl_pct")
            lines.append(
                f"| {h.get('symbol')} | {h.get('signal')} | {h.get('value_eur', 0):,.2f} | "
                f"{'' if weight is None else f'{float(weight):.2f}%'} | "
                f"{'' if pnl is None else f'{float(pnl):+.2f}%'} |"
            )
        lines.append("")

    monitoring = digest.get("monitoring") or []
    if monitoring:
        lines.extend(["## Monitoring", ""])
        for item in monitoring:
            lines.append(
                f"- {item.get('symbol')}: {item.get('presentation')} "
                f"({item.get('triggers') or 'no trigger'})"
            )
        lines.append("")

    earnings = digest.get("earnings_7d") or {}
    if isinstance(earnings, dict) and (earnings.get("in_window") or earnings.get("next_after")):
        lines.extend(["## Earnings", ""])
        for item in earnings.get("in_window") or []:
            lines.append(f"- {item.get('display')}: {item.get('date')} ({item.get('status')})")
        nxt = earnings.get("next_after")
        if isinstance(nxt, dict):
            lines.append(f"- next: {nxt.get('display')}: {nxt.get('date')} ({nxt.get('status')})")
        lines.append("")

    orders = digest.get("orders") or []
    lines.extend(["## Orders executed / attempted", ""])
    if orders:
        lines.extend([
            "| Mode | Symbol | Side | Qty | Status | Broker order |",
            "|---|---|---|---|---|---|",
        ])
        for o in orders:
            lines.append(
                f"| {o.get('mode')} | {o.get('symbol')} | {o.get('side')} | "
                f"{o.get('quantity')} | {o.get('status')} | {o.get('broker_order_id') or '-'} |"
            )
    else:
        lines.append("No orders today.")
    lines.append("")

    links = digest.get("links") or {}
    if links:
        lines.extend(["## Reports", ""])
        lines.extend(f"- {name}: {path}" for name, path in links.items())
        lines.append("")
    lines.extend([digest.get("disclaimer", DISCLAIMER), ""])
    return "\n".join(lines)


def write_digest(
    digest: dict[str, Any],
    out_dir: str | Path = DEFAULT_OUT,
    *,
    date: str | None = None,
) -> dict[str, Path]:
    out = Path(out_dir)
    out.mkdir(parents=True, exist_ok=True)
    stem = date or datetime.now().strftime("%Y-%m-%d")
    md = out / f"digest_{stem}.md"
    js = out / f"digest_{stem}.json"
    md.write_text(render_markdown(digest), encoding="utf-8")
    js.write_text(json.dumps(digest, indent=2, ensure_ascii=False, default=str), encoding="utf-8")
    return {"markdown": md, "json": js}
