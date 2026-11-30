"""Markdown/HTML tear sheets from advisory backtest results."""

from __future__ import annotations

import html
from typing import Any

_METRICS = [
    ("CAGR", "cagr", "%"),
    ("Sharpe", "sharpe_ratio", ""),
    ("Sortino", "sortino_ratio", ""),
    ("Calmar", "calmar_ratio", ""),
    ("Max drawdown", "max_drawdown", "%"),
    ("Win rate", "win_rate", "%"),
    ("Turnover", "turnover", ""),
    ("Trades", "trade_count", ""),
]


def _value(metrics: dict[str, Any], key: str, suffix: str) -> str:
    value = metrics.get(key)
    if not isinstance(value, (int, float)):
        return "n/a"
    if suffix == "%":
        return f"{float(value) * 100:.2f}%"
    if isinstance(value, int):
        return str(value)
    return f"{float(value):.4f}"


def _rows(result: dict[str, Any]) -> list[tuple[str, str]]:
    metrics = result.get("metrics") if isinstance(result.get("metrics"), dict) else {}
    variants = result.get("all_metrics")
    if not metrics and isinstance(variants, dict):
        metrics = dict(variants.get("strategy") or {})
    rows = [(label, _value(metrics, key, suffix)) for label, key, suffix in _METRICS]
    costs = result.get("costs")
    if isinstance(costs, dict) and isinstance(costs.get("total_eur"), (int, float)):
        rows.append(("Costs", f"EUR {float(costs['total_eur']):.2f}"))
    benchmark = result.get("benchmark")
    if not isinstance(benchmark, dict) and isinstance(variants, dict):
        benchmark = dict(variants.get("buy_and_hold") or variants.get("periodic_rebalance") or {})
    if isinstance(benchmark, dict):
        rows.append(("Benchmark CAGR", _value(benchmark, "cagr", "%")))
        rows.append(("Benchmark Sharpe", _value(benchmark, "sharpe_ratio", "")))
    return rows


def _md_escape(value: str) -> str:
    return value.replace("|", "\\|").replace("<", "&lt;").replace(">", "&gt;")


def render_markdown(result: dict[str, Any]) -> str:
    if not isinstance(result, dict):
        result = {}
    run_id = _md_escape(str(result.get("run_id", "n/a")))
    strategy = _md_escape(str(result.get("strategy_name", "n/a")))
    lines = [
        f"# Backtest tear sheet — {run_id}",
        "",
        f"run_id: {run_id}",
        f"Strategy: {strategy}",
        "",
        "| Metric | Value |",
        "|---|---|",
    ]
    lines.extend(f"| {label} | {value} |" for label, value in _rows(result))
    lines.append("")
    lines.append("_Advisory research only — not executed._")
    return "\n".join(lines)


def render_html(result: dict[str, Any]) -> str:
    if not isinstance(result, dict):
        result = {}
    run_id = html.escape(str(result.get("run_id", "n/a")))
    strategy = html.escape(str(result.get("strategy_name", "n/a")))
    rows = "\n".join(
        f"<tr><td>{html.escape(label)}</td><td>{html.escape(value)}</td></tr>"
        for label, value in _rows(result)
    )
    return (
        "<!doctype html><html><head><meta charset='utf-8'>"
        f"<title>Backtest {run_id}</title></head><body>"
        f"<h1>Backtest tear sheet — {run_id}</h1><p>Strategy: {strategy}</p>"
        f"<table><tr><th>Metric</th><th>Value</th></tr>{rows}</table>"
        "<p><em>Advisory research only — not executed.</em></p>"
        "</body></html>"
    )
