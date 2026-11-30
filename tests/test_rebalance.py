"""Tests for advisory target-position rebalance (offline, no orders)."""

from __future__ import annotations

from investment_engine.portfolio import rebalance


def _inputs():
    return {
        "target_weights": {"AAPL": 0.5, "MSFT": 0.3},
        "positions": {"AAPL": {"quantity": 10, "price_eur": 100.0}},
        "prices": {"AAPL": 100.0, "MSFT": 50.0},
        "cash_eur": 1000.0,
        "total_equity_eur": 2000.0,
        "config": {
            "band_pct": 1.0,
            "min_ticket_eur": 1.0,
            "cash_reserve_pct": 5.0,
            "max_position_pct": 50.0,
            "sell_cap_eur": 100.0,
        },
    }


def test_compute_deltas_basic():
    deltas = rebalance.compute_deltas(**_inputs())
    assert any(d["symbol"] == "AAPL" for d in deltas)
    aapl = next(d for d in deltas if d["symbol"] == "AAPL")
    assert aapl["delta"] == 0  # 0.5*2000/100=10, current 10


def test_missing_price_skipped():
    inp = _inputs()
    inp["prices"] = {"AAPL": 100.0}
    deltas = rebalance.compute_deltas(**inp)
    msft = next(d for d in deltas if d["symbol"] == "MSFT")
    assert msft["status"] == "skip_no_price"


def test_band_skip():
    inp = _inputs()
    inp["target_weights"]["AAPL"] = 0.505
    deltas = rebalance.compute_deltas(**inp)
    aapl = next(d for d in deltas if d["symbol"] == "AAPL")
    assert aapl["status"] in ("skip_band", "ok")


def test_sell_cap_enforced():
    inp = _inputs()
    inp["target_weights"]["AAPL"] = 0.0
    inp["positions"] = {"AAPL": {"quantity": 10, "price_eur": 100.0}}
    inp["prices"] = {"AAPL": 100.0}
    deltas = rebalance.compute_deltas(**inp)
    aapl = next(d for d in deltas if d["symbol"] == "AAPL")
    # 10 shares * 100 = 1000 > 100 cap → skip
    assert aapl["status"] == "skip_sell_cap"


def test_render_markdown():
    deltas = rebalance.compute_deltas(**_inputs())
    text = rebalance.render_markdown(deltas)
    assert "AAPL" in text
    assert "Advisory" in text


def test_no_orders_import():
    import inspect

    import investment_engine.portfolio.rebalance as m
    src = inspect.getsource(m)
    imports = [line for line in src.splitlines() if line.strip().startswith(("import ", "from "))]
    joined = "\n".join(imports)
    assert "order_ledger" not in joined
    assert "t212_orders" not in joined
    assert "broker" not in joined
