# Discovery 2 Shortlist Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Add a CLI-managed, unified ticker watchlist and a light Discovery 2 shortlist that feeds only a few tickers into the existing day-trader decision/execution pipeline.

**Architecture:** Ticker ownership moves to Discovery 2. One config key holds the user's manual tickers; a unified universe builder merges them with automatic sources (S&P 500, Nasdaq-100, EU/China, sector ETFs). A small scorer uses batched 3-month daily closes, ranks automatic tickers and always keeps manual ones. The resulting shortlist replaces `watchlist.json` hits in both the premarket and plan paths; day trader remains the only component that rates, decides and places orders.

**Tech Stack:** Python 3.12, stdlib argparse/json/requests, pandas for scores, pytest, existing Yahoo spark endpoint via `vendor/day_trader_skill/trader-scanner/scan.py` conventions.

**Spec:** `docs/superpowers/specs/2026-11-27-discovery2-shortlist-design.md`

## Global Constraints

- Use `py -3.12` for every command; system `python` is 3.14.
- `portfolio_config.json` is gitignored; local config edits are never committed.
- Never read, print or grep secret files or key values; no secrets in config, logs, docs or tests.
- Tests must mock Yahoo/network and must never place broker orders.
- Do not modify `vendor/day_trader_skill/` code.
- Existing execution guard, per-symbol/day ledger, GTC exits, 100 EUR sell cap and live/demo toggles are untouched.
- Baseline: 1148 passed, 2 skipped; keep the full suite green.
- No new scheduled tasks or weekend runs.
- Commit locally per task; push only after explicit user confirmation.

## Review Focus

- **Manual ticker count > `shortlist_size`/`watchlist_limit`:** all manual tickers must survive — pinned in Task 3 (`test_manual_tickers_never_dropped`).
- **Bad/insufficient Yahoo data for EU or ETF symbols:** reject those auto tickers, keep manual ones, never crash — pinned in Task 3 (`test_insufficient_data_rejected`, `test_spark_batch_failure_skipped`).
- **`discovery2.enabled: false`:** skip generation, leave scanner watchlist and stale shortlist file untouched — pinned in Task 4 (`test_disabled_keeps_scanner_watchlist`).
- **Plan path reusing an existing `watchlist.json`:** shortlist must still refresh every run — pinned in Task 4 (`test_plan_path_applies_shortlist`).
- **Missing `discovery2` config keys:** defaults `enabled=True`, `shortlist_size=8`, `sector_etfs_enabled=True`, `manual_tickers=[]` — pinned in Task 2 (`test_discovery_cfg_defaults`).

---

### Task 1: CLI ticker management

**Files:**
- Create: `scripts/tickers.py`
- Modify: `docs/superpowers/specs/2026-11-27-discovery2-shortlist-design.md` (only if a decision changes)
- Test: `tests/test_tickers_cli.py`

**Interfaces:**
- Consumes: `portfolio_config.json` at `ROOT / "portfolio_config.json"`; overridable via module-level `CONFIG_PATH`.
- Produces: `load_config()`, `save_config(cfg)`, `cmd_add(args)`, `cmd_remove(args)`, `cmd_list(args)`, `main(argv=None)`; writes `settings.discovery2.manual_tickers` as a deduplicated uppercase list; also creates `enabled: true`, `shortlist_size: 8`, `sector_etfs_enabled: true` when absent.

- [ ] **Step 1: Write failing tests for add/remove/list roundtrip**

```python
def test_add_remove_list_roundtrip(tmp_path, monkeypatch):
    # CONFIG_PATH -> tmp_path/"portfolio_config.json" with {"settings": {}}
    # add EXI2.DE, pdd (twice) -> manual_tickers == ["EXI2.DE", "PDD"]
    # remove exi2.de -> ["PDD"]
```

- [ ] **Step 2: Add failing test for invalid symbol and no-network guarantee**

```python
def test_invalid_symbol_rejected(tmp_path, monkeypatch):
    # add "BAD SYMBOL" -> SystemExit / error, config unchanged
```

- [ ] **Step 3: Run tests to verify RED**

Run: `py -3.12 -m pytest tests/test_tickers_cli.py -q`
Expected: FAIL, `ModuleNotFoundError` or `AttributeError`.

- [ ] **Step 4: Implement `scripts/tickers.py`**

argparse subcommands `add`, `remove`, `list`. Normalise with `strip().upper()`; validate `^[A-Z0-9][A-Z0-9._-]{0,15}$`; atomic write via temp file + `os.replace`; `list` prints manual tickers and counts of automatic sources (from `discovery.universe.build_universe`, no network beyond that existing fetch — for tests inject an empty source list). No secret access.

- [ ] **Step 5: Run tests to verify GREEN**

Run: `py -3.12 -m pytest tests/test_tickers_cli.py -q`
Expected: PASS.

- [ ] **Step 6: Commit**

```bash
git add scripts/tickers.py tests/test_tickers_cli.py
git commit -m "feat: CLI for managing tracked tickers"
```

---

### Task 2: Unified universe and sector ETF defaults

**Files:**
- Modify: `investment_engine/discovery/universe.py`
- Modify: `investment_engine/day_trader/universe_builder.py`
- Test: `tests/test_discovery_universe.py`

**Interfaces:**
- Consumes: `DayTraderConfig` (`investment_engine.day_trader.config`), CLI keys from Task 1.
- Produces: `SECTOR_ETF_UNIVERSE: list[str]`, `load_discovery_cfg(path=None) -> dict` (defaults `enabled=True`, `shortlist_size=8`, `sector_etfs_enabled=True`, `manual_tickers=[]`), `build_tracked_universe(config: DayTraderConfig, discovery_cfg: Mapping[str, Any] | None = None, portfolio_symbols: Iterable[str] | None = None) -> list[str]`; `day_trader.universe_builder.build_universe_symbols(config, portfolio_symbols=None, discovery_cfg=None)` delegates to it.

- [ ] **Step 1: Write failing tests**

```python
def test_sector_etfs_and_exi2_present():
    assert "EXI2.DE" in build_universe(include_sp500=False)
    assert {"SMH", "XLE", "XLU", "XLV", "ITA"} <= set(SECTOR_ETF_UNIVERSE)

def test_discovery_cfg_defaults():
    assert load_discovery_cfg(nonexistent_path) == {
        "enabled": True, "shortlist_size": 8,
        "sector_etfs_enabled": True, "manual_tickers": [],
    }

def test_manual_and_daytrader_sources_unified():
    # monkeypatch build_universe -> ["SPY", "QQQ"]; cfg extras ["ZZZ"];
    # manual ["PDD"]; portfolio ["NVDA"]; max_symbols 10
    # result contains PDD, ZZZ, SPY, QQQ, NVDA exactly once
```

- [ ] **Step 2: Run tests to verify RED**

Run: `py -3.12 -m pytest tests/test_discovery_universe.py -q`
Expected: FAIL on missing names.

- [ ] **Step 3: Implement universe changes**

`SECTOR_ETF_UNIVERSE` defaults: technology `SMH, XLK, VGT, QQQ`; fuels `XLE, VDE, XOP`; electricity/utilities `XLU, VPU`; pharma `XLV, XPH, PJP`; defense `ITA, SHLD`; global `VWCE.DE, IWDA.L, VWRA.L, EIMI.L, SPY`. `build_tracked_universe` = manual + `config.universe.extra_symbols` + portfolio (when `include_portfolio`) + `build_universe(include_sp500, include_nasdaq100)` + sector ETFs (when enabled); dedupe, cap `config.universe.max_symbols`. Manual tickers are never excluded.

- [ ] **Step 4: Run tests to verify GREEN**

Run: `py -3.12 -m pytest tests/test_discovery_universe.py tests/test_tickers_cli.py -q`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add investment_engine/discovery/universe.py investment_engine/day_trader/universe_builder.py tests/test_discovery_universe.py
git commit -m "feat: unify ticker universe with sector ETF defaults"
```

---

### Task 3: Light score and shortlist module

**Files:**
- Create: `investment_engine/discovery/shortlist.py`
- Test: `tests/test_discovery_shortlist.py`

**Interfaces:**
- Consumes: `build_tracked_universe`, `load_discovery_cfg` (Task 2).
- Produces: `load_closes(symbols: Sequence[str], loader=None) -> dict[str, dict]`, `score_symbol(symbol: str, data: dict, is_manual: bool, held: bool = False, pattern_hit: bool = False) -> dict`, `select_shortlist(scores: Sequence[dict], manual_tickers: Sequence[str], size: int, watchlist_limit: int) -> list[dict]`, `write_shortlist(state_root, rows: list[dict], size: int) -> Path`, `apply_shortlist_to_watchlist(state_root, discovery_cfg=None, held=(), portfolio_symbols=None) -> dict`.

- [ ] **Step 1: Write failing tests for scoring and selection**

```python
def test_score_symbol_weights():
    # closes rising, SMA50>200, volume 6e6, pattern_hit True
    # score >= 6.0 and "trend" in reasons

def test_manual_tickers_never_dropped():
    # 12 manual tickers, size=8, watchlist_limit=20 -> all 12 returned

def test_watchlist_limit_expands_for_manual():
    # 25 manual, limit=20 -> 25 returned, warning logged

def test_insufficient_data_rejected():
    # 10 closes -> status REJECT, reason insufficient_data
```

- [ ] **Step 2: Add failing tests for data loading and file output**

```python
def test_spark_batch_failure_skipped():
    # loader raises for one batch -> other symbols still scored

def test_write_shortlist_json(tmp_path):
    # rows -> data/day_trader/trader/discovery_shortlist.json has
    # generated_at, size, and per-ticker score/reasons/source/held
```

- [ ] **Step 3: Run tests to verify RED**

Run: `py -3.12 -m pytest tests/test_discovery_shortlist.py -q`
Expected: FAIL on missing names.

- [ ] **Step 4: Implement `shortlist.py`**

`load_closes` uses Yahoo spark batches of 20, `range=3mo`, `interval=1d`, closes only; per-batch failures logged and skipped; returns `{"closes": [...], "avg_dollar_volume": float}`. `score_symbol`: close > SMA50 +1.5, SMA50 > SMA200 +1.5, 20-day return scaled 0..+2, avg dollar volume >= 5e6 +1, pattern hit +2 each capped +4; fewer than 60 closes or close < 5 → REJECT. `select_shortlist`: manual first (forced), automatic sorted by score until `size`, dedupe, cap at `watchlist_limit` but expand for manual. `apply_shortlist_to_watchlist`: read `trader/watchlist.json`, build tracked universe from config, score, select, write shortlist JSON, replace `hits` (retain scanner fields where present), update `symbols`, return `{"applied": bool, "symbols": [...], "reason": ...}`; on exception log warning and return `{"applied": False, ...}`.

- [ ] **Step 5: Run tests to verify GREEN**

Run: `py -3.12 -m pytest tests/test_discovery_shortlist.py -q`
Expected: PASS.

- [ ] **Step 6: Commit**

```bash
git add investment_engine/discovery/shortlist.py tests/test_discovery_shortlist.py
git commit -m "feat: light Discovery 2 shortlist scorer"
```

---

### Task 4: Wire shortlist into premarket and plan paths

**Files:**
- Modify: `investment_engine/day_trader/premarket.py`
- Modify: `portfolio_ai_assistant.py`
- Test: `tests/test_discovery_shortlist.py` (append integration tests)

**Interfaces:**
- Consumes: `apply_shortlist_to_watchlist` (Task 3).
- Produces: `run_premarket(config, runner=None, state_root=..., vendor_root=None, portfolio_symbols=None, discovery_cfg=None)` with the new optional argument; shortlist applied in `premarket.py` after scanner and in `portfolio_ai_assistant.py` before `run_planning`.

- [ ] **Step 1: Write failing integration tests**

```python
def test_premarket_applies_shortlist(tmp_path, monkeypatch):
    # fake runner writes watchlist.json with hits AAPL, TSLA
    # monkeypatch apply_shortlist_to_watchlist -> sets hits ["PDD"]
    # run_premarket(...) -> payload["symbols"] == ["PDD"], watchlist on disk updated

def test_plan_path_applies_shortlist():
    # source of portfolio_ai_assistant.py contains
    # apply_shortlist_to_watchlist(...) before run_planning(...)

def test_disabled_keeps_scanner_watchlist(tmp_path, monkeypatch):
    # discovery_cfg {"enabled": False}; original hits unchanged
```

- [ ] **Step 2: Run tests to verify RED**

Run: `py -3.12 -m pytest tests/test_discovery_shortlist.py -q`
Expected: FAIL.

- [ ] **Step 3: Implement wiring**

In `premarket.py`, after `write_json(trader_dir / "watchlist.json", watchlist)`, call `apply_shortlist_to_watchlist(state_root, discovery_cfg, portfolio_symbols=portfolio_symbols or [])` and re-read `watchlist.json`/`symbols` before news and analyst. In `portfolio_ai_assistant.py`, pass `raw_settings.get("discovery2", {})` into `run_premarket` at both call sites, and call `apply_shortlist_to_watchlist` immediately before `run_planning(...)` when `--day-trader-plan` is used.

- [ ] **Step 4: Run tests to verify GREEN**

Run: `py -3.12 -m pytest tests/test_discovery_shortlist.py tests/test_day_trader_execute.py -q`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add investment_engine/day_trader/premarket.py portfolio_ai_assistant.py tests/test_discovery_shortlist.py
git commit -m "feat: feed Discovery 2 shortlist into every day-trader run"
```

---

### Task 5: Local config, docs, full verification

**Files:**
- Modify (local, gitignored): `portfolio_config.json`
- Modify: `README.md`
- Commit: existing uncommitted design/plan docs if still pending

**Interfaces:**
- Consumes: all four tasks.
- Produces: working end-to-end feature; documented CLI.

- [ ] **Step 1: Add config keys locally**

Add to `settings.discovery2`: `enabled: true`, `shortlist_size: 8`, `sector_etfs_enabled: true`, `manual_tickers: []`. Do **not** `git add` this file.

- [ ] **Step 2: Document CLI in README**

Short section: `py -3.12 scripts/tickers.py add SYMBOL`, `remove`, `list`; note that manual tickers are always analysed in every run and that Discovery 2 never places orders.

- [ ] **Step 3: Run full verification**

Run: `py -3.12 -m pytest tests/ -q`
Expected: at least 1148 passed, 2 skipped, no failures.
Run: `py -3.12 scripts/verify_environment.py`
Expected: exit 0.

- [ ] **Step 4: Smoke-check the CLI without network writes**

Run: `py -3.12 scripts/tickers.py list`
Expected: prints default sources and an empty manual list (or current list); no error.

- [ ] **Step 5: Commit docs**

```bash
git add README.md docs/superpowers/specs/2026-11-27-discovery2-shortlist-design.md docs/superpowers/plans/2026-11-27-discovery2-shortlist.md
git commit -m "docs: Discovery 2 shortlist design, plan and CLI usage"
```

Self-review completed: every spec section maps to a task; all signatures/types used later are defined earlier; Review Focus lines are pinned by named tests in their owning tasks; plan length is proportionate to the spec.
