from __future__ import annotations

from pathlib import Path

from investment_engine.day_trader.config import DayTraderConfig
from investment_engine.day_trader.universe_builder import (
    build_universe_symbols,
    write_universe_file,
)


def test_build_universe_prioritises_extras_and_portfolio(monkeypatch):
    monkeypatch.setattr(
        "investment_engine.discovery.universe.build_universe",
        lambda **kwargs: ["AAPL", "MSFT"],
    )
    cfg = DayTraderConfig.from_mapping({
        "universe": {
            "extra_symbols": ["EXI2.DE", "0700.HK"],
            "include_portfolio": True,
            "include_sp500": True,
            "max_symbols": 10,
        }
    })
    # Sector ETFs are reserved entries now; disable them so this test keeps
    # checking extras/portfolio priority rather than the reserved bundle.
    symbols = build_universe_symbols(
        cfg,
        portfolio_symbols=["NVDA_US_EQ"],
        discovery_cfg={"sector_etfs_enabled": False, "manual_tickers": []},
    )
    assert symbols[0] == "EXI2.DE"
    assert "NVDA" in symbols
    assert "AAPL" in symbols
    assert len(symbols) == len(set(symbols))


def test_build_universe_cap(monkeypatch):
    monkeypatch.setattr(
        "investment_engine.discovery.universe.build_universe",
        lambda **kwargs: ["AAPL", "MSFT", "NVDA", "AMZN", "META"],
    )
    cfg = DayTraderConfig.from_mapping({
        "universe": {"extra_symbols": ["EXI2.DE"], "max_symbols": 3}
    })
    symbols = build_universe_symbols(
        cfg,
        portfolio_symbols=None,
        discovery_cfg={"sector_etfs_enabled": False, "manual_tickers": []},
    )
    assert len(symbols) == 3
    assert symbols[0] == "EXI2.DE"


def test_write_universe_file(tmp_path: Path):
    out = write_universe_file(["AAPL", "EXI2.DE"], tmp_path / "universe.txt")
    text = out.read_text(encoding="utf-8")
    assert "AAPL|AAPL" in text
    assert "EXI2.DE|EXI2.DE" in text
