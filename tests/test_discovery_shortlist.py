"""Offline tests for the light Discovery 2 shortlist scorer.

No Yahoo, no network and no broker calls: the data loader is injected, the
universe builder is stubbed and every state root is a tmp path.
"""

from __future__ import annotations

import json
import logging
from pathlib import Path
from urllib.parse import parse_qs, urlparse

import pytest

from investment_engine.day_trader import premarket as pm
from investment_engine.day_trader.config import DayTraderConfig
from investment_engine.day_trader.runner import ToolResult
from investment_engine.day_trader.state import ensure_state_root, write_json
from investment_engine.discovery import shortlist as sl
import investment_engine.day_trader as dt
import investment_engine.day_trader.broker.t212_orders as t212_orders
import investment_engine.history as hist
import portfolio_ai_assistant as pa


LOGGER_NAME = sl.__name__


def rising_closes(n: int = 70, start: float = 10.0, step: float = 0.4) -> list[float]:
    return [round(start + i * step, 4) for i in range(n)]


def good_data(score: float = 8.0) -> dict:
    return {"closes": rising_closes(), "avg_dollar_volume": 6e6}


def fake_row(symbol: str, score: float, manual: bool = False, status: str = "OK") -> dict:
    return {
        "symbol": symbol,
        "score": score,
        "status": status,
        "reasons": ["trend"] if status == "OK" else ["insufficient_data"],
        "reason": "" if status == "OK" else "insufficient_data",
        "source": "manual" if manual else "automatic",
        "held": False,
        "pattern_hit": False,
    }


def fake_loader(symbols, *, volume: float = 6e6, closes=None):
    series = rising_closes() if closes is None else closes
    return {
        str(sym).upper(): {"closes": list(series), "avg_dollar_volume": volume}
        for sym in symbols
    }


def no_network_config() -> DayTraderConfig:
    return DayTraderConfig.from_mapping({
        "universe": {
            "include_sp500": False,
            "include_nasdaq100": False,
            "include_portfolio": False,
            "extra_symbols": [],
        }
    })


# --------------------------------------------------------------- scoring


def test_score_symbol_weights():
    row = sl.score_symbol(
        "AAA", good_data(), is_manual=False, held=False, pattern_hit=True
    )
    assert row["status"] == "OK"
    assert row["score"] >= 6.0
    assert "trend" in row["reasons"]
    assert row["source"] == "automatic"
    assert row["pattern_hit"] is True


def test_insufficient_data_rejected():
    data = {"closes": rising_closes(10), "avg_dollar_volume": 6e6}
    row = sl.score_symbol("AAA", data, is_manual=False)
    assert row["status"] == "REJECT"
    assert row["reason"] == "insufficient_data"
    assert row["score"] == 0.0


def test_price_below_floor_rejected():
    data = {"closes": rising_closes(70, start=4.0, step=0.01), "avg_dollar_volume": 6e6}
    row = sl.score_symbol("AAA", data, is_manual=False)
    assert row["status"] == "REJECT"
    assert row["reason"] == "price_below_floor"


def test_manual_reject_keeps_reason():
    data = {"closes": rising_closes(10), "avg_dollar_volume": 6e6}
    row = sl.score_symbol("MAN", data, is_manual=True, held=True)
    assert row["status"] == "REJECT"
    assert row["source"] == "manual"
    assert row["held"] is True
    selected = sl.select_shortlist([row], ["MAN"], size=8, watchlist_limit=20)
    assert [r["symbol"] for r in selected] == ["MAN"]
    assert selected[0]["reason"] == "insufficient_data"


# -------------------------------------------------------------- selection


def test_manual_tickers_never_dropped():
    manual = [f"M{i:02d}" for i in range(12)]
    scores = [fake_row(s, 1.0, manual=True) for s in manual]
    scores += [fake_row(f"A{i:02d}", 9.0 - i) for i in range(10)]

    rows = sl.select_shortlist(scores, manual, size=8, watchlist_limit=20)

    symbols = [r["symbol"] for r in rows]
    assert set(manual) <= set(symbols)
    assert symbols[:len(manual)] == manual
    assert len(symbols) <= 20


def test_watchlist_limit_expands_for_manual(caplog):
    manual = [f"M{i:02d}" for i in range(25)]
    scores = [fake_row(s, 1.0, manual=True) for s in manual]
    scores += [fake_row("AUTO", 10.0)]

    with caplog.at_level(logging.WARNING, logger=LOGGER_NAME):
        rows = sl.select_shortlist(scores, manual, size=8, watchlist_limit=20)

    symbols = [r["symbol"] for r in rows]
    assert len(symbols) == 25
    assert set(manual) <= set(symbols)
    assert "watchlist_limit" in caplog.text


def test_automatic_ties_and_dedupe():
    manual = ["MAN"]
    scores = [
        fake_row("MAN", 1.0, manual=True),
        fake_row("AAA", 5.0),
        fake_row("BBB", 7.0),
        fake_row("AAA", 9.0),
        fake_row("LOW", 2.0, status="REJECT"),
    ]
    rows = sl.select_shortlist(scores, manual, size=2, watchlist_limit=20)
    assert [r["symbol"] for r in rows] == ["MAN", "BBB", "AAA"]
    assert "LOW" not in [r["symbol"] for r in rows]


# ---------------------------------------------------------- data loading


def test_spark_batch_failure_skipped(caplog):
    calls: list[list[str]] = []

    def loader(batch):
        calls.append(list(batch))
        if "BAD" in batch:
            raise RuntimeError("spark exploded")
        return fake_loader(batch)

    symbols = [f"GOOD{i:02d}" for i in range(20)] + ["BAD", "CCC"]
    with caplog.at_level(logging.WARNING, logger=LOGGER_NAME):
        data = sl.load_closes(symbols, loader=loader)

    # The batch containing BAD is skipped; the first batch is still scored.
    assert set(data) == set(symbols[:20])
    assert data["GOOD00"]["closes"] == rising_closes()
    assert data["GOOD00"]["avg_dollar_volume"] == 6e6
    assert [len(batch) for batch in calls] == [20, 2]
    assert "batch" in caplog.text.lower()


def test_default_loader_uses_spark_batches(monkeypatch):
    symbols = [f"S{i:02d}" for i in range(25)]
    urls: list[str] = []

    class Response:
        def __init__(self, payload):
            self._payload = payload

        def json(self):
            return self._payload

        def raise_for_status(self):
            return None

    def fake_get(url, **kwargs):
        urls.append(url)
        requested = parse_qs(urlparse(url).query)["symbols"][0].split(",")
        return Response({
            "spark": {
                "result": [{
                    "symbol": sym,
                    "response": [{
                        "meta": {
                            "symbol": sym,
                            "regularMarketPrice": 12.0,
                            "regularMarketVolume": 600_000,
                        },
                        "timestamp": [1, 2],
                        "indicators": {"quote": [{"close": [10.0, 12.0]}]},
                    }],
                } for sym in requested],
            }
        })

    monkeypatch.setattr(sl.requests, "get", fake_get)
    data = sl.load_closes(symbols)

    assert len(urls) == 2
    assert len(parse_qs(urlparse(urls[0]).query)["symbols"][0].split(",")) == 20
    assert len(parse_qs(urlparse(urls[1]).query)["symbols"][0].split(",")) == 5
    assert all("range=3mo" in url and "interval=1d" in url for url in urls)
    assert set(data) == set(symbols)
    assert data["S00"]["closes"] == [10.0, 12.0]
    assert data["S00"]["avg_dollar_volume"] == 12.0 * 600_000


def test_default_loader_maps_dashed_symbols_back(monkeypatch):
    class Response:
        def json(self):
            return {"spark": {"result": [{
                "symbol": "BRK-B",
                "response": [{
                    "meta": {"regularMarketPrice": 10.0, "regularMarketVolume": 1_000_000},
                    "timestamp": [1],
                    "indicators": {"quote": [{"close": [10.0]}]},
                }],
            }]}}

        def raise_for_status(self):
            return None

    monkeypatch.setattr(sl.requests, "get", lambda url, **kwargs: Response())
    data = sl.load_closes(["BRK.B"])
    assert set(data) == {"BRK.B"}


# ------------------------------------------------------------ file output


def test_write_shortlist_json(tmp_path):
    rows = [
        {"symbol": "PDD", "score": 8.0, "status": "OK", "reasons": ["trend"],
         "source": "manual", "held": False},
        {"symbol": "AAPL", "score": 6.0, "status": "OK", "reasons": ["trend"],
         "source": "automatic", "held": True},
    ]
    path = sl.write_shortlist(tmp_path, rows, size=8)
    assert path == tmp_path / "trader" / "discovery_shortlist.json"
    payload = json.loads(path.read_text(encoding="utf-8"))
    assert payload["generated_at"]
    assert payload["size"] == 8
    assert payload["tickers"] == rows
    for row in payload["tickers"]:
        assert {"score", "reasons", "source", "held"} <= set(row)


# -------------------------------------------------- watchlist integration


def _seed_watchlist(root: Path, hits: list[dict]) -> bytes:
    root = ensure_state_root(root)
    path = root / "trader" / "watchlist.json"
    write_json(path, {
        "generated_at": "scanner-run",
        "hits": hits,
        "symbols": [h["symbol"] for h in hits],
    })
    return path.read_bytes()


def test_apply_shortlist_to_watchlist_happy_path(tmp_path, monkeypatch):
    root = ensure_state_root(tmp_path)
    _seed_watchlist(tmp_path, [
        {"symbol": "AAPL", "setups": ["breakout_20d"], "price": 190.0, "rsi": 61.0},
        {"symbol": "TSLA", "setups": [], "price": 250.0},
    ])
    unst = [str(h["symbol"]) for h in json.loads(
        (root / "trader" / "watchlist.json").read_text(encoding="utf-8")
    )["hits"]]
    monkeypatch.setattr(sl, "build_tracked_universe",
                        lambda config, discovery_cfg=None, portfolio_symbols=None: unst + ["PDD"])

    def loader(symbols):
        data = fake_loader(symbols)
        data["TSLA"] = {
            "closes": rising_closes(70, start=20.0, step=0.01),
            "avg_dollar_volume": 1e6,  # below the liquidity threshold
        }
        return data

    result = sl.apply_shortlist_to_watchlist(
        tmp_path,
        discovery_cfg={"manual_tickers": ["PDD"], "shortlist_size": 2, "enabled": True},
        held=["TSLA"],
        portfolio_symbols=["AAPL"],
        config=no_network_config(),
        loader=loader,
    )

    assert result["applied"] is True
    assert result["symbols"] == ["PDD", "AAPL", "TSLA"]
    payload = json.loads((root / "trader" / "watchlist.json").read_text(encoding="utf-8"))
    assert payload["symbols"] == result["symbols"]
    hits = {h["symbol"]: h for h in payload["hits"]}
    assert hits["AAPL"]["setups"] == ["breakout_20d"]  # scanner fields retained
    assert hits["AAPL"]["price"] == 190.0
    assert hits["AAPL"]["pattern_hit"] is True
    assert hits["AAPL"]["source"] == "automatic"
    assert hits["TSLA"]["held"] is True
    assert hits["PDD"]["source"] == "manual"
    assert (root / "trader" / "discovery_shortlist.json").is_file()


def test_apply_shortlist_manual_reject_still_tracked(tmp_path, monkeypatch):
    root = ensure_state_root(tmp_path)
    _seed_watchlist(tmp_path, [])
    monkeypatch.setattr(sl, "build_tracked_universe",
                        lambda config, discovery_cfg=None, portfolio_symbols=None: ["PDD"])

    def loader(symbols):
        return {"PDD": {"closes": rising_closes(10), "avg_dollar_volume": 6e6}}

    result = sl.apply_shortlist_to_watchlist(
        tmp_path,
        discovery_cfg={"manual_tickers": ["PDD"], "shortlist_size": 8},
        config=no_network_config(),
        loader=loader,
    )
    assert result["symbols"] == ["PDD"]
    hit = json.loads((root / "trader" / "watchlist.json").read_text(encoding="utf-8"))["hits"][0]
    assert hit["status"] == "REJECT"
    assert hit["reason"] == "insufficient_data"


def test_apply_shortlist_fail_open_keeps_watchlist(tmp_path, monkeypatch):
    original = _seed_watchlist(tmp_path, [{"symbol": "AAPL", "price": 190.0}])
    monkeypatch.setattr(sl, "load_closes", lambda *a, **k: (_ for _ in ()).throw(RuntimeError("boom")))

    result = sl.apply_shortlist_to_watchlist(
        tmp_path,
        discovery_cfg={"enabled": True, "manual_tickers": ["PDD"]},
        config=no_network_config(),
    )
    assert result["applied"] is False
    assert result["symbols"] == ["AAPL"]
    assert result["reason"]
    assert (tmp_path / "trader" / "watchlist.json").read_bytes() == original
    assert not (tmp_path / "trader" / "discovery_shortlist.json").exists()


def test_apply_shortlist_disabled_keeps_watchlist(tmp_path, monkeypatch):
    original = _seed_watchlist(tmp_path, [{"symbol": "AAPL"}])

    def explode(*args, **kwargs):
        raise AssertionError("disabled shortlist must not fetch data")

    monkeypatch.setattr(sl, "load_closes", explode)
    result = sl.apply_shortlist_to_watchlist(
        tmp_path,
        discovery_cfg={"enabled": False, "manual_tickers": ["PDD"]},
        config=no_network_config(),
    )
    assert result["applied"] is False
    assert result["reason"] == "disabled"
    assert (tmp_path / "trader" / "watchlist.json").read_bytes() == original
    assert not (tmp_path / "trader" / "discovery_shortlist.json").exists()


def test_apply_shortlist_no_candidates_keeps_watchlist(tmp_path):
    original = _seed_watchlist(tmp_path, [{"symbol": "AAPL"}])
    result = sl.apply_shortlist_to_watchlist(
        tmp_path,
        discovery_cfg={"shortlist_size": 8},
        config=no_network_config(),
        loader=lambda symbols: {},
    )
    assert result["applied"] is False
    assert result["reason"] == "no_candidates"
    assert (tmp_path / "trader" / "watchlist.json").read_bytes() == original


# ------------------------------------- premarket / plan-path integration


def _scanner_runner(calls: list[tuple[str, list[str]]]):
    """A runner whose daily scanner yields AAPL/TSLA and whose tools are empty."""
    def fake_runner(script, args, timeout, json_mode, cwd, env):
        calls.append((str(script), list(args)))
        if "scan.py" in str(script):
            return ToolResult(True, 0, payload={
                "generated_at": "scanner-run",
                "hits": [
                    {"symbol": "AAPL", "setups": ["breakout_20d"]},
                    {"symbol": "TSLA", "setups": []},
                ],
                "symbols": ["AAPL", "TSLA"],
            })
        return ToolResult(True, 0, payload={})

    return fake_runner


def test_premarket_applies_shortlist(tmp_path, monkeypatch):
    """premarket re-reads the shortlisted watchlist before news/analyst."""
    calls: list[tuple[str, list[str]]] = []
    seen: dict[str, object] = {}

    def fake_apply(state_root, discovery_cfg=None, **kwargs):
        seen["cfg"] = discovery_cfg
        seen["kwargs"] = kwargs
        path = Path(state_root) / "trader" / "watchlist.json"
        doc = json.loads(path.read_text(encoding="utf-8"))
        doc["hits"] = [{"symbol": "PDD", "source": "manual"}]
        doc["symbols"] = ["PDD"]
        path.write_text(json.dumps(doc), encoding="utf-8")
        return {"applied": True, "symbols": ["PDD"], "reason": "ok"}

    monkeypatch.setattr(sl, "apply_shortlist_to_watchlist", fake_apply)
    payload = pm.run_premarket(
        DayTraderConfig(), _scanner_runner(calls), tmp_path,
        discovery_cfg={"enabled": True, "manual_tickers": ["PDD"]},
    )

    assert seen["cfg"] == {"enabled": True, "manual_tickers": ["PDD"]}
    assert seen["kwargs"].get("portfolio_symbols") == []
    assert payload["symbols"] == ["PDD"]
    assert payload["watchlist"]["symbols"] == ["PDD"]
    on_disk = json.loads((tmp_path / "trader" / "watchlist.json").read_text(encoding="utf-8"))
    assert on_disk["symbols"] == ["PDD"]
    # News and analyst must receive the shortlisted symbol, not scanner hits.
    news = [args for script, args in calls if "news.py" in script]
    analyst = [args for script, args in calls if "facts.py" in script]
    assert len(news) == 1 and "PDD" in news[0][1] and "AAPL" not in news[0][1]
    assert len(analyst) == 1 and analyst[0][0] == "PDD"


def test_plan_path_applies_shortlist():
    """The main path wires discovery2 into both premarket calls and the plan."""
    src = (Path(__file__).resolve().parents[1] / "portfolio_ai_assistant.py").read_text(
        encoding="utf-8"
    )
    assert src.count("run_premarket(") == 2
    assert src.count('discovery_cfg=raw_settings.get("discovery2", {})') == 2
    assert "from investment_engine.discovery.shortlist import apply_shortlist_to_watchlist" in src
    assert src.index("apply_shortlist_to_watchlist(") < src.index("run_planning(")


def _run_plan_cli(
    monkeypatch, tmp_path, *, watchlist_exists: bool,
    flags: tuple[str, ...] = ("--day-trader-plan",),
) -> list[tuple[str, object]]:
    """Drive main() with day-trader flags offline and record the stub call order."""
    import sys

    state_root = tmp_path / "state"
    (state_root / "trader").mkdir(parents=True)
    if watchlist_exists:
        (state_root / "trader" / "watchlist.json").write_text(
            json.dumps({"hits": [{"symbol": "AAPL"}]}), encoding="utf-8"
        )
    cfg_path = tmp_path / "config.json"
    cfg_path.write_text(json.dumps({
        "settings": {
            "day_trader": {"state_dir": str(state_root)},
            "discovery2": {"enabled": True, "manual_tickers": ["PDD"]},
        }
    }), encoding="utf-8")

    order: list[tuple[str, object]] = []

    def fake_premarket(config, runner=None, state_root=None, discovery_cfg=None, **kwargs):
        order.append(("premarket", discovery_cfg))
        return {"status": "OK"}

    def fake_planning(config, runner=None, state_root=None):
        order.append(("planning", None))
        return {"plan_status": "OK", "plan_symbol": "PDD", "status": "OK"}

    def fake_apply(root, discovery_cfg=None, **kwargs):
        order.append(("shortlist", discovery_cfg))
        return {"applied": True, "symbols": ["PDD"]}

    def fake_report(root, payload, out_dir):
        order.append(("report", None))
        return tmp_path / "report.md"

    class FakeClient:
        def __init__(self, environment, api_key, api_secret=""):
            pass

        def get_positions(self):
            return [{"instrument": {"ticker": "AAPL"}}]

    monkeypatch.setattr(dt, "run_premarket", fake_premarket)
    monkeypatch.setattr(dt, "run_planning", fake_planning)
    monkeypatch.setattr(dt, "write_day_trader_report", fake_report)
    monkeypatch.setattr(t212_orders, "T212OrderClient", FakeClient)
    # main() holds the helper in its own module namespace; patch that binding.
    monkeypatch.setattr(pa, "apply_shortlist_to_watchlist", fake_apply)
    monkeypatch.setattr(pa, "ensure_project_cwd", lambda: None)
    monkeypatch.setattr(pa, "load_secrets", lambda: None)
    monkeypatch.setattr(pa, "setup_logging", lambda folder: tmp_path / "run.log")
    monkeypatch.setattr(pa, "setup_debug_layer", lambda run_id: tmp_path / "debug")
    monkeypatch.setattr(hist, "ensure_history_readme", lambda: None)
    monkeypatch.setattr(sys, "argv", ["prog", "--config", str(cfg_path), *flags])

    assert pa.main() == 0
    return order


def test_plan_runtime_applies_shortlist_once_when_premarket_runs(monkeypatch, tmp_path):
    """No explicit helper call when premarket already applied the shortlist."""
    order = _run_plan_cli(monkeypatch, tmp_path, watchlist_exists=False)
    assert [name for name, _ in order] == ["premarket", "planning"]
    assert order[0][1] == {"enabled": True, "manual_tickers": ["PDD"]}


def test_plan_runtime_applies_shortlist_when_watchlist_reused(monkeypatch, tmp_path):
    """A reused scanner watchlist gets the explicit shortlist before planning."""
    order = _run_plan_cli(monkeypatch, tmp_path, watchlist_exists=True)
    assert [name for name, _ in order] == ["shortlist", "planning"]
    assert order[0][1] == {"enabled": True, "manual_tickers": ["PDD"]}


def test_combined_flags_apply_shortlist_once(monkeypatch, tmp_path):
    """Brief + plan in one invocation: premarket scores once, plan reuses it."""
    order = _run_plan_cli(
        monkeypatch, tmp_path, watchlist_exists=True,
        flags=("--day-trader", "--day-trader-plan"),
    )
    relevant = [(name, cfg) for name, cfg in order if name in ("premarket", "shortlist", "planning")]
    assert [name for name, _ in relevant] == ["premarket", "planning"]
    assert relevant[0][1] == {"enabled": True, "manual_tickers": ["PDD"]}


def test_premarket_import_has_no_shortlist_cycle():
    """Importing shortlist first must not cycle back through day_trader."""
    import subprocess
    import sys

    script = (
        "from investment_engine.discovery import shortlist; "
        "import investment_engine.day_trader as dt; "
        "assert callable(dt.run_premarket); print('OK')"
    )
    proc = subprocess.run(
        [sys.executable, "-c", script],
        cwd=Path(__file__).resolve().parents[1],
        capture_output=True,
        text=True,
        timeout=60,
    )
    assert proc.returncode == 0, proc.stderr


def test_disabled_keeps_scanner_watchlist(tmp_path, monkeypatch):
    """With discovery2 disabled, the real helper leaves the scanner watchlist."""
    calls: list[tuple[str, list[str]]] = []

    def explode(*args, **kwargs):
        raise AssertionError("disabled shortlist must not fetch data")

    monkeypatch.setattr(sl, "load_closes", explode)
    payload = pm.run_premarket(
        DayTraderConfig(), _scanner_runner(calls), tmp_path,
        discovery_cfg={"enabled": False},
    )

    assert payload["symbols"] == ["AAPL", "TSLA"]
    on_disk = json.loads((tmp_path / "trader" / "watchlist.json").read_text(encoding="utf-8"))
    assert [h["symbol"] for h in on_disk["hits"]] == ["AAPL", "TSLA"]
    assert not (tmp_path / "trader" / "discovery_shortlist.json").exists()
