"""Advisory report on local price-data freshness and gaps."""

from __future__ import annotations

import json
from datetime import datetime
from pathlib import Path
from typing import Any

from investment_engine.research import price_store

ROOT = Path(__file__).resolve().parents[2]
DEFAULT_DB_PATH = ROOT / "data" / "market_data.db"
DEFAULT_OUTPUT_JSON = ROOT / "reports" / "data_health.json"
DEFAULT_OUTPUT_MD = ROOT / "reports" / "data_health.md"


def check_symbols(
    symbols: list[str],
    db_path: str | Path = DEFAULT_DB_PATH,
    as_of: str | None = None,
    failed_tickers: list[str] | None = None,
) -> dict[str, Any]:
    as_of = as_of or datetime.now().strftime("%Y-%m-%d")
    failed = set(failed_tickers or [])
    report: dict[str, Any] = {
        "as_of": as_of,
        "symbols": {},
        "failed_tickers": sorted(failed),
        "total": len(symbols),
    }
    for symbol in symbols:
        info = price_store.freshness(symbol, db_path=db_path)
        gaps = price_store.missing_ranges(symbol, "2024-01-01", as_of, db_path=db_path)
        report["symbols"][symbol.upper()] = {
            "rows": info["rows"],
            "first_date": info["first_date"],
            "last_date": info["last_date"],
            "stale_days": info["stale_days"],
            "gaps": gaps,
            "failed": symbol.upper() in failed,
        }
    return report


def render_markdown(report: dict[str, Any]) -> str:
    lines = [
        "# Data health (advisory)",
        "",
        f"As of: {report.get('as_of', 'n/a')}",
        "",
        "| Symbol | Rows | Last date | Stale days | Gaps |",
        "|---|---|---|---|---|",
    ]
    for symbol, info in (report.get("symbols") or {}).items():
        lines.append(
            f"| {symbol} | {info['rows']} | {info['last_date'] or 'n/a'} | "
            f"{info['stale_days'] if info['stale_days'] is not None else 'n/a'} | "
            f"{len(info['gaps'])} |"
        )
    if report.get("failed_tickers"):
        lines.extend(["", "Failed tickers: " + ", ".join(report["failed_tickers"])])
    lines.extend(["", "_Advisory only — never executed._"])
    return "\n".join(lines)


def write_report(report: dict[str, Any], json_path: str | Path, md_path: str | Path) -> None:
    json_out = Path(json_path)
    md_out = Path(md_path)
    json_out.parent.mkdir(parents=True, exist_ok=True)
    md_out.parent.mkdir(parents=True, exist_ok=True)
    json_out.write_text(json.dumps(report, indent=2, default=str), encoding="utf-8")
    md_out.write_text(render_markdown(report), encoding="utf-8")
