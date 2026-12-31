# Portfolio AI Assistant

A local-first portfolio monitoring, AI-assisted investment research and guarded
execution tool for personal accounts, with a desktop app. Deterministic Python does every
calculation; a local LLM (Unsloth Desktop / LM Studio / Ollama, with optional
cloud fallback) writes the interpretation. Broker data comes from the Trading
212 API.

The day-trader layer can place **demo and live orders (BUY and SELL)** through
deterministic gates, per-order/per-sell caps and an order ledger. Live execution
is opt-in via environment flags; `run.bat automated` enables it explicitly, and
setting any flag to `0` disables it instantly.

> **Disclaimer:** educational and personal research tool — no investment
> advice, no guaranteed returns, AI text can be wrong. Full text in the
> [Disclaimer](#disclaimer) section.

**What this is**

- a personal portfolio monitor: broker sync, deterministic analysis, permanent
  history, AI-written briefs
- a research workbench: technicals, earnings calendar, news, broker statement
  reconciliation, advisory rotation, a backtest lab and training-pack tooling
- a guarded execution layer: demo and live BUY/SELL with stop-loss/take-profit
  brackets, per-order and per-sell caps, a daily order limit and an order ledger

**What this is not**

- not investment advice and not a guaranteed-return system
- not a multi-user or hosted service
- not affiliated with Trading 212 or any data provider

## Features

- **T212 Integration** - Portfolio sync and guarded order execution via the
  Trading 212 API (demo and live)
- **Live and demo branches in one run** - The live account gets its own
  snapshot, AI context and opt-in live execution; the demo account gets its own
  snapshot, AI context and demo execution. Market data and news are shared
  between the branches
- **Order ledger** - One order per symbol and side per New York trading day,
  checked against both the trade history and the audit DB before anything is
  sent; reruns cannot repeat an order with a different size
- **Technical Analysis** - RSI, MA crossovers, momentum, trend detection
- **Forecast Engine** - Scenario-based price projections (pessimistic/base/optimistic) over 1/5/20/60-day horizons
- **Signal Recording** - Every recommendation stored in SQLite for later backtesting
- **Day Trader Pack** - Vendored 11-skill day-trading toolkit with premarket
  scanning, planning and demo/live execution behind the guard, ledger and caps
- **Discovery 2** - One tracked universe (manual tickers + S&P 500 / Nasdaq-100 /
  EU / China / sector ETFs) with a light scored shortlist feeding the day trader
- **Backtest lab** - Advisory vectorized backtests, walk-forward validation,
  costs, tear sheets and a SQLite experiment registry
- **Training packs** - Sanitized export/import of anonymized outcomes, with an
  opt-in two-way contribution loop (no account data or secrets)
- **Multi-market universe** - S&P 500 + Nasdaq-100 + your portfolio + configurable EU/China/ETF symbols (EXI2.DE, VWCE.DE, etc.)
- **Permanent history** - `history/` stores every trade and AI decision (demo/live separated); cleanup never deletes it
- **Signal Generation** - BUY/SELL/HOLD with probabilities
- **Per-Asset News** - 48h filtered news with sentiment analysis
- **Local AI** - Works with Unsloth Desktop, LM Studio or Ollama (Nemotron,
  Qwythos, Gemma, ...)
- **Provider management CLI** - switch the primary provider, stage models,
  local endpoints, fallback priority and see api-key presence from the console
  (`configure.py providers|provider|model|local-model|priority|toggle`)
- **Ticker self-healing** - Unresolvable holdings get Yahoo search-API suggestions
  (`failed_tickers.md` + console block with copy-paste `symbol_aliases` fix)
- **Deterministic Reports** - Markdown + JSON output
- **Advisory Rotation** - Portfolio rotation strategies (average-down, short-rotation,
  cash-apy) with simulated P&L and exit conditions; advisory only, no orders executed
- **CSV Toggle** - `--include-quantities` flag controls whether quantity columns
  are kept from CSV/XLSX input (default: tickers only)
- **Broker exposure** - API-based exposure and actionability views; static PIE
  CSV configs were removed, so holdings come from the broker snapshot
- **Provider Load Guard** - Skips local LLM providers (LM Studio, llama.cpp, Ollama)
  when host is busy (GPU/CPU/RAM metrics) or model is not resident; falls back to
  cloud APIs automatically
- **Notifications** - Email (SMTP) + ntfy.sh push notifications (tiered: urgent/
  summary/debug) for run completion, failures, and debug alerts
- **Provider attribution** - Per-stage provider/model attribution in run manifest
- **Local model benchmark** - Ranks the installed local models on the real
  stages by speed, reliability and JSON/format compliance
  (see `tests/MODEL_BENCHMARK_README.md`); reports land on the Desktop and are
  never committed

## Portfolio Console (desktop app)

A native app for Windows, macOS and Linux: account value and positions, reports
as readable text, news, the schedule for automatic runs, order limits and keys.
English and Slovak, light and dark theme, five accent colours. It can stay next
to the clock and start when you sign in. Details:
[`desktop/portfolio-console/README.md`](desktop/portfolio-console/README.md).

The pictures show invented data.

| Dashboard | Settings |
|---|---|
| ![Dashboard](docs/showcase/console-dashboard.png) | ![Settings](docs/showcase/console-config.png) |

| Portfolio | App page in Slovak, light theme |
|---|---|
| ![Portfolio](docs/showcase/console-portfolio.png) | ![App page](docs/showcase/console-system.png) |

## Install (no building)

### Installer (recommended)

Download the installer for your system from
[Releases](https://github.com/DracieVajko/Trading212-AI-Assistant/releases/latest).
It contains its own Python 3.12 with all analysis packages, so nothing else
has to be installed.

| System | File | How |
|---|---|---|
| Windows 10/11 | `portfolio-console-<version>-windows-x86_64-setup.exe` | Run it. Installs for your user only (no admin), adds *Portfolio Console* to the Start menu and *Settings → Apps*; optional start at sign-in. |
| macOS, Apple chip | `portfolio-console-<version>-macos-aarch64.dmg` | Open it and drag *Portfolio Console* to *Applications*. |
| macOS, Intel | `portfolio-console-<version>-macos-x86_64.dmg` | Same as above. |
| Linux (Debian/Ubuntu), PC | `portfolio-console_<version>_amd64.deb` | `sudo apt install ./portfolio-console_<version>_amd64.deb` |
| Linux (Debian/Ubuntu), ARM | `portfolio-console_<version>_arm64.deb` | Same as above. |

Start **Portfolio Console** from the Start menu, Launchpad or app menu. The app
shows a short checklist: create the settings file and add your broker and AI
keys, then press **Run analysis**. The browser used by a few sources
(Playwright Chromium, about 150 MB) is optional and not included; without it
those sources are skipped. To add it, run `python -m playwright install
chromium` with the bundled Python (`python\python.exe` on Windows,
`python/bin/python3` elsewhere, in the folder below).

Where your files are: Windows `%LOCALAPPDATA%\Programs\Portfolio Console`,
macOS `~/Library/Application Support/Portfolio Console`, Linux
`~/.local/share/portfolio-console`. Settings, keys, reports and history live
there and are kept by updates and by uninstalling.

**Update:** App → Updates → *Check for updates* → *Update now*, or install a
newer installer over the old one.

**Remove:** Windows: *Settings → Apps → Portfolio Console → Uninstall* (also
removes the Start menu, sign-in and watchdog entries). macOS: delete the app
from *Applications*. Linux: `sudo apt remove portfolio-console`. To remove your
data too, delete the folder named above.

The downloads are not signed. Windows SmartScreen may ask for *More info → Run
anyway*; on macOS right-click the app → *Open* the first time, or allow it in
*System Settings → Privacy & Security*. Every download has a `.sha256` file to
compare with.

### Portable archive

1. Install [Python 3.12](https://www.python.org/downloads/). On Windows keep the
   *py launcher* option ticked.
2. Download the archive for your system and unpack it where you want to keep
   it. Do not run it from inside the ZIP.

   | System | File | Start |
   |---|---|---|
   | Windows 10/11 | `portfolio-ai-windows-x86_64.zip` | `Portfolio Console.exe` |
   | macOS, Apple chip | `portfolio-ai-macos-aarch64.tar.gz` | `portfolio-console` |
   | macOS, Intel | `portfolio-ai-macos-x86_64.tar.gz` | `portfolio-console` |
   | Linux, PC | `portfolio-ai-linux-x86_64.tar.gz` | `./portfolio-console` |
   | Linux, ARM | `portfolio-ai-linux-aarch64.tar.gz` | `./portfolio-console` |

3. In the checklist install the analysis components, create the settings file
   and add your keys.

**Update:** as above. A copy made with `git clone` is updated with `git pull`.

**Remove:** turn off *Start when I sign in*, press *Remove from search*, then
delete the folder. Your keys and reports are inside it.

## Quick Start (command line)

Two entry points (cmd and sh wrappers around the same Python CLIs):
- `run.bat` / `run.sh` – manual runs; `menu` lists the options (full report, automated pipeline, live, T212 analysis/export)
- `settings.bat` / `settings.sh` – administration; `menu` covers install/uninstall, cleanup/purge, settings, secrets, scheduler, startup entry, training pack and status

### 1. Install Dependencies (Python 3.12 required — use `py -3.12`)
```cmd
settings.bat install
```
This installs `requirements.txt` (pinned stack) **plus** the Playwright Chromium
browser (needed for the TradingView sweep, earnings layer 2 and the technicals
fallback). Equivalent manual steps:
```bash
py -3.12 -m pip install -r requirements.txt
py -3.12 -m playwright install chromium
```

### 2. Configure secrets
```bash
py -3.12 scripts/secrets_cli.py init
# Hidden prompts for your T212 credentials and provider keys.
# Destination is chosen automatically: outside the project when an agent
# works in this directory, the project api.env otherwise.
```
`api.env.example` documents every supported key.

### 3. Configure Portfolio

```bash
cp portfolio_config.example.json portfolio_config.json
cp investment_policy.example.json investment_policy.json
```

Then edit `portfolio_config.json` with your assets and `investment_policy.json`
with your limits. Both files are gitignored; only the `*.example.json`
templates are published. On Windows, use `copy` instead of `cp`.

`portfolio_config.json` is local by design: it may contain your watchlist,
broker symbols and model preferences. `data/`, `history/`, `logs/`, `reports/`
and `training_pack/` are gitignored local state.

### 4. Run (Python 3.12 required - use `py -3.12`)

Live auto-trading: `run.bat automated` sets `T212_LIVE_ORDER_ENABLED=1`,
`T212_LIVE_ACK=I_UNDERSTAND_LIVE_TRADING`, `T212_LIVE_BUY_AUTO_APPROVE=1`
by default (explicit user approval 2026-11-30). External overrides win
(set any to `0` before launching to disable live auto-orders). `run.bat live`
is kept as a thin wrapper for backward compatibility.

**Full report (requires a local LLM provider - Unsloth Desktop, LM Studio or Ollama - unless all providers fall back to deterministic output):**
```bash
py -3.12 portfolio_ai_assistant.py
```

**Custom config:**
```bash
py -3.12 portfolio_ai_assistant.py --config portfolio_config.json
```

Supported flags today: `--config <path>`, `--investment-engine`, `--generate-full-report`
(compatibility only; reports are always written), `--execution-mode {auto,public,locals}`,
`--branches {both,live,demo}`, `--api-only`, `--preflight`, `--t212-csv <path>`,
`--include-quantities`, and `--rotation-plan {none,average-down,short-rotation,cash-apy}`.
Planned / not implemented: `--no-ai`, `--asset`, `--scheduled`, `--validate-only`, `--dry-run`.

### Live and demo branches

`--branches both` (the default) runs both accounts in one process:

| Branch | Portfolio data | AI context | Orders | Reports |
|---|---|---|---|---|
| `live` | live account, fetched by the run | own prompt + own provider instance | live BUY/SELL when the kill switch is on; guard + ledger + caps | `reports/current/` |
| `demo` | demo account snapshot | own prompt + own provider instance | demo BUY/SELL, ledger-guarded | `reports/current/demo/` |

Shared between the branches: asset universe, market data and the news corpus
(both are cached per process, so the second branch does not fetch them again).
Isolated: portfolio snapshot, prompt, decisions, orders and report folder.

Live execution is opt-in: it requires `T212_LIVE_ORDER_ENABLED=1`,
`T212_LIVE_ACK=I_UNDERSTAND_LIVE_TRADING` and (for auto-approval)
`T212_LIVE_BUY_AUTO_APPROVE=1`. `run.bat automated` sets all three by default;
set any of them to `0` before launching to disable live orders. Live SELLs are
capped at 100 EUR per order by default.

**Duplicate protection.** `investment_engine/order_ledger.py` allows one order
per symbol and side per New York trading day. It reads the trade history and the
day-trader audit DB, so a plan made before the open and rerun after it is
recognised as the same idea and blocked, even if the quantity changed. Failed and
blocked attempts do not count; a genuinely new day does.

**Local model selection.** `python tests/model_benchmark.py --run-all` measures
every installed model on decision/finance/fast/writer/thinking stages and writes
a ranked report (speed, reliability, format compliance) to the Desktop. Results
are machine-local and gitignored; each machine runs its own benchmark.


### Trading 212 statement reconciliation (optional)

Export the Activity CSV from Trading 212 and either:

1. Put it in `data/t212_exports/` (the newest `from_*.csv` is picked up automatically), or
2. Pass `--t212-csv "C:\\path\\to\\statement.csv"` for one run.

The decision brief, snapshot and intelligence brief gain a **Broker Statement Reconciliation**
section. It shows the raw statement deposits/withdrawals, the bridge to API net deposits
(cashback/card credits and deposit-fee gross-up), and the P&L bridge (realised P&L +
dividends + interest − explicit costs + unrealised P&L). Full data is in
`portfolio_analysis.json` under `t212_statement_reconciliation`.

The CSV is read-only, local and ignored by Git (`data/`). It never replaces broker/API
truth; it is an independent check. API `fees_eur` covers the deposit fee only; FX conversion,
stamp duty and FTT are embedded in trade totals and are shown separately by the statement.

Slovak-language news feeds are disabled by default for the English report. Set
`enable_slovak_news: true` in the config to ingest them.

**Environment verification (offline, no secrets printed):**
```bash
py -3.12 scripts/verify_environment.py
py -3.12 scripts/verify_environment.py --smoke
```

### Batch Files (Windows)
```cmd
run.bat automated      # Daily automated run
run.bat full    # Full report with AI
run.bat t212-analysis  # T212 analysis only
```

## Configuration

### `portfolio_config.json`
- `assets` - Your portfolio assets with symbols, groups, aliases
- `settings` - Thresholds, AI backends, news settings
- `symbol_aliases` - T212 internal ticker → Yahoo Finance mappings
- `ai_backends` - Unsloth / LM Studio / Ollama model configuration

### Discovery 2 shortlist (manual tickers)

Discovery 2 builds a light shortlist of symbols for the day-trader watchlist.
It is **enabled by default**: when `settings.discovery2` is absent from your
local `portfolio_config.json`, the built-in defaults apply (`enabled: true`,
`shortlist_size: 8`, `sector_etfs_enabled: true`, `manual_tickers: []`). Set
`settings.discovery2.enabled` to `false` to opt out.

Manual tickers live in `settings.discovery2.manual_tickers` and are managed
with a small local CLI:

```bash
py -3.12 scripts/tickers.py add SYMBOL        # add one or more symbols
py -3.12 scripts/tickers.py remove SYMBOL     # remove one or more symbols
py -3.12 scripts/tickers.py list              # show manual + automatic sources
```

Manual tickers are **analysed in every run** — they are forced into the
shortlist regardless of score, even when a run reuses an existing watchlist.
Discovery 2 only ranks and selects symbols; **it never places orders** (any
execution still goes through the day-trader gates and order ledger). The CLI
edits only the gitignored config file; it never reads secrets or contacts a
broker. `list` shows the manual list, the automatic universe and, when present,
the last shortlist at `data/day_trader/trader/discovery_shortlist.json`.

### Secret storage

Credentials are **never** committed. `api.env` is gitignored and lives:

- by default in the **project folder** (`api.env`),
- on dev machines outside the workspace (`~/.portfolio-secrets/api.env`) when
  `PORTFOLIO_SECRETS_FILE` points there – so agents never see the file.

Create or update it from a hidden prompt (values are never echoed):

```cmd
py -3.12 scripts/secrets_cli.py init
py -3.12 scripts/secrets_cli.py status
py -3.12 scripts/secrets_cli.py check
```

The CLI picks the destination automatically (`--scope auto`): the user
location when the directory is an agent workspace (so the agent never sees the
file), otherwise the project `api.env`. Force it with `--scope project|user`.

`investment_engine.secrets.load_secrets()` reads this file into `os.environ` at
startup. The agent (OpenCode) is blocked by `opencode.json` permission rules
from reading `*.env` or the secrets directory. See `SECRET_POLICY.md`.

### `api.env` (legacy / example)

The tracked `api.env.example` uses placeholders only. Real credentials go in
the external file above. Do not paste live keys into issues, logs or commits.

Key reference (all optional unless noted; placeholders in `api.env.example`):

| Group | Keys |
|---|---|
| Broker | `TRADING212_API_KEY`, `TRADING212_API_SECRET`, `TRADING212_ACCOUNT_ID` |
| Execution safety | `T212_LIVE_ORDER_ENABLED`, `T212_LIVE_ACK` (never set in shipped configs) |
| Local AI | `LM_STUDIO_BASE_URL`, `LM_STUDIO_MODEL`, `LM_STUDIO_CONTEXT_TOKENS`, `LM_STUDIO_MAX_OUTPUT_TOKENS`, `LM_STUDIO_REASONING_EFFORT`, `OLLAMA_BASE_URL`, `OLLAMA_MODEL`, `UNSLOTH_BASE_URL`, `UNSLOTH_MODEL`, `UNSLOTH_API_KEY`, `UNSLOTH_ENABLED`, `MAX_CONCURRENT_MODELS` |
| Cloud fallback | `GEMINI_API_KEY`, `GEMINI_API_KEY_ALT`, `GEMINI_MODEL`, `OPENROUTER_API_KEY`, `OPENROUTER_MODEL`, `OPENCODE_ZEN_API_KEY`, `GROQ_API_KEY`, `GROQ_MODEL`, `OMNIROUTE_API_KEY`, `OMNIROUTE_BASE_URL`, `OMNIROUTE_MODEL` |
| Mode | `PROVIDER`, `EXECUTION_MODE`, `API_ONLY_CHAIN`, `PROVIDER_PRIORITY`, `LMSTUDIO_ENABLED`, `API_ONLY`, `LOAD_GUARD` |
| Run limits | `RUN_DEADLINE_SECONDS`, `RUN_WATCHDOG_SECONDS`, `CHAIN_BUDGET_SECONDS`, `PROVIDER_ATTEMPT_MAX_S` |
| Notifications | `NOTIFY_EMAIL*`, `NOTIFY_NTFY_TOPIC`, `NOTIFY_ON_FAIL`, `NOTIFY_ON_COMPLETE` |

### `investment_policy.json` and policy profiles

`investment_policy.json` holds caps, cash floor, earnings blackout, sizing and
averaging rules. `policy_profile` selects an optional preset that overrides the
matching fields; `custom` (the default) keeps the raw file values.

| Profile | Horizon | Adds to | Exits | Max position | Cash floor | Risk/trade |
|---|---|---|---|---|---|---|
| `passive` | 10+ years | core, long-term | manual only | 25% | 5% | 1.0% |
| `long_term` | 3-10 years | core, long-term | trims on core/long-term/thematic | 20% | 5% | 1.5% |
| `medium_term` | 1-3 years | + thematic | trims, all sleeves | 15% | 3% | 2.0% |
| `short_term` | days-months | thematic, tactical | full, never the core | 8% | 2% | 1.0% |
| `aggressive` | any | all sleeves | full, all sleeves | 30% | 0% | 3.0% |

```json
{ "policy_version": "v1", "policy_profile": "long_term", "...": "..." }
```

Rules that hold for every profile:

- A profile can **block or resize** a candidate; it can never create a trade.
  No committee decision means no plan, whatever the profile.
- Reconciliation `FAIL` and the earnings blackout still block BUY/ADD.
- Every override is listed in the report (`applied_overrides`), so a preset
  never silently changes a number.
- A preset only touches fields it defines; everything else stays as written.
- An unknown profile name marks the policy `INVALID` instead of guessing.

## Architecture

```mermaid
flowchart TD
    subgraph CONFIG["Configuration (local, gitignored)"]
        PC["portfolio_config.json"]
        ENV["api.env"]
        POL["investment_policy.json"]
    end

    subgraph FETCH["Fetch phase — shared between branches"]
        BROKER["Trading 212 API (GET reads; guarded POST/DELETE orders)"]
        MKT["Market data (yfinance)"]
        NEWS["News (RSS, finviz, TradingView — sanitized)"]
        EARN["Earnings calendar"]
    end

    subgraph BRANCHES["One process, two isolated branches"]
        LIVE["live branch — real portfolio, opt-in live orders"]
        DEMO["demo branch — own snapshot, demo orders"]
    end

    BRAIN["AI stage chain: LM Studio → Ollama → Unsloth → Gemini → OpenRouter → Groq → OmniRoute → deterministic fallback"]

    subgraph GATES["Deterministic gates"]
        TQ["Trend quality: false cross, chase, structure, volume"]
        LEDGER["Order ledger: 1 order per symbol+side per NY day"]
        POLICY["Policy caps + earnings blackout"]
    end

    subgraph OUT["Outputs"]
        REP["reports/current/ + reports/current/demo/"]
        HIST["history/ — permanent trade and decision memory"]
        MAN["run_manifest.json — per-stage provider attribution"]
    end

    CONFIG --> FETCH
    FETCH --> BRANCHES
    LIVE --> BRAIN
    DEMO --> BRAIN
    BRAIN --> GATES
    GATES --> DEMO
    LIVE --> REP
    DEMO --> REP
    LIVE --> HIST
    DEMO --> HIST
    BRAIN --> MAN
```

The pipeline itself is a sequence of small phases in
`investment_engine/run_phases/` (setup → broker → news → earnings →
enrichment → decisions → reporting); `run_engine.py` orchestrates, and the
CLI facade (`portfolio_ai_assistant.py`) is the only supported entry point.

### Where each number comes from (data provenance)

| Data class | Source | Where used | Trust level |
|---|---|---|---|
| Historical performance | Trading 212 Activity CSV, yfinance bars, `history/` DB | P&L bridge, backtesting, decision context | Broker statements and downloaded bars — verify against your broker |
| Current portfolio data | Trading 212 API snapshot | Snapshot, weights, exposure, sizing, execution gates | Broker truth at fetch time |
| Calculated metrics | Deterministic Python (indicators, reconciliation, weights, FX, exposure) | Every brief and report | Reproducible: pinned pandas/numpy/scipy, covered by tests |
| AI-generated opinions | LLM stage outputs (summary, decision, recommendation text) | Narrative sections of the reports only | Advisory; may be wrong; the winning provider/model per stage is recorded in `run_manifest.json` |

Orders can never originate from an AI sentence: execution flows only through
the deterministic gates above. AI text can propose, but only the guard, the
order ledger and the explicit live kill switch can place an order.

### Supported data sources

| Source | Provides | Required? |
|---|---|---|
| Trading 212 REST API | account, positions, order history; guarded order placement | for broker mode |
| yfinance | prices, fundamentals, FX, historical bars | yes |
| RSS feeds, finvizfinance, TradingView pages | 48h news, sentiment, scraped pages (sanitized) | optional |
| Trading 212 Activity CSV | statement reconciliation cross-check | optional |
| LM Studio / Ollama / cloud LLMs | interpretation text | local-first; cloud optional |
| `agent_data/` profiles | investor profile, tax facts, base rates | optional |

## Project Structure

```
portfolio_ai_assistant/
├── portfolio_ai_assistant.py   # Main entry point
├── portfolio_config.json       # Configuration
├── requirements.txt
├── api.env                     # Secrets (gitignored)
├── .gitignore
├── agent_data/                 # Investor operating data (examples tracked, real files local)
│   ├── investor_profile.example.yaml
│   ├── decision_log/           # Append-only decision records (gitignored)
│   ├── scratch/                # Working files, snapshots (gitignored)
│   └── charts/                 # Rendered chart pack (gitignored)
├── scripts/                    # verify_environment, ta_snapshot, fundamentals, decision_log
├── trading212/                 # T212 modules
│   ├── auth.py                 # Authentication
│   ├── portfolio.py            # Portfolio analysis
│   └── integration.py          # High-level integration
├── investment_engine/          # Core engine
│   ├── config/                 # Settings, policy profiles
│   ├── branches.py             # Live + demo branches (own snapshot, own AI)
│   ├── order_ledger.py         # One order per symbol+side per trading day
│   ├── notifications.py        # Email + ntfy.sh notification dispatch
│   ├── run_engine.py           # Run orchestrator (thin: calls run_phases)
│   ├── run_phases/             # One module per pipeline stage
│   │   ├── setup.py            # Run identity, watchdog, asset universe
│   │   ├── broker.py           # T212 fetch + canonical reconciliation
│   │   ├── news.py             # News fetch + source ledger
│   │   ├── earnings.py         # Earnings fast path + calendar layer
│   │   ├── enrichment.py       # Per-holding research + corpus/technicals
│   │   ├── decisions.py        # Per-scope LLM decision sections
│   │   ├── ai_context.py       # Machine context archive
│   │   └── reporting.py        # Briefs, diagnostics, result payload
│   ├── fetching.py             # T212/news/earnings/technicals fetchers
│   ├── run_state.py            # Per-run fallback + attribution state
│   ├── portfolio/              # Exposure, symbols, broker-first
│   │   ├── t212_view.py        # Snapshot accessors (one precedence rule)
│   │   ├── exposure.py         # API-based exposure + actionability
│   │   └── ...
│   ├── providers/              # LLM providers (LM Studio, Ollama, Gemini, etc.)
│   │   ├── generation.py       # Routing, chained generation, fallback
│   │   ├── telemetry.py        # Local-AI attempt tracker
│   │   ├── health.py           # Load-guard busy detection
│   │   └── ...
│   ├── reporting/              # Brief/snapshot/deep-dive builders
│   │   ├── sections.py         # Formatting helpers extracted from main.py
│   │   └── ...
│   ├── rotation.py             # Advisory rotation strategies
│   └── ...
├── experimental/               # Research configs + thin compatibility shims
│   └── README.md               # Status and rules
├── desktop/portfolio-console/  # Rust desktop app + headless CLI (egui)
│   ├── crates/console-core/     # UI-free logic (config, schedule, runs, autostart)
│   ├── crates/console-cli/      # Headless CLI
│   └── crates/console-app/      # egui front end (sidebar, charts, system tray)
├── examples/                   # Anonymized example outputs
│   ├── github/                 # Example reports, README
│   └── test_fixture_config.json # Sample config used by offline checks
├── tests/                      # Unit tests
│   ├── model_benchmark.py      # Local model benchmark (results: Desktop, gitignored)
│   ├── test_branches.py        # Live/demo branch isolation
│   ├── test_order_ledger.py    # Duplicate-order protection
│   ├── test_rotation.py        # Rotation tests
│   └── test_load_guard.py      # Load-guard tests
├── reports/                    # Generated reports (gitignored)
├── logs/                       # Runtime logs (gitignored)
├── data/                       # Cache/data
└── run_*.bat                   # Windows batch helpers
```

### Package roles and boundaries

- `portfolio_ai_assistant.py` is the only supported CLI facade. It parses
  arguments, sets up logging, calls `investment_engine.main.run_engine`, and
  publishes reports.
- `investment_engine/` is the production domain engine: settings, portfolio
  canonicalization (`broker_first`), research, providers, accounting, and
  reporting.
- `trading212/` is the production broker adapter. The former root
  `trading212_*.py` compatibility shims were removed; launchers use
  `py -3.12 -m trading212.integration`.
- `experimental/` keeps research configs and thin compatibility shims. The
  canonical backtest engine lives in `investment_engine/backtesting/` with tests
  in `tests/backtest/`; production packages must never import `experimental/`.
- `scripts/` contains offline verification and operator tooling, not runtime
  pipeline code.

### Rust CLI + MCP engine (sibling repository)

The standalone `invest` CLI, the MCP servers (`invest-mcp`, `invest-mcp-http`),
the local WebUI and the Cindy plugin live in the sibling repository
[invest-harness-plugins](https://github.com/DracieVajko/invest-harness-plugins).
They share their own `invest-core` engine and the `%APPDATA%\invest-connector`
(Windows) / `~/.config/invest-connector` (Linux, macOS) config and data folder.
This repository does not vendor that engine; the Python assistant and the Rust
Portfolio Console here remain self-contained.

## Agent tooling (TA snapshots, charts, fundamentals, decision log)

```cmd
py -3.12 scripts/ta_snapshot.py --symbol AAPL --exchange NASDAQ --currency USD --benchmark SPY
py -3.12 scripts/ta_snapshot.py --symbol AAPL --charts agent_data/charts
py -3.12 scripts/fundamentals.py --symbol AAPL
py -3.12 scripts/decision_log.py new --ticker AAPL --mode M1 --verdict HOLD --confidence medium
py -3.12 scripts/verify_environment.py   :: preflight incl. matplotlib + pip-check gate
```

- `ta_snapshot.py` writes an Appendix-B7 JSON (`agent_data/scratch/`, gitignored):
  exact Wilder/SMA/EMA/Bollinger math, B3 regimes, zones, drawdowns, percentiles.
- `--charts` renders C1–C5 PNGs (12×7", 150 dpi, colorblind-safe) into `agent_data/charts/`.
- `fundamentals.py` builds the §5.2 pack (TTM, margins, FCF, ROIC, growth) from
  yfinance statements; gaps are null with notes, never invented.
- Copy `agent_data/*.example.*` to the real names and fill them in; without a
  profile, suitability conclusions are provisional.

## Security model

- **Broker access has three layers** (see `docs/security.md`):
  1. Read-only analysis (`trading212/` package): `Trading212Auth.make_request`
     refuses every non-GET call at code level.
  2. Demo order execution (`investment_engine/day_trader/broker/t212_orders.py`):
     POST/DELETE on a demo client, gated by `guard.evaluate`, the order ledger
     and a kill switch.
  3. Live-capable low-level client (same module, `environment="live"`):
     writes blocked unless `T212_LIVE_ORDER_ENABLED=1` and
     `T212_LIVE_ACK=I_UNDERSTAND_LIVE_TRADING`. `run.bat automated` sets these
     plus `T212_LIVE_BUY_AUTO_APPROVE=1` by default; set any to `0` to disable
     live orders instantly.
- **Outbound market data is GET-only** (yfinance, RSS, TradingView pages) plus
  the configured local/cloud LLM endpoints. Order traffic is POST/DELETE to the
  Trading 212 order endpoints, only through the guarded execution layer. LLM
  queries carry public identifiers only (ticker, company, topic) — never
  positions, values, account ids or keys.
- **Secrets live in `api.env`** (gitignored) and `agent_data/*.yaml`
  (gitignored). Tracked are only `*.example.*` placeholders and `.gitkeep`.
- **Scraped news is sanitized** before use: prompt-injection shapes are
  quarantined (hash retained, text dropped), query strings stripped.
- **Permanent memory:** `history/` keeps buys, sells and AI decisions with
  reasons. `settings.bat cleanup` and `settings.bat purge` only touch `reports/` and
  `logs/`, never `history/`.
- **Mode separation:** logs go to `logs/live/` or `logs/demo/`; day-trader
  reports go to `reports/day_trader/live/` or `reports/day_trader/demo/`.

## LM Studio setup and local model configuration

LM Studio, Unsloth Desktop (next section) and Ollama are interchangeable
local backends; pick the primary with `provider` and the order with
`provider_priority`.

1. Install [LM Studio](https://lmstudio.ai), load one small model, and start
   the local server (`Developer` tab → `http://127.0.0.1:1234/v1`). No API key
   is needed locally.
2. Point the engine at it in `api.env`:
   `LM_STUDIO_BASE_URL=http://127.0.0.1:1234/v1` and
   `LM_STUDIO_MODEL=<model-id>`.
3. `MAX_CONCURRENT_MODELS=1` keeps loading exclusive: when the chain moves to
   another model, the previous one is evicted instead of stacking VRAM.
4. `LM_STUDIO_BANNED_MODELS` (default `27b`) lists name fragments that must
   never be loaded; `LM_STUDIO_EVICT_TIMEOUT_S` (default 120) is how long the
   engine keeps retrying when LM Studio reloads a banned or foreign model
   because a request was still queued. Exclusivity is re-verified before every
   warmup, not just once at load time.
5. Prompt sizing is conservative (`chars/2` heuristic) and controlled by
   `LM_STUDIO_CONTEXT_TOKENS` / `LM_STUDIO_MAX_OUTPUT_TOKENS`;
   `LM_STUDIO_REASONING_EFFORT=none` disables thinking tokens. A
   "context size has been exceeded" 400 is parsed for the real token count and
   retried smaller instead of hanging.

### Unsloth Desktop (local OpenAI-compatible server)

Unsloth Desktop serves an OpenAI-compatible API (llama-server underneath) on
`http://127.0.0.1:8888/v1` by default, protected by a key created in
**Settings → API** (`sk-unsloth-…`).

```env
UNSLOTH_BASE_URL=http://127.0.0.1:8888/v1
UNSLOTH_API_KEY=sk-unsloth-...
UNSLOTH_MODEL=unsloth/NVIDIA-Nemotron-3.5-Bolt-E4B-GGUF
# alternative served by the same API:
# UNSLOTH_MODEL=huihui-ai/Huihui-Qwythos-9B-Claude-Mythos-5-1M-abliterated-GGUF
```

The exact model ids come from `GET /v1/models`. The default is the Nemotron
3.5 Bolt E4B GGUF (the model benchmarked best on this machine); the 9B Qwythos
is a heavier alternative. Unsloth joins the local chain only when a key is
configured, and it is never part of API-only mode.

Switch provider/model from the console (writes `portfolio_config.json`, never
shows a key value):

```cmd
py -3.12 scripts/configure.py providers
py -3.12 scripts/configure.py provider unsloth
py -3.12 scripts/configure.py local-model unsloth unsloth/NVIDIA-Nemotron-3.5-Bolt-E4B-GGUF
py -3.12 scripts/configure.py priority unsloth,ollama,lmstudio
```

### Per-stage routing (`portfolio_config.json` → `ai_backends`)

| Stage | Config key | Typical pick |
|-------|------------|--------------|
| `summary` | `writer_model` | small instruct model (clear prose) |
| `discovery` | `thinking_model` | reasoning model, wide context |
| `decision`, `ai_recommendations` | `finance_model` | reasoning + math strength |
| everything else | `decision_model` | chain default |

Run the benchmark on your own machine before trusting any example name:
`python tests/model_benchmark.py --run-all` ranks every installed model per
stage on speed, reliability and JSON/format compliance. Results land on the
Desktop and stay gitignored — each machine runs its own benchmark. Dense
models 27B+ are opt-in (`--include-large`), deliberately: they are slow on
consumer hardware and add nothing the stage needs.

Benchmark result on the author's machine (2026-11): a small sparse MoE
(`nvidia-nemotron-3.5-bolt-e4b`) reached ~45–51 tok/s with 5/5 format
compliance and beat a 9B dense model (~5 tok/s, broken JSON) — decisively.

Chain: LM Studio → Ollama (Pi) → Unsloth (local) → Gemini → OpenRouter `:free` → Groq →
OmniRoute → deterministic fallback. OpenCode Zen is opt-in
(`OPENCODE_ZEN_IN_CHAIN=1`). The order is configurable with
`provider_priority` (env `PROVIDER_PRIORITY`, or
`configure.py priority unsloth,ollama,lmstudio`). The real winner per stage is
recorded in `run_manifest.json` (`providers_per_stage`). Configure in the
`ai_backends` section of `portfolio_config.json`.

## Financial calculations

All numeric outputs are deterministic Python — the same inputs always produce
the same numbers:

- **Technical indicators** — SMA/EMA/MACD/Bollinger, plus the frozen manual
  variants of RSI, ATR and ADX (SMA-rolling, **not** Wilder RMA), a static-band
  Supertrend and a rolling-20 VWAP. Support/resistance comes from the **prior**
  20 bars (the current bar is excluded, so a breakout can actually be
  detected), and the yfinance snapshot loads a full year so SMA_200 is
  populated for long-term trend checks. The manual engine is canonical
  (details in [Technical indicators](#technical-indicators-optional-dependencies)).
- **Broker statement reconciliation** — deposits/withdrawals bridge to API net
  deposits, and the P&L bridge: realised P&L + dividends + interest − explicit
  costs + unrealised P&L (see the [reconciliation section](#trading-212-statement-reconciliation-optional)).
- **Broker exposure** — per-asset value, weight and actionability from the
  broker snapshot (static PIE CSV configs were removed).
- **Allocation and weights** — per-asset weight and group caps from the
  selected policy profile.
- **Rotation simulation** — trim/reinvest strategies with simulated APY
  (advisory only; see [Rotation strategies](#rotation-strategies-advisory-only)).

Pinned stack: `pandas==2.2.3`, `numpy==1.26.4`, `scipy==1.13.1` — see the note
in Technical indicators for why.

## Risk management

Deterministic, layered, and no single gate decides a trade:

1. **Trade-safety gates** (`investment_engine/research/trend_quality.py`,
   wired into `apply_trade_safety`) — a BUY is withheld (downgraded to HOLD
   with a stated reason) when:
   - **false golden cross** — the 20-day MA crossed above the 50-day MA while
     the 50-day MA is still declining, or the pair whipsawed repeatedly in the
     lookback window;
   - **chase risk** — the price is extended far above its 20-day MA after a
     near-vertical run (buying tops is not a plan);
   - **distribution** — lower highs with a broken support level;
   - **volume-less squeeze breakout** — price closed above a compressed MA
     range without the volume to confirm it. Missing data never blocks a
     decision.
2. **Policy profiles** (`investment_policy.json`) — cap position size, keep a
   cash floor, and block BUY during the earnings blackout and after a
   reconciliation FAIL (table above). A profile can block or resize a
   candidate; it can never create a trade.
3. **Order ledger** (`investment_engine/order_ledger.py`, demo and live)
   — one order per symbol and side per New York trading day, checked against
   both the trade history and the audit DB; reruns cannot repeat an order even
   with a different size.
4. **Live execution kill switch** — live orders require
   `T212_LIVE_ORDER_ENABLED=1`, an explicit acknowledgement (`T212_LIVE_ACK`)
   and (for auto-approval) `T212_LIVE_BUY_AUTO_APPROVE=1`. `run.bat automated`
   sets all three; set any to `0` to disable live orders instantly.
5. **Concentration checks** — per-asset weight cap and total exposure in the
   snapshot.

## Scheduled operation

Windows Task Scheduler (or double-click `run.bat full`, which pins Python 3.12):

```cmd
py -3.12 portfolio_ai_assistant.py --config portfolio_config.json --investment-engine --generate-full-report
```

With rotation and CSV toggle:
```cmd
py -3.12 portfolio_ai_assistant.py --config portfolio_config.json --investment-engine --generate-full-report --rotation-plan average-down --include-quantities
```

The production scheduled runner is `run.bat automated`: it enables live
auto-trading (see the kill-switch flags above), runs both branches with the day
trader and `--auto-update`, and scores past decisions. `settings.bat training-publish`
exports the weekly training pack and pushes it to the private pack repo.

> Note: `--scheduled` is planned / not implemented. The batch files above pass only
> the actually supported flags. A `runtime/run.lock` single-run lock plus exit codes
> `3` (already running) / `4` (partial) / `5` (broker sync failed) are likewise
> planned / not implemented.

Current outputs per run (see `portfolio_ai_assistant.write_reports`):

```text
reports/current/portfolio_intelligence_brief.md  # short human brief (≤60 lines, read this)
reports/current/portfolio_decision_brief.md      # curated deterministic brief
reports/current/t212_portfolio_snapshot.md       # full broker inventory
reports/current/portfolio_analysis.json          # canonical machine-readable result
reports/current/failed_tickers.md                # only when tickers are unresolvable
reports/current/rotation_plan.md                 # advisory rotation plan (when --rotation-plan is non-none)
reports/current/run_manifest.json                # run_id, sha256, counts, recon, providers, indicator engine
reports/ai_context/ai_context_<run_id>.md        # full machine archive
reports/debug/<run_id>/                          # raw dump, recon diagnostics, run log
reports/archive/<run_id>/                        # full copy of current/ for this run
```

Provider policy: local-first chain (LM Studio → Ollama → Unsloth → Gemini →
OpenRouter `:free` → Groq → OmniRoute → deterministic fallback). The primary is
set with `provider`; reorder the whole chain with `provider_priority`.
Unsloth Desktop is the usual local pick when LM Studio is not running. Disable
locals with `--execution-mode public` / `API_ONLY=1`, or LM Studio alone with
`LMSTUDIO_ENABLED=0`. Every run records the actual winning provider/model
per stage in `run_manifest.json` (`providers_per_stage`); `provider` is the
winners summary, `stance` the human portfolio stance.

Exit codes today: `0` success · `1` report/LLM-stage failure · `2` config error
(unknown flags also exit `2` via argparse).

Pre-flight checks (offline, no secrets printed):

```cmd
py -3.12 scripts/verify_environment.py          :: interpreter, deps, gitignore, syntax
py -3.12 scripts/verify_environment.py --smoke  :: plus one fast offline test module
py -3.12 -m pytest tests/ -q                    :: full offline unit suite (includes tests/backtest)

`run.bat automated` and `run.bat full` call `scripts/verify_environment.py`
first, which runs the same environment check and aborts the run (exit `2`)
when it fails - a broken environment fails immediately, not 20 minutes in.

Quality gates (dev dependencies from `requirements-dev.txt`; config in
`pyproject.toml`):

```cmd
ruff check .                                        :: correctness lint (F + E9)
py -3.12 -m pytest tests/ -q --cov=investment_engine  :: coverage report
py -3.12 -m mypy investment_engine                    :: type baseline (non-blocking)
py -3.12 -m pip_audit --desc on                       :: dependency CVE audit
```

CI runs the lint gate on Ubuntu, the watchdog tests on Windows, and keeps
mypy/pip-audit report-only until their baselines are reviewed.
```

## Technical indicators (optional dependencies)

`pandas-ta` is optional and NOT required. When installed, `TechnicalAnalyzer` uses the
`pandas-ta` engine; otherwise it falls back to deterministic manual indicators
(SMA/EMA/MACD/RSI/Bollinger/ATR/simplified ADX and Supertrend, OBV, rolling VWAP, …).
Both paths are covered by tests, but numerics differ — see the tracked
`docs/archive/audit/PROJECT_AUDIT.md` (Technical Indicator Audit) and run
`scripts/verify_environment.py` to see which engine would activate on your PC. `tzdata` is a core requirement so `ZoneInfo` works on Windows.
Pinned stack (reproducible installs): `pandas==2.2.3`, `numpy==1.26.4`,
`scipy==1.13.1` — pandas 3.x is not supported (breaks frozen manual-v1 numerics).

Secrets: `api.env` holds real keys — never commit it, never paste logs containing
`Authorization`/`Bearer`/`key=` values (the tool redacts them automatically).

## Output (legacy layout note)

- `reports/portfolio_analysis.md` - Human-readable Markdown (compat copy of the main report)
- `reports/portfolio_analysis.json` - Machine-readable JSON (compat copy)
- `reports/archive/` - Timestamped history (new layout: `YYYY-MM-DD/<run_id>/`)
- `reports/latest/` - Always the newest complete run (published atomically)

## Notifications (optional)

The engine can send notifications after a run:

- **Email** (SMTP) — daily/weekly report summary
- **ntfy.sh** — push notifications to mobile (iOS/Android)
- **Windows toast** — local desktop notification (Windows 10/11)

Configure in `api.env`:
```env
NOTIFY_EMAIL=your@gmail.com
NOTIFY_EMAIL_PASSWORD=your_app_password
NOTIFY_EMAIL_TO=recipient@example.com
NOTIFY_NTFY_TOPIC=portfolio-alerts
NOTIFY_ON_FAIL=1
NOTIFY_ON_COMPLETE=1
NOTIFY_DESKTOP=1
```

- `NOTIFY_ON_FAIL=1` — sends urgent email + ntfy + toast on run failure/PARTIAL
- `NOTIFY_ON_COMPLETE=1` — sends summary email + toast on successful run
- `NOTIFY_DESKTOP=1` — enables the Windows toast (off by default; uses the
  PowerShell AppId, no app registration needed)
- If not configured, notifications are silently skipped (no errors)

## Rotation Strategies (advisory only)

The engine supports advisory rotation strategies via `--rotation-plan`:

| Strategy | Description |
|---|---|
| `average-down` | Reduce losing positions by `trim_pct` (default 30%), reinvest at same ticker |
| `short-rotation` | Reduce losing positions, rotate released capital to target ticker |
| `cash-apy` | Full reduction to cash, earn simulated APY, repurchase when accumulated |

```cmd
py -3.12 portfolio_ai_assistant.py --config portfolio_config.json --investment-engine --generate-full-report --rotation-plan average-down --include-quantities
```

Output: `reports/current/rotation_plan.md` (advisory, no orders executed).

## Load Guard (provider busy detection)

Local LLM providers (LM Studio, llama.cpp, Ollama) are automatically skipped when:
- Host is unreachable (connect refused) → 300s cooldown
- Host is busy (GPU/CPU/RAM metrics exceed thresholds) → 120s cooldown
- Model is not resident (Ollama `/api/ps`) → 120s cooldown
- Generation attempt times out → 300s cooldown

Falls back to cloud APIs (Gemini → OpenRouter → Groq → OmniRoute)
automatically.

Kill switch: `LOAD_GUARD=0` in `api.env` disables all guard checks.

## Free vs Pro (training data)

The repository ships with **empty, gitignored training data**. Two ways to fill it:

- **Free** — build it yourself: `py -3.12 scripts/bootstrap_data.py`, then run the
  assistant and `scripts/score_signals.py`. Takes time; the dataset grows with
  every run.
- **Pro (paid)** — import a sanitized training pack with
  `py -3.12 scripts/import_training_pack.py --pack <file>.zip`. The pack contains
  anonymized signal outcomes, trade scores, decision outcomes and strategy
  metrics; no account IDs, positions or secrets.

“Every run is training” means the feedback dataset improves; LLM weights are
never fine-tuned. See `docs/product/training-pack.md`.

## Backtest research CLI (advisory only)

The vectorized backtest sandbox has been promoted to
`investment_engine/backtesting/`. It **never places orders** and never
imports a broker; outputs go to `reports/backtest/` (gitignored).

```cmd
py -3.12 scripts/backtest.py run --config experimental/backtest/config/tech_pie_pullback_v1.json --data tests/backtest/fixtures/sample_ohlcv.csv --fx experimental/backtest/config/fx_rates.json --output reports/backtest/smoke
py -3.12 scripts/backtest.py walkforward --config experimental/backtest/config/walkforward.json
py -3.12 scripts/backtest.py compare --config experimental/backtest/config/phase2_comparison.json
py -3.12 scripts/backtest.py report --run-json reports/backtest/<run>.json
```

Log and compare runs in the local SQLite registry (`data/research.db`,
gitignored):

```cmd
py -3.12 scripts/experiments.py log --run-json reports/backtest/<run>.json
py -3.12 scripts/experiments.py list
py -3.12 scripts/experiments.py best --metric sharpe_ratio
py -3.12 scripts/experiments.py compare <run-a> <run-b>
```

Tests: `py -3.12 -m pytest tests/backtest -q`.

## ML baseline (disabled by default)

```cmd
set ML_BASELINE_ENABLED=1
py -3.12 scripts/ml_baseline.py --features features.csv --labels labels.csv --output reports/ml_baseline.md
```

Pure-numpy logistic regression + walk-forward. Advisory only; never runs in the
scheduled pipeline. Optional RL experiments live in `experimental/rl/` (separate
venv, never imported by production).

## Target-position rebalance (advisory → demo)

```cmd
py -3.12 scripts/rebalance.py --target target_weights.json --positions positions.json --prices prices.json --cash 1000 --equity 2000 --output reports/rebalance.md
```

Advisory by default (no orders). Demo mode only with `T212_REBALANCE_DEMO=1`. Live mode only with `T212_LIVE_ORDER_ENABLED=1`, `T212_LIVE_ACK=I_UNDERSTAND_LIVE_TRADING`, `T212_LIVE_BUY_AUTO_APPROVE=1`. Every mode routes orders through the existing guard/ledger/caps.

## Broker-less general assistant

A second entry point works without any broker API:

```cmd
py -3.12 scripts/import_holdings.py --file holdings.csv --out data/manual_holdings.json
py -3.12 scripts/watch.py add AAPL MSFT
py -3.12 general_assistant.py --config portfolio_config.json --holdings data/manual_holdings.json
```

- Holdings come from **CSV/JSON** (and **XLSX** when `openpyxl` is installed).
- The permanent watchlist lives in `settings.watchlist.manual_tickers`
  (`scripts/watch.py add|remove|list`), separate from Discovery 2 tickers.
- `general_assistant.py` writes `reports/general/general_brief_<date>.md` with
  holdings, weights, concentration and the watchlist.
- The manual adapter is strictly read-only: it has no order path and raises on
  any order call. No broker connection, no secrets.

Transaction-only exports are also supported. `import_holdings.py` detects the
DEGIRO `Transactions.csv` and XTB `Cash operations` layouts and rebuilds net
positions and average cost:

```cmd
py -3.12 scripts/import_holdings.py --file Transactions.csv --symbol-map isin_map.json
py -3.12 scripts/import_holdings.py --file cash_operations.xlsx --format xtb
```

Valuation in that mode is the last traded price, and the JSON says so
(`"valuation": "last_trade_price"`). Details and limits:
[`docs/product/broker-integrations.md`](docs/product/broker-integrations.md).

## Broker integrations

`investment_engine/brokers/` holds one adapter contract and several back ends:

| Adapter | Orders | Notes |
|---|---|---|
| `manual` | no | CSV/JSON/XLSX holdings export, strictly read-only |
| `alpaca` | paper yes, live gated | REST v2, paper by default, **unverified** |
| `ibkr` | paper yes, live gated | Client Portal Web API via the local gateway, **unverified** |
| `saxo` | simulation yes, live gated | OpenAPI; market orders only, brackets refused, **unverified** |
| `t212` | via the main pipeline | `portfolio_ai_assistant.py` keeps reconciliation and live gates |

```cmd
py -3.12 scripts/broker.py list
py -3.12 scripts/broker.py status --broker alpaca
py -3.12 scripts/broker.py order --broker alpaca --symbol AAPL --qty 1
```

`order` without `--confirm` only prints the ticket. Alpaca credentials come
from `ALPACA_API_KEY_ID` / `ALPACA_API_SECRET_KEY`; IBKR uses the local Client
Portal Gateway session (optional `IBKR_GATEWAY_TOKEN`); Saxo uses
`SAXO_ACCESS_TOKEN`. Every adapter gates live orders behind its own
`*_LIVE_ORDER_ENABLED` + `*_LIVE_ACK` pair. The research that picked Alpaca
first, and the matrix for TradeStation, Tiger, Scalable and the no-API brokers
(DEGIRO, XTB, Revolut), is in
[`docs/product/broker-integrations.md`](docs/product/broker-integrations.md).

Non-secret settings are configurable from the CLI and stored in the gitignored
`portfolio_config.json`; `scripts/broker.py` reads them as defaults:

```cmd
py -3.12 scripts/configure.py show
py -3.12 scripts/configure.py set broker alpaca
py -3.12 scripts/configure.py set environment paper
py -3.12 scripts/configure.py check

REM providers, models, fallbacks and priority
py -3.12 scripts/configure.py providers
py -3.12 scripts/configure.py provider unsloth
py -3.12 scripts/configure.py model decision unsloth/NVIDIA-Nemotron-3.5-Bolt-E4B-GGUF
py -3.12 scripts/configure.py local-model unsloth huihui-ai/Huihui-Qwythos-9B-Claude-Mythos-5-1M-abliterated-GGUF
py -3.12 scripts/configure.py priority unsloth,ollama,lmstudio
py -3.12 scripts/configure.py toggle lmstudio off
```

`check` prints only `set` / `missing` for each credential name; it never prints
a value.

Alpaca, IBKR and Saxo are **unverified**: they were built from vendor docs and
mocked tests, without a live or paper account. `scripts/broker.py list` shows
the status and unverified adapters warn on every command. To report a mapping
bug, attach the read-only probe output (counts and field names only, no values):

```cmd
py -3.12 scripts/broker_smoke.py --broker alpaca --out smoke_alpaca.json
```

## Command line next to the desktop app

The app itself is described in
[`desktop/portfolio-console/README.md`](desktop/portfolio-console/README.md).
Its core also has a headless CLI (`console-cli`).

The Python CLI got matching commands (`scripts/configure.py`):

```cmd
py -3.12 scripts/configure.py set demo off        # demo_enabled
py -3.12 scripts/configure.py set live on         # live_enabled
py -3.12 scripts/configure.py config get settings.day_trader.execution.live_enabled
py -3.12 scripts/configure.py config set settings.day_trader.execution.max_order_eur 250
py -3.12 scripts/configure.py config unset settings.day_trader.execution.live_max_order_eur
py -3.12 scripts/configure.py runs --limit 5
```

`config` paths are dotted paths from the root of `portfolio_config.json`;
values are parsed as JSON when possible, otherwise as strings.

## Daily digest and notifications

Every complete run writes one page with the essentials:

```
reports/digest/digest_<date>.md
reports/digest/digest_<date>.json
```

It contains status, reconciliation, stance, regime, top holdings, monitoring,
earnings, **today's executed/attempted orders** (live and demo, read from the
audit DBs) and links to the full reports. Build it manually from an existing
analysis with:

```cmd
py -3.12 scripts/digest.py --analysis reports/current/portfolio_analysis.json
```

Notifications reuse the existing email/ntfy settings; the completion message
now includes the digest path. No secrets are included in the digest.

## Watchdog (startup scheduler, no Task Scheduler)

`scripts/watchdog.py` runs from PC login until shutdown or manual stop:

```cmd
py -3.12 scripts/watchdog.py add 09:00
py -3.12 scripts/watchdog.py remove 09:00
py -3.12 scripts/watchdog.py list
py -3.12 scripts/watchdog.py start
py -3.12 scripts/watchdog.py stop
py -3.12 scripts/watchdog.py status
py -3.12 scripts/watchdog.py run-now
```

- Schedule lives in `watchdog.json` (gitignored): `timezone`, `runs`, `days`,
  `command`, `run_timeout_seconds`, `catch_up`. `run_timeout_seconds`
  (default 3600) bounds one run; a timeout returns 124 and kills the shell's
  process tree. `command` runs through the platform shell, so it must be
  trusted local configuration.
- `settings.bat startup-install` (or `settings.sh startup-install`) creates the
  per-user startup entry: a Windows Startup shortcut (`pyw -3.12 ... start`,
  falling back to `pythonw`/`python`), an XDG autostart `.desktop` entry on
  Linux, or a `~/Library/LaunchAgents` plist on macOS; `startup-uninstall`
  stops the watchdog and removes the entry.
- `status` reports whether the startup entry is `installed`, `outdated`, or
  `missing` and its path, so a silent install failure is visible.
- One process, one sleep loop, no polling of the system: low RAM (~21 MB
  measured). A single-instance lock lives in `runtime/`; a stale PID file is
  detected and replaced. `stop` writes a flag that is checked every 10 s.
- Disable any old Task Scheduler entries for the same runs to avoid duplicates.

### Memory footprint (measured 2026-12-05)

| Process | RSS at import |
|---|---|
| `scripts/watchdog.py` | ~20 MB |
| `general_assistant.py` | ~22 MB |
| `investment_engine.main` (full pipeline) | ~94 MB |

The pipeline figure dropped from ~135 MB after `scipy` moved behind lazy
imports in `research/peak_valley.py` and `research/multi_timeframe_sr.py`, and
the `research/__init__.py` re-exports became lazy (PEP 562). Heavy work
(pandas, yfinance) still loads only when a run actually needs it.

## SEC filing analysis (advisory prompts + evidence)

Seven evidence-first 10-Q prompts (revenue by business, guidance changes, new
risks, cash burn, insider Form 4 footnotes, customer concentration,
quarter-over-quarter diff) live in `investment_engine/research/filing_prompts.py`.
They require the model to name the filing section for every number — no price
targets, no invented values, no orders. When a `filing_analysis` dict is passed
to the `equity_research_analyst` skill, the prompts are attached to its output.

```cmd
set SEC_USER_AGENT=Your Name you@your-domain.tld
py -3.12 scripts/filing_analysis.py --ticker TSLA --output reports/filing_analysis_TSLA.md
```

SEC requires a declared User-Agent with a real contact; without
`SEC_USER_AGENT` the command exits with a clear error. Network is cached under
`data/cache/sec_filings/` (gitignored). EDGAR fetch, deterministic evidence
extraction and the prompt library are covered by offline tests with mocked
network.

Daily run integration is opt-in and fail-open:

```cmd
set SEC_USER_AGENT=Your Name you@your-domain.tld
set FILING_ANALYSIS_ENABLED=1
set FILING_ANALYSIS_MAX_TICKERS=2
set FILING_ANALYSIS_PROMPTS=1,2,4,7
```

When enabled, the run processes the largest holdings, writes
`reports/filing_analysis_<run_id>_<TICKER>.md`, and adds extra provider calls.
A failed filing or prompt is logged and the main run continues.

## Decision quality and strategy health (advisory only)

```cmd
py -3.12 scripts/signal_scorecard.py --db data/portfolio_signals.db --output reports/signal_scorecard.md
py -3.12 scripts/strategy_health.py --input reports/strategy_health_input.json --output reports/strategy_health.md
py -3.12 scripts/data_health.py --symbols AAPL MSFT --db data/market_data.db --as-of 2024-01-05 --output reports/data_health
```

These reports are advisory: no orders, no broker calls, no schedulers.

## Roadmap

Planned, not implemented yet (the flags are documented today, argparse rejects
them until they exist):

- `--scheduled` Task Scheduler mode with a `runtime/run.lock` single-run lock
  and exit codes `3` (already running), `4` (partial), `5` (broker sync failed)
- `--no-ai`, `--asset`, `--validate-only`, `--dry-run` flags
- an optional, anonymized way to share benchmark results between machines
  (results themselves stay local and gitignored)
- continued docs polish as the project grows

No timeline promises — development happens between market hours and life.
Nothing on this roadmap is an investment feature or a returns claim.

## Training phase (script tuning, not model fine-tuning)

The project is in a **training/tuning phase**: the goal is to make the
deterministic script trigger the right trades at the right time, together with
the connected LLM (LM Studio / Ollama / cloud fallback). The LLM itself is
**never fine-tuned** — it is used only for interpretation, so every provider
in the chain (local or cloud) keeps working and fallbacks stay intact.

How the script "learns":

- **Demo trade scoring** (`investment_engine/day_trader/scoring.py`): every
  closed demo trade is scored on P&L (40 %), hold time (20 %), risk:reward
  (20 %) and stop-loss adherence (20 %).
- **Feedback loop** (`investment_engine/day_trader/demo_feedback.py`): scores,
  per-symbol win rates and short "lessons" are injected into the AI prompt on
  every run, so the model sees its own mistakes and avoids repeating them.
- **Market playbook** (`docs/research/market-evaluation-playbook.md`): distilled
  rules from external briefs; updated only with general, observable, testable
  rules.
- **Weekly earnings calendar**: a `stocks_earnings.md` file (date, ticker,
  company) dropped into the project root each week is read automatically and
  injected as an earnings-catalyst block into the AI prompt.
- **Watchdog**: configurable priority/cooperative mode for sharing LM Studio
  with interactive use; cooperative mode pauses and falls back to the cloud API
  after 1 hour.

Nothing here retrains model weights; all improvement is in the deterministic
pipeline, prompts and feedback data.

## Execution control (demo / live)

The day-trader execution layer can be fine-tuned per account. All settings live in
`portfolio_config.json` under `day_trader.execution` (and can be overridden by
CLI flags / env vars).

### Per-account toggles

| Key | Default | Meaning |
|---|---|---|
| `demo_enabled` | `true` | Run demo (paper) execution |
| `live_enabled` | `true` | Run live execution (also requires kill switch + ack) |
| `demo_allowed_sides` | `[]` (-> `allowed_sides`) | Sides allowed on demo (`BUY`, `SELL`) |
| `live_allowed_sides` | `[]` (-> `allowed_sides`) | Sides allowed on live |
| `demo_max_order_eur` | `0` (-> `max_order_eur`) | Per-order cap on demo |
| `demo_max_sell_eur` | `0` (-> `max_sell_eur`) | Per-sell cap on demo |
| `live_max_order_eur` | `0` (-> `max_order_eur`) | Per-order cap on live |
| `live_max_sell_eur` | `0` (-> `max_sell_eur`) | Per-sell cap on live |
| `live_buy_auto_approve` | `false` | Auto-approve live trades (buys + sells) |

### Global caps

| Key | Default | Meaning |
|---|---|---|
| `allowed_sides` | `["BUY","SELL"]` | Fallback sides for both accounts |
| `max_order_eur` | `50` | Per-order cap (both accounts) |
| `max_sell_eur` | `100` | Per-sell cap (conservative) |
| `max_daily_orders` | `2` | Daily order limit |
| `max_daily_loss` | `30` | Daily loss limit (EUR) |
| `auto_approve` | `false` | Auto-approve (demo only by default) |

### CLI overrides

```
--allow-demo-buy / --allow-demo-sell     # override demo sides this run
--allow-live-buy / --allow-live-sell     # override live sides this run
--branches both|live|demo               # run only one account
--day-trader-allow-orders               # master switch for execution
```

### Live kill switch

Live execution requires ALL of:
- `T212_LIVE_ORDER_ENABLED=1` (run.bat automated sets it by default)
- `T212_LIVE_ACK=I_UNDERSTAND_LIVE_TRADING`
- `T212_LIVE_BUY_AUTO_APPROVE=1` (auto-approve)
- canonical reconciliation **PASS** from a fresh broker snapshot
- positive free cash on the account (tickets sized from the live balance,
  fractionally, four decimals; the demo branch scales the same ticket down to
  its own balance)

`run.bat automated` sets all three switches by default, so the scheduled runs
trade live as well as demo. Set any of them to `0` before launching to disable
live trading for that run.

Sizing defaults (`day_trader.budget` / `day_trader.execution`):

| Key | Value | Meaning |
|---|---|---|
| `cash_buffer_pct` | `0` | use the whole free balance |
| `max_position_pct` | `100` | no per-position cap below cash |
| `max_loss_per_trade` | `5` | USD risked at the stop |
| `max_sell_eur` | `0` | `0` = no extra sell cap (the position is the limit) |
| `min_order_eur` | `5` | reject dust orders below this notional |

### Examples

- **Demo only, buys only:** `demo_enabled=true, live_enabled=false, demo_allowed_sides=["BUY"]`
- **Live only, conservative sells:** `demo_enabled=false, live_enabled=true, live_max_sell_eur=50`
- **Both, full access:** `demo_enabled=true, live_enabled=true` (default with kill switch on)

## Limitations

- **AI output is advisory interpretation, not advice.** It can be confidently
  wrong; the deterministic pipeline and your own judgment are the controls.
- **No guaranteed returns.** Nothing here predicts markets; every metric
  describes the past.
- **Live order execution (BUY and SELL).** Live orders with stop-loss /
  take-profit brackets are supported when `T212_LIVE_ORDER_ENABLED=1`,
  `T212_LIVE_ACK=I_UNDERSTAND_LIVE_TRADING` and `T212_LIVE_BUY_AUTO_APPROVE=1`
  are set. Live SELLs are auto-placed within the per-sell cap (100 EUR by
  default) and the daily order limit. Demo orders use the same guard and ledger.
- **Single-user, local application.** No accounts, no server, no multi-user.
- **Python 3.12 only** (developed on Windows; use `py -3.12`). pandas 3.x is
  unsupported (breaks frozen numerics); `pandas-ta` is optional and its
  numerics differ from the manual engine.
- **Free data sources.** News coverage, fundamentals and prices come from free
  feeds; gaps are reported as `null` with notes, never invented values.
- **Cloud fallbacks see ticker-level queries only** — never positions, values,
  account ids or keys. LM Studio keeps everything on your machine.
- **The Trading 212 statement CSV is a cross-check**, never truth; the API
  snapshot is broker truth at fetch time.
- **Benchmark results are machine-specific** — rerun on your hardware before
  choosing models.

## Disclaimer

- This project is an **educational and personal research tool**. It is **not
  investment advice**, not a recommendation to buy or sell anything, and not a
  tax or accounting service.
- **No guarantee of returns.** Markets involve risk, including loss of
  principal. The author and contributors are not liable for any decisions or
  losses made using this software.
- **AI-generated sections are opinions produced by language models** from the
  data given to them; they may be incomplete, outdated or simply wrong.
- **Not affiliated with Trading 212** or any broker or data provider. Broker
  credentials stay in your local secrets file and are used only against the
  official Trading 212 API, through the guarded execution layer for orders.
- Verify every number independently before acting on it, and consider a
  licensed financial advisor for decisions about your money.

## Examples

Anonymized example outputs are in `examples/github/`:
- `portfolio_snapshot.md` — broker account summary + holdings
- `portfolio_decision_brief.md` — curated deterministic brief
- `rotation_plan_*.md` — rotation plan examples (3 strategies)
- `README.md` — explanation of example outputs

Illustrative shape of the analysis — **synthetic numbers, not real portfolio
data**:

```text
AAPL   weight 12.4%   P&L +8.2%    RSI 56   trend: uptrend    stance: HOLD   (chase risk: LOW)
MSFT   weight  6.1%   P&L −3.4%    RSI 41   trend: sideways   stance: WATCH  (catalyst: EVENT_DRIVEN)
```

Every row above is deterministic output; the AI adds only the narrative around
it — and which provider/model wrote that narrative is recorded per stage in
`run_manifest.json`.

## License

MIT

---

## Sponsorship

The engine, its test suite and its documentation are built and maintained in
spare time. If the project saves you time or teaches you something, sponsoring
keeps it moving:

[![Sponsor](https://img.shields.io/badge/Sponsor-GitHub-ea4aaa?logo=github)](https://github.com/sponsors/DracieVajko)

Support contributes to:

- financial data infrastructure (API reliability, feed quality checks)
- improved calculations and portfolio analytics
- local AI integration (provider chain, load guard, model benchmarking)
- testing and documentation
- general open-source maintenance (issues, reviews, releases)

| Tier | Amount | Benefit |
|------|--------|---------|
| Supporter | $2 | supports ongoing development |
| Backer | $5 | name listed in this README's supporters list |
| Sponsor | $10 | vote in roadmap priority polls (GitHub Discussions) |
| Gold Sponsor | $25 | the above + early look at release notes |

Benefits are community and development perks only — never investment
recommendations, portfolio reviews or private financial advice. The
[`.github/FUNDING.yml`](.github/FUNDING.yml) file enables the Sponsor button
on this repository (GitHub Sponsors, approved 2026-11).

Supporters so far: *(none listed yet — your name could be first)*
