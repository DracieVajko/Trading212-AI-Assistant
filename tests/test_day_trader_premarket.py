from __future__ import annotations

from pathlib import Path

from investment_engine.day_trader.config import DayTraderConfig
from investment_engine.day_trader.premarket import run_premarket


def test_premarket_empty_watchlist(tmp_path: Path):
    class R:
        ok = True
        payload = {"hits": []}
        exit_code = 0
        stdout = ""
        stderr = ""
        duration_s = 0.0

    def fake_runner(script, args, timeout, json_mode, cwd, env):
        return R()

    cfg = DayTraderConfig()
    # No discovery_cfg means "load config", so disable it explicitly to keep
    # this legacy test offline (no spark requests).
    out = run_premarket(cfg, fake_runner, tmp_path, discovery_cfg={"enabled": False})
    assert out["status"] in ("OK", "DEGRADED")
    assert out["watchlist"].get("hits") == []


def test_premarket_without_discovery_cfg_uses_config_fallback(tmp_path: Path, monkeypatch):
    """An omitted discovery_cfg still applies the shortlist via config fallback."""
    from investment_engine.discovery import shortlist as sl

    seen: dict[str, object] = {}

    class R:
        ok = True
        payload = {"hits": [{"symbol": "AAPL"}], "symbols": ["AAPL"]}
        exit_code = 0
        stdout = ""
        stderr = ""
        duration_s = 0.0

    calls: list[list[str]] = []

    def fake_runner(script, args, timeout, json_mode, cwd, env):
        calls.append(list(args))
        return R()

    fallback_cfg = {
        "enabled": True,
        "shortlist_size": 1,
        "sector_etfs_enabled": False,
        "manual_tickers": ["PDD"],
    }

    def fake_load_cfg(path=None):
        seen["fallback_read"] = True
        return dict(fallback_cfg)

    def fake_universe(config, discovery_cfg=None, portfolio_symbols=None):
        seen["universe_cfg"] = discovery_cfg
        return ["PDD"]

    def fake_closes(symbols, loader=None):
        return {
            sym: {
                "closes": [10.0 + i * 0.4 for i in range(70)],
                "avg_dollar_volume": 6e6,
            }
            for sym in symbols
        }

    monkeypatch.setattr(sl, "load_discovery_cfg", fake_load_cfg)
    monkeypatch.setattr(sl, "build_tracked_universe", fake_universe)
    monkeypatch.setattr(sl, "load_closes", fake_closes)
    monkeypatch.setattr(sl, "_load_day_trader_config", lambda: DayTraderConfig())

    out = run_premarket(DayTraderConfig(), fake_runner, tmp_path)

    assert seen["fallback_read"] is True
    assert seen["universe_cfg"] == fallback_cfg
    assert out["symbols"] == ["PDD"]
    assert out["watchlist"]["symbols"] == ["PDD"]
    assert (tmp_path / "trader" / "discovery_shortlist.json").is_file()
    # News/analyst must see the shortlisted symbol, not the scanner hit.
    assert any("PDD" in args and "AAPL" not in args for args in calls)
