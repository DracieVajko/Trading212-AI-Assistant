"""Tests for the unified Discovery 2 ticker universe.

Everything is offline: the Wikipedia fetch is monkeypatched and the config is a
tmp path. No broker, no secrets, no real portfolio_config.json.
"""

from __future__ import annotations

import json

import pytest

from investment_engine.day_trader.config import DayTraderConfig
from investment_engine.day_trader.universe_builder import build_universe_symbols
from investment_engine.discovery import universe as u
from investment_engine.discovery.universe import build_universe


DEFAULTS = {
    "enabled": True,
    "shortlist_size": 8,
    "sector_etfs_enabled": True,
    "manual_tickers": [],
}

_STUB_UNIVERSE = "investment_engine.discovery.universe.build_universe"


def test_sector_etfs_and_exi2_present():
    assert "EXI2.DE" in build_universe(include_sp500=False)
    assert {"SMH", "XLE", "XLU", "XLV", "ITA"} <= set(u.SECTOR_ETF_UNIVERSE)


def test_discovery_cfg_defaults(tmp_path):
    missing = tmp_path / "no-such-config.json"
    assert u.load_discovery_cfg(missing) == DEFAULTS


def test_load_discovery_cfg_reads_settings(tmp_path):
    path = tmp_path / "portfolio_config.json"
    path.write_text(
        json.dumps({
            "settings": {
                "discovery2": {
                    "enabled": False,
                    "shortlist_size": 12,
                    "sector_etfs_enabled": False,
                    "manual_tickers": ["pdd", "PDD", "exi2.de"],
                },
                "day_trader": {"universe": {"max_symbols": 3}},
            },
            "other": {"keep": True},
        }),
        encoding="utf-8",
    )
    assert u.load_discovery_cfg(path) == {
        "enabled": False,
        "shortlist_size": 12,
        "sector_etfs_enabled": False,
        "manual_tickers": ["PDD", "EXI2.DE"],
    }


@pytest.mark.parametrize("content", ["{ not json", "[]", '{"settings": []}'])
def test_load_discovery_cfg_malformed_falls_back_to_defaults(tmp_path, content):
    path = tmp_path / "portfolio_config.json"
    path.write_text(content, encoding="utf-8")
    assert u.load_discovery_cfg(path) == DEFAULTS


def test_manual_and_daytrader_sources_unified(monkeypatch):
    """Manual, extras, portfolio, auto and sector ETFs are all merged once."""
    monkeypatch.setattr(_STUB_UNIVERSE, lambda **kwargs: ["SPY", "QQQ"])
    cfg = DayTraderConfig.from_mapping({
        "universe": {
            "extra_symbols": ["ZZZ"],
            "include_portfolio": True,
            "include_sp500": True,
            # Room for 1 manual + 19 reserved ETFs + extras/portfolio; with a
            # smaller cap the reserved set alone would fill the universe.
            "max_symbols": 30,
        }
    })
    dcfg = {"manual_tickers": ["PDD"]}

    result = u.build_tracked_universe(
        cfg, discovery_cfg=dcfg, portfolio_symbols=["NVDA"]
    )

    assert result[0] == "PDD"
    assert result[1:1 + len(u.SECTOR_ETF_UNIVERSE)] == u.SECTOR_ETF_UNIVERSE
    for sym in ("PDD", "ZZZ", "SPY", "QQQ", "NVDA"):
        assert result.count(sym) == 1
    assert {"SMH", "XLE"} <= set(result)  # sector ETFs on by default


def test_sector_etfs_can_be_disabled(monkeypatch):
    monkeypatch.setattr(_STUB_UNIVERSE, lambda **kwargs: ["AAPL"])
    cfg = DayTraderConfig.from_mapping({
        "universe": {"extra_symbols": [], "max_symbols": 50}
    })
    result = u.build_tracked_universe(
        cfg, discovery_cfg={"sector_etfs_enabled": False}
    )
    assert result == ["AAPL"]


def test_build_tracked_universe_caps_and_keeps_manual_first(monkeypatch):
    monkeypatch.setattr(_STUB_UNIVERSE, lambda **kwargs: ["AAPL", "MSFT", "NVDA"])
    cfg = DayTraderConfig.from_mapping({
        "universe": {"extra_symbols": [], "max_symbols": 3}
    })
    result = u.build_tracked_universe(
        cfg,
        discovery_cfg={"manual_tickers": ["PDD"], "sector_etfs_enabled": False},
    )
    assert result == ["PDD", "AAPL", "MSFT"]


def test_sector_etfs_survive_large_automatic_list(monkeypatch):
    """A full Wikipedia fetch must not push the reserved ETF bundle past the cap."""
    automatic = [f"AUTO{i:04d}" for i in range(600)]
    monkeypatch.setattr(_STUB_UNIVERSE, lambda **kwargs: list(automatic))
    cfg = DayTraderConfig.from_mapping({
        "universe": {"extra_symbols": [], "max_symbols": 500}
    })
    result = u.build_tracked_universe(
        cfg, discovery_cfg={"sector_etfs_enabled": True, "manual_tickers": []}
    )
    assert len(result) == 500
    assert set(u.SECTOR_ETF_UNIVERSE) <= set(result)


def test_manual_count_above_cap_expands_effective_cap(monkeypatch, caplog):
    """Every reserved manual ticker survives even when max_symbols is smaller."""
    import logging

    manual = ["PDD", "EXI2.DE", "ZZZ", "AAA", "BBB"]
    monkeypatch.setattr(_STUB_UNIVERSE, lambda **kwargs: ["AAPL"])
    cfg = DayTraderConfig.from_mapping({
        "universe": {"extra_symbols": [], "max_symbols": 3}
    })
    with caplog.at_level(logging.WARNING, logger=u.__name__):
        result = u.build_tracked_universe(
            cfg,
            discovery_cfg={"manual_tickers": manual, "sector_etfs_enabled": False},
        )
    assert result == manual
    assert "max_symbols" in caplog.text


def test_reserved_entries_come_first_and_dedupe(monkeypatch):
    """Reserved entries lead; duplicates from later sources are not re-added."""
    monkeypatch.setattr(_STUB_UNIVERSE, lambda **kwargs: ["SPY", "QQQ", "AAPL"])
    cfg = DayTraderConfig.from_mapping({
        "universe": {
            "extra_symbols": ["ZZZ"],
            "include_portfolio": True,
            "include_sp500": True,
            "max_symbols": 50,
        }
    })
    result = u.build_tracked_universe(
        cfg,
        discovery_cfg={"manual_tickers": ["PDD"], "sector_etfs_enabled": True},
        portfolio_symbols=["NVDA"],
    )
    assert result[:1 + len(u.SECTOR_ETF_UNIVERSE)] == ["PDD", *u.SECTOR_ETF_UNIVERSE]
    assert result[1 + len(u.SECTOR_ETF_UNIVERSE):] == ["ZZZ", "NVDA", "AAPL"]
    assert result.count("SPY") == 1
    assert result.count("QQQ") == 1


def test_day_trader_builder_delegates_discovery_cfg(monkeypatch):
    """Existing callers can omit discovery_cfg; supplying it reaches the merge."""
    monkeypatch.setattr(_STUB_UNIVERSE, lambda **kwargs: ["SPY", "QQQ"])
    cfg = DayTraderConfig.from_mapping({
        "universe": {"extra_symbols": [], "max_symbols": 50}
    })
    dcfg = {"manual_tickers": ["PDD"], "sector_etfs_enabled": False}

    assert build_universe_symbols(cfg, discovery_cfg=dcfg) == ["PDD", "SPY", "QQQ"]
    assert "SPY" in build_universe_symbols(cfg)  # old call sites still work
