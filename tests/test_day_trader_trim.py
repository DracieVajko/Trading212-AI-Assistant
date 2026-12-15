"""Profit-trim ticket planning (pure, offline)."""

from __future__ import annotations

from investment_engine.day_trader.trim import build_trim_tickets


def _row(symbol, qty, value, pnl):
    return {"symbol": symbol, "quantity": qty, "value_eur": value, "pnl_eur": pnl}


def test_trims_a_winning_position() -> None:
    # 100 invested, now worth 120: +20% profit.
    tickets = build_trim_tickets([_row("AAPL", 10, 120.0, 20.0)])
    ticket = tickets["AAPL"]
    assert ticket["side"] == "SELL"
    assert ticket["quantity"] == 3.0  # 30% of 10 shares
    assert "profit trim" in ticket["reason"]


def test_skips_below_profit_threshold() -> None:
    assert build_trim_tickets([_row("AAPL", 10, 105.0, 5.0)], profit_pct=10.0) == {}


def test_caps_the_order_value() -> None:
    # 30% of 2000 EUR would be 600, capped at 150 (20 EUR per share -> 7.5).
    tickets = build_trim_tickets([_row("NVDA", 100, 2000.0, 500.0)], max_order_eur=150.0)
    assert tickets["NVDA"]["quantity"] == 7.5


def test_skips_dust_trim() -> None:
    # 30% of 25 EUR = 7.5, below the 10 EUR minimum.
    assert build_trim_tickets([_row("KO", 10, 25.0, 5.0)], min_order_eur=10.0) == {}


def test_aggregates_lots_of_one_symbol() -> None:
    tickets = build_trim_tickets([
        _row("AAPL", 5, 60.0, 10.0),
        _row("AAPL", 5, 60.0, 10.0),
    ])
    assert len(tickets) == 1
    assert tickets["AAPL"]["quantity"] == 3.0


def test_never_sells_more_than_held() -> None:
    tickets = build_trim_tickets(
        [_row("TSLA", 0.2, 100.0, 20.0)], trim_pct=100.0, max_order_eur=1e9
    )
    assert tickets["TSLA"]["quantity"] == 0.2


def test_ignores_invalid_rows() -> None:
    assert build_trim_tickets([
        {},
        _row("", 1, 100.0, 10.0),
        _row("X", 0, 100.0, 10.0),
        _row("Y", 1, 0.0, 10.0),
    ]) == {}


def test_config_reads_profit_trim_fields() -> None:
    from investment_engine.day_trader.config import DayTraderConfig

    cfg = DayTraderConfig.from_mapping(
        {"execution": {"profit_trim_pct": 50, "profit_trim_max_order_eur": 300}}
    )
    assert cfg.execution.profit_trim_pct == 50.0
    assert cfg.execution.profit_trim_max_order_eur == 300.0
    assert cfg.execution.profit_trim_enabled is True
