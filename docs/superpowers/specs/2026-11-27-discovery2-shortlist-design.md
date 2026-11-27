# Discovery 2 shortlist + CLI ticker management — design

Status: draft for review
Date: 2026-11-27
Chosen approach: B (light shortlist in Discovery 2)

## Intent and why

Day trader must remain the single decision/execution engine. Discovery 2 owns
only the question **"what should we look at?"**: it keeps one unified list of
tickers (automatic sources + tickers the user manages from CLI), computes a
simple score, and emits a short shortlist. Day trader then performs the
expensive, detailed work (MACD, trend, rating, ORB entry, exit plan, risk,
ticket, order).

Reason: the daily scan can return ~100+ symbols; feeding all of them into news,
SEC facts and planning floods the run. A cheap first pass keeps only a few.

## Goals

1. One source of truth for tracked tickers; user can add/remove from CLI.
2. Automatic sources: S&P 500 (Wikipedia, fallback top-50), optional Nasdaq-100,
   existing EU/China lists, new sector ETF bundle, `EXI2.DE`.
3. Light score over daily closes; shortlist of ~8 tickers (configurable).
4. User-added tickers are **always** in the shortlist ("nonstop" = included in
   every run, whatever triggers it — no new scheduler).
5. Day trader consumes the shortlist; Discovery 2 never emits BUY/SELL and never
   talks to a broker.
6. Existing execution guard, caps, order ledger, GTC exits and live/demo toggles
   are untouched.

## Non-goals

- No heavy 5-year Discovery Engine scoring in the active path (it stays as an
  optional/off report generator).
- No new LLM calls, no fine-tuning, no new scheduled tasks.
- No GUI work in this iteration (CLI only).
- No changes to secret handling; no secret values in config, logs, docs or tests.

## Anti-goals

- Discovery 2 choosing entry/exit, calling a broker, or producing orders.
- Two divergent ticker lists (one for day trader, one for discovery).
- A git-tracked file containing the user's manually tracked tickers.

## Constraints

- Python 3.12; Windows workstation; `py -3.12` is the interpreter.
- `portfolio_config.json` is gitignored — suitable for the manual ticker list.
- Vendor code under `vendor/day_trader_skill/` is not modified.
- Tests must mock Yahoo/network and must never place broker orders.
- Current baseline: 1148 tests passed, 2 skipped; keep it green.
- No secrets are read by the agent; `load_secrets()` is only used by the Python
  process, and no credential values are ever printed.

## Approaches considered

- **A — reuse the existing Discovery Engine score.** Enable `discovery_enabled`,
  lower `discovery_max_candidates`, feed `CANDIDATE/WATCH` to day trader.
  Rejected: it fetches 5y history + `t.info` per ticker for ~500 symbols, which
  is slow, and the score is detailed rather than simple.
- **B — light shortlist in Discovery 2 (chosen).** Small new module, batched
  3-month daily closes, simple 0–10 score, top N plus all manual tickers.
  Best fit: cheap, predictable, one source of truth; the detailed analysis stays
  in day trader.
- **C — no new score.** Shortlist = existing scanner pattern hits + manual
  tickers. Rejected: no numeric score and it misses opportunities without a
  pattern hit.

## Design decisions

### 1. Storage and CLI

- Manual tickers live in `portfolio_config.json` under
  `settings.discovery2.manual_tickers: list[str]`.
- Additional keys under `settings.discovery2`: `enabled: bool` (default `true`
  in code when absent), `shortlist_size: int` (default 8),
  `sector_etfs_enabled: bool` (default true).
- New `scripts/tickers.py` (argparse):
  - `add SYM [SYM...]` — uppercase/strip/dedupe, regex
    `^[A-Z0-9][A-Z0-9._-]{0,15}$`, atomic write via temp file + `os.replace`,
    print resulting list.
  - `remove SYM [SYM...]` — remove exact entries, report ones not found.
  - `list` — print manual tickers, automatic source counts, and the last
    shortlist (if `data/day_trader/trader/discovery_shortlist.json` exists).
  - No network, no secrets, no broker calls.

### 2. Unified universe

- Extend `investment_engine/discovery/universe.py`:
  - keep `_FALLBACK_UNIVERSE`, `_EU_UNIVERSE`, `_CHINA_UNIVERSE`, `_ETF_UNIVERSE`;
  - add `_SECTOR_ETF_UNIVERSE` with defaults: technology `SMH, XLK, VGT, QQQ`,
    fuels/oil `XLE, VDE, XOP`, electricity/utilities `XLU, VPU`, pharma `XLV,
    XPH, PJP`, defense `ITA, SHLD`, global `VWCE.DE, IWDA.L, VWRA.L, EIMI.L,
    SPY`; `EXI2.DE` is already in `_EU_UNIVERSE` and stays there;
  - new `build_tracked_universe(config, portfolio_symbols=None)` =
    manual tickers + `settings.day_trader.universe.extra_symbols` + portfolio
    holdings (when `include_portfolio`) + automatic sources; dedupe, cap at
    `universe.max_symbols`.
- `investment_engine/day_trader/universe_builder.py` delegates to
  `build_tracked_universe` so both paths share one list. Portfolio holdings are
  deliberately **not** excluded (the old Discovery Engine report may still
  exclude held symbols; the shortlist must not, so SELL/trim decisions remain
  possible).

### 3. Light score and shortlist

- New `investment_engine/discovery/shortlist.py`:
  - `load_closes(symbols, loader=None)` — Yahoo spark, 3 months, 1-day bars in
    batches of 20 (same endpoint the scanner uses); per-batch failures are
    logged and skipped.
  - `score_symbol(symbol, closes, meta, is_manual, pattern_hit)` — simple 0–10
    score:
    - close > SMA50: +1.5
    - SMA50 > SMA200 (or longest available MA when 200 unavailable): +1.5
    - 20-day return: 0..+2 scaled linearly (negative = 0)
    - average daily dollar volume >= 5,000,000: +1
    - scanner pattern hit: +2 per pattern, capped +4
    - fewer than 60 closes, or last close < 5: reject with reason
  - `select_shortlist(scores, manual_tickers, size, watchlist_limit)` — all
    manual tickers first (forced, regardless of score), then highest-scoring
    automatic tickers until `size`; dedupe. Final list is capped by
    `watchlist_limit` (20), **except** manual tickers are never dropped: if the
    manual count exceeds the limit, the effective limit expands to the manual
    count and a warning is logged. Write
    `data/day_trader/trader/discovery_shortlist.json` with `generated_at`,
    `size`, and per-ticker `score/reasons/source/held`.
- Shared helper `apply_shortlist_to_watchlist(state_root, discovery_cfg,
  held, portfolio_symbols=None)` in `shortlist.py`: loads the config, builds the
  shortlist and replaces `hits` in `trader/watchlist.json`, retaining scanner
  fields for symbols the scanner had and recomputing `payload["symbols"]`.
  On any shortlist failure, log a warning and keep the original scanner
  watchlist (fail open to today's behaviour).
- `premarket.py` calls the helper right after the daily scanner writes the
  watchlist, before news / analyst / planning. The **plan path** in
  `portfolio_ai_assistant.py` calls the same helper before `run_planning` even
  when it reuses an existing `watchlist.json` — this is what makes manual
  tickers appear in *every* run, whatever triggers it. `run_planning` itself
  stays unchanged; it already loops `watchlist["hits"]`. When no holdings are
  passed to the plan path, `held` is an empty set (best effort); portfolio
  symbols are still added when available from the earlier live-positions step.

### 4. Activation and configuration plumbing

- `run_premarket(..., discovery_cfg: dict | None = None)` gains one optional
  argument; `portfolio_ai_assistant.py` passes
  `raw_settings.get("discovery2", {})` at both call sites. When the argument is
  `None`, the shortlist module reads `portfolio_config.json` itself as a
  fallback, so CLI-driven edits take effect without changing signatures at
  every call site.
- `settings.discovery2` defaults are read with `dict.get(..., True/8)`, so the
  feature is on for this user's config without editing it.
- With `discovery2.enabled: false`, shortlist generation is skipped entirely:
  the scanner watchlist is left as-is and a stale
  `discovery_shortlist.json` is not deleted (data is preserved); CLI `list`
  shows its timestamp if present.
- Heavy Discovery Engine (`discovery_enabled: false`) stays off and unchanged.

### 5. Tests

- `tests/test_tickers_cli.py` — add/remove/list against a temp config, case and
  dedupe normalization, invalid symbol rejected, no network.
- `tests/test_discovery_universe.py` — sector ETFs + `EXI2.DE` present, unified
  builder matches day-trader universe, manual tickers included.
- `tests/test_discovery_shortlist.py` — mocked loader: forced manual tickers,
  top-N cap, dedupe, reject on insufficient data, shortlist JSON written,
  `premarket` fallback when shortlist fails.
- Full suite must stay green; no live broker calls and no secret access.

### 6. Files touched

- new: `investment_engine/discovery/shortlist.py`, `scripts/tickers.py`,
  three test files, this design doc
- modified: `investment_engine/discovery/universe.py`,
  `investment_engine/day_trader/universe_builder.py`,
  `investment_engine/day_trader/premarket.py`, `README.md` (CLI usage)
- local only (gitignored): `portfolio_config.json` gains `settings.discovery2`

## Risks

- Extra batched Yahoo requests (~25 for 500 symbols); failures degrade to fewer
  candidates, logged, never fatal.
- A genuine breakout can fall outside top N; `shortlist_size` is tunable.
- Manual tickers are analysed in every run; the user controls that list.
- Yahoo suffix mapping for EU/ETF tickers can fail; such auto tickers are
  rejected for insufficient data, manual ones stay visible with a warning.
- `portfolio_config.json` is local-only; CLI changes are not pushed to git.

## Reviewer answers (resolved during design check)

- `shortlist_size` is a soft cap for **automatic** picks; manual tickers are
  always kept. Only `watchlist_limit` can cap the final list, and even that
  expands rather than dropping a manual ticker.
- `run_premarket` receives `discovery_cfg` explicitly; the shortlist module
  falls back to reading `portfolio_config.json` when it is not supplied.
- "Every run" includes the `--day-trader-plan` path; the shared helper runs
  there too, not only after premarket.
- `enabled: false` means skip generation and leave the scanner watchlist and
  any existing shortlist file untouched.
- Sector ETF defaults are a hardcoded default list. The CLI manages the user's
  **own** tickers (`manual_tickers`); changing the automatic ETF set is a config
  edit and is out of scope for this iteration.

## Left to the builder

- Exact score weights may be tuned within the ranges above without changing the
  integration shape.
- Exact sector ETF tickers are a sensible default list; the user can force
  additional tickers into the watchlist through the CLI.
