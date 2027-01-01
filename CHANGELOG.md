# Changelog

## [Unreleased]

### Added
- Agent interface: `console-cli agent doctor|setup|providers|integrate|mcp`.
  AI agents (Claude Desktop, Claude Code, OpenCode, Codex, Cursor, Windsurf)
  can set the app up and use reports, watchlist, schedule, rules and settings
  through an MCP server. No tool can place trades. See `AGENTS.md` and
  `docs/agent-quickstart.md`.
- Every package (setup.exe, zip, .dmg, .deb, tar.gz) includes the agent CLI
  as `portfolio-ai`; the Windows installer can add it to your PATH, the .deb
  puts it in /usr/bin.
- `AGENTS.md`, which `opencode.json` already expected.

## [0.4.0] - 2026-12-31

### Added
- *Remove temporary files* in the App tab shows how much space leftovers take,
  asks before deleting and reports what was freed. Leftovers older than a day
  are removed automatically at start.
- The interface is now also available in Czech, German, Polish, Hungarian,
  Ukrainian, Spanish, French and Italian. The first start uses your system
  language.
- Text sizes are consistent across the whole app.

### Fixed
- Unpacking a training or contribution pack no longer deletes a folder next to
  your zip file; temporary files are cleaned up even when something fails.
- Security: stricter checks of order ids sent to Trading 212 and updated
  libraries with known security issues.

## [0.3.0] - 2026-12-31

### Added
- Installers for Windows (setup.exe), macOS (.dmg) and Linux (.deb) that bring
  their own Python, so nothing has to be installed by hand.
- Your own money in the live account: paid in, withdrawn, what is left and the
  profit or loss, on the dashboard, in Portfolio and as a dashed line in the
  chart.

### Fixed
- The periods 1D to MAX showed a random part of the history once more than 120
  reports were saved. Now the whole history is read.
- A period starts with the value the account had at its beginning and ends at the
  latest report, so 1D and 1W also work while automatic runs are stopped.
- Deposits and withdrawals no longer count as a result of the period, and a demo
  account is counted from its last reset.
- The X button did nothing after the hidden window was opened from the Start
  menu. Closing now always hides the window next to the clock.
- Closing a minimized window (for example from the taskbar) ended the app even
  when it should keep running next to the clock.
- Opening the app by hand always shows its window. *Next to the clock* and
  *Minimized* now apply only to the start after signing in.
- Two quick clicks no longer start two copies on Windows.

## [0.2.0] - 2026-12-26

### Added
- Ready-to-use downloads for Windows, macOS (Apple, Intel) and Linux (x86_64,
  ARM) with checksums, and an updater in the app.
- Portfolio Console: positions table, reports as formatted text, readable
  headlines, *Run analysis* button, first-run checklist, Slovak and English,
  light and dark theme, five accent colours, text size, reduced motion.
- Windows program icon and version details; new app icon.

### Fixed
- Settings form lost changes on the next frame, so order limits, the live
  switch, strategy and watchlist could not be saved reliably.
- Shown defaults now match the engine (live orders off, 2 orders a day, 100 %
  largest sale). Fields and modes the engine never read were removed.
- Percentages no longer count deposits or demo resets as profit.
- Chart area was filled wrongly; saving no longer reorders the settings file.
- `configure.py show` reported the live account as on when it was not set.

### Changed
- The app forces live order flags off for everything a button starts.
- Documentation pictures use invented data.

## [Before 0.2.0]

### Added
- Portfolio Console app launchers: Settings → Install launcher (and
  `console-cli launcher install|remove|status`) registers a Start menu
  `.lnk`, Linux XDG `.desktop` entry with icon, or macOS `~/Applications`
  `.app` bundle, with the repository path embedded so typing the app name in
  Windows Search / Spotlight / the Linux app menu opens it.
- Watchdog startup entries on all three platforms via `scripts/startup.py`
  (Windows `.lnk`, Linux XDG autostart, macOS LaunchAgent); `status` reports
  installed / outdated / missing.

### Changed
- Portfolio Console uses the OpenGL (glow) renderer: measured working set on
  Windows dropped from 274–298 MB (wgpu) to 74–93 MB, threads 28 → 10–13 and
  startup CPU 1.2–1.7 s → 0.6 s; idle CPU is 0 %. Release binary: 11.5 MB.
- T212 consolidation finished: the root `trading212_*.py` compatibility shims
  were removed, the launchers call `py -3.12 -m trading212.integration`, and
  `trading212/__init__.py` exports its public names lazily (one submodule load
  instead of the whole package).
- `NIGHT_NOTES.md` moved to `desktop/portfolio-console/NOTES-2026-12-09.md`
  and `test_fixture_config.json` to `examples/`.

### Added
- Portfolio Console: a Rust desktop app (egui, no webview) for config editing,
  run-output browsing (filter by kind/path), watchdog scheduling and
  cross-platform autostart with a configurable startup window
  (normal/minimized/maximized). Autostart entries embed `--repo <root>`,
  Windows uses a proper `.lnk` Startup shortcut (old `.cmd` entries migrate),
  and the Settings tab shows entry state and command. UI-free core logic is
  unit-tested headless; `build.ps1` / `build.sh` produce a release binary in
  `dist/`.
- `configure.py` gained `set demo|live on|off`, dotted-path
  `config get|set|unset` on `portfolio_config.json` and `runs` (recent run
  artifacts). `show` now reports account toggles, caps and both watchlist
  shapes.
- `console-cli` (Rust): headless port of the config/watchlist/runs/schedule/
  autostart commands, reusing the same core as the desktop app.
- Discovery 2: one tracked universe (manual tickers, S&P 500, Nasdaq-100,
  EU/China lists and sector ETFs) with a scored shortlist feeding the day
  trader; manual tickers are managed with `scripts/tickers.py`.
- Backtest lab: promoted the vectorized sandbox to
  `investment_engine/backtesting`, added `scripts/backtest.py`
  (`run|walkforward|compare|report`), a SQLite experiment registry and tear
  sheets.
- Decision quality: signal scorecard, champion/challenger comparison, strategy
  health (weight drift + risk score), data-health report and walk-forward
  regression coverage.
- Target-position rebalance: advisory report, demo execution behind
  `T212_REBALANCE_DEMO=1` and live execution behind the existing kill switches.
- Training packs: sanitized export/import, weekly publish to a private repo,
  opt-in customer contributions and license validation.
- SEC filing analysis: seven evidence-first 10-Q prompts, EDGAR evidence
  extraction and an opt-in daily LLM pass (`FILING_ANALYSIS_ENABLED=1`).
- Broker-less general assistant: `general_assistant.py`, a read-only manual
  adapter (CSV/JSON/XLSX holdings), `scripts/import_holdings.py` and a permanent
  watchlist CLI (`scripts/watch.py`).
- Daily digest: `reports/digest/digest_<date>.md|json` with holdings,
  monitoring, earnings, executed/attempted orders and report links; the
  completion notification includes its path.
- Watchdog: `scripts/watchdog.py` runs the configured times from PC login
  until shutdown/stop, with `install_watchdog.bat` / `uninstall_watchdog.bat`,
  a single-instance lock and a low-RAM sleep loop.
- Watchdog hardening: the Startup shortcut resolves `pyw.exe` → `pythonw` →
  `python`; `status` shows whether the shortcut exists; stale PID files are
  detected via psutil or a stdlib Windows process check; `stop` is noticed
  within 10 s. Verified end to end (start → status → stop → restart).
- Broker adapters: shared `BrokerAdapter` contract, `manual` (read-only files),
  `alpaca` (REST v2, paper by default, live orders behind two switches),
  `ibkr` (Client Portal Gateway, attached-order brackets) and `saxo`
  (OpenAPI, simulation by default, market orders only), plus a
  `scripts/broker.py` CLI with a preview-then-confirm order flow. Research and
  the broker matrix are in `docs/product/broker-integrations.md`.
- Memory: `scipy` and the research re-exports load lazily, cutting the full
  pipeline's import RSS from ~135 MB to ~94 MB; the watchdog and the general
  assistant stay near 20 MB.
- Notifications: optional Windows toast (`NOTIFY_DESKTOP=1`) alongside email
  and ntfy; urgent and summary tiers both use it.
- General brief now also writes a machine-readable JSON next to the Markdown
  and supports `--notify`.
- `scripts/configure.py` edits non-secret broker settings (`set broker`,
  `set environment`) and reports credential presence as `set`/`missing` only;
  `scripts/broker.py` uses those settings as defaults.
- Ledger import: DEGIRO `Transactions.csv` and XTB `Cash operations` are
  rebuilt into positions (net quantity, average cost, last-trade valuation),
  with an optional ISIN→ticker map and a visible `rows_used / rows_read`
  count. Generic CSV/JSON/XLSX holdings keep working.
- Adapter verification is explicit: `manual`/`t212` are `in-use`, Alpaca/IBKR/
  Saxo are `unverified` (vendor docs + mocked tests only). `broker.py list`
  shows the status, unverified commands warn on stderr, and
  `scripts/broker_smoke.py` produces a read-only, value-free report for PRs.
- `ManualBrokerAdapter.order_history(limit=...)` now matches the contract.
- Cloud fallbacks: Groq and OmniRoute (generic OpenAI-compatible provider),
  a second Gemini key as its own `GeminiAlt` link, and an ordered
  `API_ONLY_CHAIN` (`gemini,openrouter,groq,omniroute,...`). OpenCode Zen is
  opt-in via `OPENCODE_ZEN_IN_CHAIN=1`.
- Unsloth Desktop as a local provider (`UNSLOTH_BASE_URL`, `UNSLOTH_API_KEY`,
  `UNSLOTH_MODEL`, default `unsloth/NVIDIA-Nemotron-3.5-Bolt-E4B-GGUF`), joining
  the local chain after Ollama when a key is configured.
- Provider cleanup: removed the discontinued Mistral API provider (classic
  provider chain now Gemini → OpenRouter → deterministic fallback).
- Local Pies sector removed: static PIE CSVs and the pie-exposure module were
  deleted; holdings and exposure come from the broker API snapshot.

### Fixed
- Live and demo day-trader orders were rejected by T212: sizing used the
  configured account value instead of real free cash and produced whole-share
  quantities the account could not afford, and fractional quantities above
  four decimals were refused (`invalid quantity precision 4`). Sizing now uses
  the real free cash (live for the shared ticket, scaled down per branch at
  execution), sizes fractionally with four decimals, and uses the whole
  balance by default (`cash_buffer_pct=0`, `max_position_pct=100`).
- `max_sell_eur=0` now means "no extra cap" and `min_order_eur` (default 5)
  rejects dust orders, so a percentage trim cannot become a 5 EUR ticket.
- Config parsing no longer turns an explicit `0` into the default
  (`max_sell_eur`, `cash_buffer_pct`, `max_position_pct`).
- LM Studio can no longer load the same model twice in a row: a load issued
  moments ago is treated as pending (`load_pending`) for 180 s even when
  `/api/v1/models` still reports no instance, and a "model is currently
  loaded" warmup answer after our own load no longer retries or re-loads.
- Gemini errors are redacted before they reach logs or run events: the API key
  travels in the URL query, so a connection error would previously leak it.
- `EngineSettings.from_mapping` no longer overwrites base-URL defaults with an
  empty string when the matching env var is unset (Unsloth was built with an
  empty base URL and failed with `MissingSchema`).
- Config-driven demo/live execution: `demo_enabled` / `live_enabled` and
  `--branches` now decide which account trades; each branch gets its own
  `T212_ORDER_ENV`. Live execution uses the canonical reconciliation status
  from a fresh broker snapshot (fail-closed), accepts a live client in the
  live branch, and writes refusal reasons to `order_events`.
- Live day-trader execution now passes `history_mode` through
  `execute_demo_tickets`, so the live branch no longer fails with a
  `TypeError`.
- Reconciliation uses `invested + ppl` as the open-position aggregate, so a
  broker `total` that contains balance items no longer causes a false `FAIL`.
- Currency overrides remain case-sensitive when the instrument catalog is
  absent (CI), fixing the ticker-alias and EUR-value regressions.

### Added (policy profiles)
- Investment-policy profiles (`policy_profile`): `passive`, `long_term`,
  `medium_term`, `short_term`, `aggressive`, plus `custom` (default, no
  overlay). A profile sets eligible sleeves, sells on/off, position cap, cash
  floor, per-trade risk and trim fraction; it can block or resize a candidate
  but never creates a signal. Unknown names fail the policy as `INVALID`.
- The active profile and every overridden field are reported in the decision
  brief, the intelligence report and the run JSON.

## [1.0.0] - 2026-10-20

### Added
- Open-source community files and MIT license
