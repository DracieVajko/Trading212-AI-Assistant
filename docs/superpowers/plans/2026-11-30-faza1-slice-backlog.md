# Fáza 1 — Slice backlog (execution-ready)

Dátum: 2026-11-30
Rodičovský plán: `docs/superpowers/plans/2026-11-30-ai-invest-reference-plan.md`
Nadväzuje na: Fázu 0 (`60fa34a`), desloppify fixy (`3134dea`)
Stav: **návrh na schválenie** — žiadny kód sa zatiaľ nemení.

## 0. Pravidlá

- RED → GREEN; žiadny network v testoch; žiadne broker objednávky; žiadne secrets.
- Žiadne nové dependency (pandas + numpy + stdlib).
- `py -3.12`; jeden slice = jeden commit; checklist sa vyplňuje priebežne.
- Všetky backtest moduly sú **advisory research** — žiadny broker import, žiadna exekúcia.

## 1. Poradie

```
P1.1 Povýšiť sandbox kód do investment_engine/backtesting (ponechať staré kópie)
  │
  ├── P1.2 Presunúť 56 testov do tests/backtest/, odstrániť duplicity
  │
  ├── P1.3 CLI scripts/backtest.py (run|walkforward|compare)
  │
  ├── P1.4 Experiment registry data/research.db + scripts/experiments.py
  │
  └── P1.5 Tear sheet (Markdown + HTML)
        │
        └── P1.6 Dokumentácia + finálny review
```

## 2. P1.1 — Povýšenie sandbox kódu

**Súbory:**
- NOVÉ (kopie): `investment_engine/backtesting/{engine,costs,metrics,walkforward,validate,compare,benchmarks,indicators,io}.py`
- NOVÉ: `investment_engine/backtesting/strategy/{__init__,base,tech_pie_pullback_v1}.py`
- UPRAVIŤ: `investment_engine/backtesting/__init__.py`
- PRESUNÚŤ: `investment_engine/backtesting/backtest_engine.py` → `docs/archive/backtesting/backtest_engine.py`

**Pravidlá:**
- V nových moduloch nahradiť `experimental.backtest.` → `investment_engine.backtesting.`.
- Defaultné config cesty ponechať (`experimental/backtest/config/...`) — configs zostávajú v experimental.
- Staré `experimental/backtest/*.py` **ponechať** v tomto slice (P1.2 ich odstráni).
- `__init__.py` exportuje sandbox API: `BacktestEngine`, `BacktestConfig` (z costs), `Metrics`, `compute_metrics`, `run_walkforward`, `run_comparison`, `validate_dataframe`.
- Žiadne exporty z archivovaného vectorbt engine.

**Testy (RED first):**
- `tests/test_backtest_promotion.py`: import všetkých nových modulov; `BacktestEngine` je sandbox trieda (nie vectorbt); `experimental/backtest` wrapper stále importovateľný.
- Expected RED: ImportError; GREEN: `4 passed`.
- `py -3.12 -m pytest experimental/tests -q` → `56 passed` (staré kópie ešte funcions).
- Full suite → `1227 passed, 2 skipped`.

**Commit:** `refactor: promote experimental backtest engine into investment_engine`

## 3. P1.2 — Presun testov do hlavného suite

**Súbory:**
- PRESUNÚŤ 9 testov z `experimental/tests/` → `tests/backtest/`; pridať `tests/backtest/__init__.py`.
- PRESUNÚŤ fixture → `tests/backtest/fixtures/sample_ohlcv.csv`.
- UPRAVIŤ importy na `investment_engine.backtesting`.
- UPRAVIŤ default v `compare.py`: `tests/backtest/fixtures/sample_ohlcv.csv`.
- ODSTRÁNIŤ duplicitné `.py` v `experimental/backtest/` (ponechať `config/` a tenký `__init__.py` re-export).
- UPRAVIŤ `experimental/README.md`.

**Testy:**
- `py -3.12 -m pytest tests/backtest -q` → `56 passed`.
- Full suite → `1279 passed, 2 skipped`.

**Commit:** `test: move sandbox backtest suite into main test tree`

## 4. P1.3 — CLI `scripts/backtest.py`

**Príkazy:**
```
py -3.12 scripts/backtest.py run --config PATH --data PATH [--fx PATH] [--output DIR]
py -3.12 scripts/backtest.py walkforward --config PATH
py -3.12 scripts/backtest.py compare --config PATH
```

**Pravidlá:**
- `run`: `df, meta = io.load_ohlcv(data, fx)`; `engine.run_and_write(df, meta, output_dir)`.
- `walkforward`: `investment_engine.backtesting.walkforward.run_walkforward(config)`.
- `compare`: `investment_engine.backtesting.compare.run_comparison(config)`.
- Všetky výstupy do `reports/backtest/` (gitignored via `reports/`).
- Žiadny network okrem explicitného CSV vstupu; žiadny broker.

**Testy (RED first):**
- `tests/test_backtest_cli.py`: `test_run_dispatch`, `test_walkforward_dispatch`, `test_compare_dispatch`, `test_missing_config`, `test_offline`.
- Mockujú sa funkcie v moduloch, nie CLI interakcia.
- Smoke: `py -3.12 scripts/backtest.py run --config experimental/backtest/config/tech_pie_pullback_v1.json --data tests/backtest/fixtures/sample_ohlcv.csv --fx experimental/backtest/config/fx_rates.json --output reports/backtest/smoke`.

**Commit:** `feat: backtest CLI with run, walkforward and compare`

## 5. P1.4 — Experiment registry

**Súbory:**
- NOVÝ: `investment_engine/backtesting/experiments.py` (schéma + zápis)
- NOVÝ: `scripts/experiments.py`
- NOVÝ: `tests/test_experiments.py`

**Schéma `data/research.db`:**
```sql
CREATE TABLE experiments (name TEXT PRIMARY KEY, description TEXT);
CREATE TABLE runs (
  run_id TEXT PRIMARY KEY, created_at TEXT NOT NULL, git_commit TEXT,
  experiment TEXT NOT NULL, config_hash TEXT NOT NULL, data_hash TEXT NOT NULL,
  start_date TEXT, end_date TEXT, metrics_json TEXT NOT NULL,
  params_json TEXT NOT NULL, artifact_dir TEXT, notes TEXT
);
```

**API:**
- `init_db(db_path)`, `log_run(run_json, db_path) -> str`, `list_runs(experiment, db_path)`, `compare_runs(run_id_a, run_id_b, db_path)`, `best_run(experiment, metric, db_path)`.
- `run_id` deterministický z `strategy + config_hash + data_hash + git_commit` (SHA-256, 12 znakov).
- Duplicitný run_id → preskočiť, neprepísať.

**CLI:** `py -3.12 scripts/experiments.py log|list|compare|best`.

**Testy:** tmp DB, duplicate run, zlé JSON, žiadne secrets, offline.

**Commit:** `feat: SQLite experiment registry for backtest runs`

## 6. P1.5 — Tear sheet

**Súbory:**
- NOVÝ: `investment_engine/backtesting/tear_sheet.py`
- NOVÝ: `tests/test_tear_sheet.py`
- UPRAVIŤ: `scripts/backtest.py` (pridať `report --run-json PATH`)

**API:**
- `render_markdown(result: dict) -> str`
- `render_html(result: dict) -> str`
- Vstup: výstup z `compare.run_comparison` alebo `run_and_write` (metrics + equity curve).
- Obsah: CAGR, Sharpe, Sortino, Calmar, max DD, win rate, turnover, costs, trades, benchmark comparison.
- Žiadne nové dependency; HTML je jednoduchý `<pre>` + tabuľka.

**Testy:** fixture result, prítomnosť kľúčových metrík, prázdny result, HTML escaping.

**Commit:** `feat: backtest tear sheet generator`

## 7. P1.6 — Dokumentácia a finále

- README: sekcia „Backtest research CLI“.
- `docs/runbook.md`: postup run → registry → tear sheet.
- `docs/data_dictionary.md`: pridať `research.db`.
- Checklist v `2026-11-30-ai-invest-reference-plan.md` (Fáza 1) vyplniť.
- Finálny whole-branch review + prípadný fix pass.

## 8. Čo NIE je vo Fáze 1

- Žiadne nové schedulery; žiadne zmeny v `day_trader`/execution/guard/ledger.
- Žiadne rebalance, žiadne objednávky, žiadne nové závislosti.
- Žiadny ML/RL kód.

## 9. Akceptácia fázy

- `pytest tests/` ≥ 1279 passed, 0 failures.
- `pytest experimental/tests` → 56 passed (kým existuje) alebo presunuté do `tests/`.
- `verify_environment.py` exit 0.
- Backtest CLI smoke exit 0.
- Scheduled run exit 0 (s live vypnutým).
- Main pushnutý.
