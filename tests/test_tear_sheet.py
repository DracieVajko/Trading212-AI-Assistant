"""Tests for the advisory backtest tear sheet (Markdown + HTML)."""

from __future__ import annotations

import pytest

from investment_engine.backtesting import tear_sheet


def _result() -> dict:
    return {
        "run_id": "abc123",
        "strategy_name": "tech_pie_pullback_v1",
        "metrics": {
            "cagr": 0.12,
            "sharpe_ratio": 1.4,
            "sortino_ratio": 1.9,
            "calmar_ratio": 0.8,
            "max_drawdown": 0.15,
            "win_rate": 0.55,
            "turnover": 1.2,
            "trade_count": 42,
        },
        "costs": {"total_eur": 123.4},
        "benchmark": {"cagr": 0.08, "sharpe_ratio": 1.0},
    }


def test_markdown_contains_key_metrics() -> None:
    text = tear_sheet.render_markdown(_result())
    for token in ("CAGR", "Sharpe", "Sortino", "Calmar", "Max drawdown", "Win rate", "Trades", "abc123"):
        assert token in text


def test_html_contains_table() -> None:
    html = tear_sheet.render_html(_result())
    assert "<table>" in html
    assert "Sharpe" in html
    assert "<html" in html


def test_empty_result() -> None:
    text = tear_sheet.render_markdown({})
    assert "run_id" in text
    assert "n/a" in text


def test_html_escaping() -> None:
    result = _result()
    result["strategy_name"] = "<script>x</script>"
    html = tear_sheet.render_html(result)
    assert "<script>" not in html
    assert "&lt;script&gt;" in html
