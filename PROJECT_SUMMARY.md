# Portfolio AI Assistant — project handoff summary

Date: 2026-12-02. Audience: a frontier AI agent that will implement the next
changes. Language of the repo: English code/logs, Slovak config comments.
Runtime: **Python 3.12 only** (`py -3.12`), no venv (system interpreter).
Offline suite: **1347 passing, 2 skipped** on the reference environment.

## 1. What it is

Local-first portfolio monitor, research workbench and guarded execution tool.
Syncs a Trading 212 portfolio via API, enriches holdings/watchlist assets with
market data + technicals + news, runs local-LLM stages, and publishes
deterministic Markdown + JSON reports. The day-trader layer can place demo and
live BUY/SELL orders through deterministic gates, per-order/per-sell caps and an
order ledger; live execution is opt-in via environment flags.
Entry point: `portfolio_ai_assistant.py` (CLI, `--config portfolio_config.json`).
Batch helpers: `run_full_report.bat`, `run_automated.bat`, `install.bat` / `install.sh`,
`cleanup.bat`. Trading212 analysis/export run through the CLI:
`py -3.12 scripts/run_cli.py t212-analysis` / `t212-export`.

## 2. How a run works (pipeline)

1. `run_engine()` in `investment_engine/main.py`: config → T212 sync
   (`trading212/` package: `auth.py`, `portfolio.py`, `integration.py`) →
   broker-first reconciliation (canonical, threshold €2.00) → universe build →
   market data (yfinance) → technicals → news → regime → AI stages → reports.
2. Debug/pruning log prefix in the run log (`reports/debug/<run_id>/` atomically
   moved by `move_debug_outputs`).
3. Publish (`portfolio_ai_assistant.write_reports`, atomic `os.replace`):
   `reports/current/{portfolio_decision_brief.md, t212_portfolio_snapshot.md,
   portfolio_analysis.json, portfolio_intelligence_brief.md, failed_tickers.md
   (only if unresolvable), run_manifest.json}` + `reports/archive/<run_id>/` copy
   + `reports/ai_context/ai_context_<run_id>.md` machine archive.

## 3. Modules that matter

- `investment_engine/config/settings.py` — `EngineSettings` dataclass (env +
  JSON mapping, `num_ctx` alias → `lm_studio_context_tokens`). Execution modes:
  `auto` (locals→cloud), `locals`, `public`/`api_only` (cloud only, locals never
  probed). `resolve_execution_mode()` never raises.
- `investment_engine/portfolio/symbols.py` — ticker resolution. `resolve_alias()`
  is the ONLY place for `symbol_aliases` + static table. `support_state()`:
  `SUPPORTED / UNSUPPORTED / UNRESOLVED`. `UNRESOLVED_YAHOO` hard blocklist
  (EGTL, HY9H, C7A0, SU, AI, ENR, …). US-pattern tickers need explicit
  verification (SUPPORTED list or ISIN/currency/venue proof).
- `investment_engine/portfolio/broker_first.py` — canonical positions from T212
  (dedupe, FX, currency states incl. `CURRENCY_UNRESOLVED`).
- `investment_engine/research/` — `market_data.py` (yfinance + Playwright
  fallback), `technical_analysis.py` (manual engine canonical), `news_engine.py`
  + `news_sources.py` (RSS fallback; Yahoo RSS endpoint dead → 404, handled),
  `web_researcher.py` (Playwright TV scrape), `market_regime.py` (EXI2 multi
  timeframe), `corpus/adapters_tradingview.py` (TV sweep, max 8 symbols, 403
  kill-switch), `ticker_suggest.py` (Yahoo search-API symbol suggestions, NEW),
  `playwright_adapter.py` (cache + retry wrapper), `universe.py`, `indicators.py`.
- `investment_engine/providers/` — `base.py` (interface: `generate(prompt, *,
  stage, context)`), `factory.py` (chain builder), `fallback.py`
  (`ChainedFallbackProvider` + per-run circuit breaker), `lmstudio.py`,
  `ollama.py`, `llamacpp.py`, `openrouter.py`, `gemini.py`,
  `opencode_zen.py`, `presets.py` (sampling per role), `attribution.py`.
- `investment_engine/reporting/` — `failed_tickers.py` (ledger + md with
  suggestions table, NEW), `report_structure.py`, `documents.py`, `regime_report.py`.
- `investment_engine/research/market_regime.py` + `config` — EXI2 regime
  (intraday_15m/1h, daily, weekly, monthly; intraday often fails validation →
  warning, by design).
- `scripts/` — `verify_environment.py` (offline preflight),
  `verify_indicators.py`, `verify_manifest.py`, `build_universe.py`.
- `tools/t212_cli.py`, `trading212/` package. Root `trading212_*.py` files are
  compatibility shims only; new code belongs in the package.
- `experimental/backtest/` — research configs + thin compatibility shims; the
  engine and tests were promoted to `investment_engine/backtesting/` and
  `tests/backtest/`.

## 4. LLM providers (local-first chain)

Order: **LM Studio → llama.cpp (Pi 5, :11435) → Ollama (Pi, :11434) → Gemini →
OpenRouter (:free rotation) → deterministic fallback**.
Zen is explicit-only (`PROVIDER=opencode_zen`). Stage routing
(`_model_for_stage`): `summary→writer_model` (gemma-4-26b, alt bonsai-27b /
ministral-3-3b), `discovery→thinking` (gpt-oss-20b, 32k ctx),
`decision/ai_recommendations→finance` (gpt-oss-20b), rest→decision_model. Only the direct LM Studio attempt honors the stage model;
the chain serves its own fixed models. Real winner per stage is recorded in
`run_manifest.json` (`providers_per_stage`). Live endpoints (Tailscale or
localhost) come from `api.env`; no private endpoints are committed.

## 5. Ticker resolution + failed ledger (A+C, implemented 2026-10-07)

- `collect_failed_tickers()` classifies only `HELD_UNRESOLVED` (nonzero broker
  qty/value + T212 id); watchlist/stale entries never enter the ledger.
- `ticker_suggest.suggest_yahoo_symbols()`: Yahoo search API
  (`query1.finance.yahoo.com/v1/finance/search`, keyless, `requests`, 10 s
  timeout), scored candidates (exact > prefix > name > type/exch). Never raises.
- `render_failed_tickers_md(..., suggestions=)` adds a suggestions table;
  the wrapper prints a console block (`display: tried → suggest`, max 10 HELD).
- Playwright is deliberately NOT an auto suggestion source (heavy, needs
  browser, bot-challenges) — manual quote-page check is the documented last resort.

## 6. What works

- End-to-end run: T212 sync → recon PASS → data → AI → published reports.
- Static contexts today: LM Studio 32000, Ollama 128000 (config), llamacpp 4096
  guard (85% rule, skips to next link instead of truncating).
- Manual technicals engine; pinned stack `pandas==2.2.3 numpy==1.26.4 scipy==1.13.1`,
  `pip check` clean.
- Playwright pip 1.63.0 + Chromium installed and smoke-tested (`chromium launch OK`);
  TV sweep / earnings layer-2 / technicals fallback are now live (were dormant).
- `install.bat` / `install.sh` installs everything incl. browser.
- 469/469 tests green.

## 7. What does NOT work / known issues

1. `SUI-USD`, `TAO-USD`: yfinance `No data found` (dead/wrong crypto symbols) →
   broker-only valuation, no technicals/news/signal. Awaiting user alias fix via
   new suggestions flow.
2. `HY9H` (and blocklist mates): structurally `UNRESOLVED`, skipped for earnings.
3. Yahoo Finance news RSS (`finance.yahoo.com/news/rssindex`): dead (404); RSS
   fallback uses the 3 other tier-2 sources.
4. `OllamaProvider` sends **no** `options.num_ctx` and uses wrong key `max_tokens`
   instead of `num_predict` (works, but wastes KV/VRAM at fixed 128k).
5. `LMStudioProvider._unload_via_api` tries non-existent management endpoints;
   correct API is `POST /api/v1/models/load {context_length}` /
   `unload {instance_id}` (proven in sibling project `LM_Studio_Optimiser`,
   read-only reference, do not modify it).
6. `Ollama 0.30.7` upstream issue #16814 reports `num_ctx` ignored per-request —
   verify with `ollama ps` on the deployed Pi before relying on it.
7. `pandas-ta` absent: INTENTIONAL (archived, incompatible with pinned stack).
   The import warning is expected/harmless. Do NOT "fix" by installing it.
8. `ddgs` is not a dependency; news retrieval uses feedparser, yfinance, and
   provider APIs.
9. Intraday EXI2 timeframes often fail validation (warning, by design).

## 8. In-flight plans (not implemented)

- `docs/specs/2026-10-07-dynamic-context-size-design.md` (gitignored, local only):
  per-call minimal `needed_ctx = prompt + thinking_reserve + output + 10%`,
  LM Studio preload with `context_length`, Ollama `options.num_ctx`, default
  `context_mode=auto` (+`fixed`/`max`), static HW caps. Phase 2: per-asset
  chunking when `needed` exceeds caps. API providers explicitly out of scope.
- Preload cannot overlap data gathering (`needed` is known only from the final
  prompt) — accepted cost (one 6–60 s load per model/stage, then faster).

## 9. Rules for the next implementer

- Tests are offline/stub-only (no HTTP, no browser, no endpoints): monkeypatch
  transports. See `tests/test_playwright_sweep.py`, `tests/test_ticker_suggest.py`.
- Never raise from research/suggestion paths — chain-visible `[stage] …` error
  strings + circuit breaker instead.
- No secrets in code/logs (`api.env` gitignored, `*.env` ignored). Never commit
  `reports/`, `logs/`, `data/` (only `reports/.gitkeep` is tracked).
- Follow existing per-file patterns; keep diffs minimal; update the affected
  `tests/test_*.py` in the same change.
- Verify with `py -3.12 -m pytest tests/ -q` and `py -3.12 -m pip check`.

## 10. Agent tooling (2026-10-13, v1.3)

- `investment_engine/research/ta_snapshot.py` — exact Appendix-B math
  (Wilder RSI/ATR/ADX, EMA seed=SMA, Bollinger ddof=0, B3 regimes in order,
  zones, drawdowns, percentiles); null+notes for every gap, never raises.
- `investment_engine/research/ta_charts.py` — C1–C5 PNG pack (Agg,
  colorblind-safe); `scripts/ta_snapshot.py --charts` renders it.
- `investment_engine/research/fundamentals.py` + `scripts/fundamentals.py` —
  §5.2 pack (TTM, margins, FCF, ROIC with statement-effective tax rate,
  growth over present years only).
- `agent_data/` — profile/tax/base-rate templates (examples tracked, real
  files gitignored) + `scripts/decision_log.py` (append-only Appendix-C log).
- Pins: `matplotlib>=3.9,<3.10` + `contourpy>=1.2,<1.3` keep numpy 1.26.4;
  `verify_environment.py` tolerates only the documented pandas-ta metadata.

## 11. Two entry points, digest, watchdog, brokers (2026-12-05)

- `general_assistant.py` — broker-less brief from a local holdings export
  (`investment_engine/brokers/manual.py`, read-only) plus
  `settings.watchlist.manual_tickers` (`scripts/watch.py`). Writes
  `reports/general/general_brief_<date>.md` and `.json`.
- `investment_engine/reporting/digest.py` + `scripts/digest.py` —
  `reports/digest/digest_<date>.md|json`: status, recon, stance, regime, top
  holdings, monitoring, earnings, today's order intents from the audit DBs.
- `scripts/watchdog.py` + `install_watchdog.bat` — login-to-shutdown scheduler
  with `watchdog.json` (gitignored), one sleep loop, single-instance lock.
- `investment_engine/brokers/` — `BrokerAdapter` contract, `manual`, `alpaca`
  (paper by default; live needs `ALPACA_LIVE_ORDER_ENABLED` +
  `ALPACA_LIVE_ACK`), `ibkr` (Client Portal Gateway; `cOID`/`parentId`
  brackets) and `saxo` (OpenAPI; market orders only, brackets refused),
  registry, `scripts/broker.py` (preview then `--confirm`) and
  `scripts/configure.py` (non-secret settings + credential presence).
  Research matrix: `docs/product/broker-integrations.md`.
- `investment_engine/brokers/ledger.py` — DEGIRO `Transactions.csv` and XTB
  `Cash operations` rebuilt into positions (net quantity, proportional cost,
  last-trade valuation), with ISIN→ticker mapping.
- Adapter verification is a first-class field: `manual`/`t212` are `in-use`,
  Alpaca/IBKR/Saxo are `unverified` (docs + mocked tests only). Unverified
  commands warn, and `scripts/broker_smoke.py` emits a read-only report with
  counts/field names only — the artifact to attach to a PR from someone who
  has the account.
- `settings.watchlist` may be a plain list (the current local config) or
  `{manual_tickers: [...]}`; both shapes are read and written back unchanged.
- Notifications gained an optional Windows toast (`NOTIFY_DESKTOP=1`).
- Memory: `scipy` and the `research/__init__` re-exports are lazy; full
  pipeline import RSS ~94 MB (was ~135 MB). Watchdog/general ~20 MB.
- T212 remains the only auto-trading path; the Alpaca adapter is opt-in and
  paper-first.

## 12. Portfolio Console + extended CLI (2026-12-09)

- `desktop/portfolio-console/` — Rust workspace, two crates:
  - `console-core` (UI-free): `config` (RepoPaths, atomic JSON save, dotted
    paths, BrokerConfig), `schedule` (watchdog.json typed view preserving
    unknown keys, time normalization, next-run math), `runs` (scan/preview/tail
    under reports/), `autostart` (Windows Startup .cmd, Linux .desktop, macOS
    LaunchAgent; startup mode normal/minimized/maximized), `python` (launcher
    commands, pid file, log tail). 42 unit tests, `cargo test -p console-core`.
  - `console-app` (egui/eframe 0.38): Dashboard, Portfolio, Reports, News,
    Schedule, Tools, Settings and App pages (current state: its README).
- Framework choice: egui over Tauri (technical dashboard, no webview, no Node,
  low idle memory, one binary). See `desktop/portfolio-console/README.md`.
- Rust toolchain note: this PC has only the GNU toolchain linker; use
  `cargo +stable-x86_64-pc-windows-gnu` (MSVC link.exe is absent).
- `scripts/configure.py` extended: `set demo|live on|off`,
  `config get|set|unset <dotted.path>` (root-relative in
  portfolio_config.json), `runs --limit N`; `show` reports account toggles,
  caps and both watchlist shapes.
- CI (`rust-core` job): `cargo fmt --check` + `cargo test -p console-core`.
- CI (`rust-app` job): `cargo check -p console-app` on Linux.
- Cross-platform proof: `cargo check --target x86_64-unknown-linux-gnu` passes
  for both crates from this Windows machine (type-check only, no window).
- Release binary (glow renderer): 7.1 MB; runtime ~75 MB working set, 0 % idle
  CPU.
- Verified: core tests 45 passed, app builds (release + debug) and launched
  with `--minimized` for 5 s without errors, Python suite passed, ruff clean.
- Not verified: GUI runtime on Linux/macOS, real autostart entries there.
