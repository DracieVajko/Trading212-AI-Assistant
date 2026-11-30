# Fáza 2 — Slice backlog (execution-ready)

Dátum: 2026-11-30
Rodičovský plán: `docs/superpowers/plans/2026-11-30-ai-invest-reference-plan.md`
Nadväzuje na Fázu 1 (`7869f98`)
Stav: **návrh na schválenie** — žiadny kód sa zatiaľ nemení.

## 0. Pravidlá

- RED → GREEN; žiadny network v testoch; žiadne broker objednávky; žiadne secrets.
- Žiadne nové dependency; `py -3.12`; jeden slice = jeden commit.
- Všetky moduly sú **advisory** — report a alert, nikdy exekúcia.

## 1. Poradie

```
Q2.1 Signal scorecard (outcomes → hit rate, excess, IC)
  │
  ├── Q2.2 Champion/challenger (registry, rovnaké okno, žiadny tuning na teste)
  │
  ├── Q2.3 Strategy health (weight drift + risk score 5 premenných)
  │
  └── Q2.4 Data health (freshness, gaps, failed tickers)
        │
        └── Q2.5 Dokumentácia + finálny review
```

## 2. Q2.1 — Signal scorecard

**Súbory:** `investment_engine/research/signal_scorecard.py`, `scripts/signal_scorecard.py`, `tests/test_signal_scorecard.py`.

**Vstupy:** `trade_signals` (score, signal_type, source) + `signal_outcomes` (horizon_days, excess_return, status) z `data/portfolio_signals.db`.

**Funkcie:**
- `compute_scorecard(signals, outcomes, horizons=(1,5,20)) -> dict`
- `render_markdown(scorecard) -> str`

**Metriky:** count, hit_rate (excess>0), mean/median excess, IC = Spearman corr(score, actual_return), groupings by `signal_type`, `source`, score bucket (kvartily).

**CLI:** `py -3.12 scripts/signal_scorecard.py [--db PATH] [--output PATH]` → `reports/signal_scorecard.md`.

**Testy:** tmp DB, deterministické dáta, chýbajúce outcomes, nula riadkov, IC na známom vzore, offline.

**Commit:** `feat: signal outcome scorecard`

## 3. Q2.2 — Champion/challenger

**Súbory:** `investment_engine/backtesting/experiments.py` (pridať `champion_challenger`), `scripts/experiments.py` (pridať `champion`), `tests/test_champion.py`.

**Pravidlo:** porovnanie len ak `start_date`/`end_date` a `experiment` sú rovnaké; inak `ok=False` s dôvodom. Nikdy nevyberať championa na testovacom okne — `run_id` s `notes` obsahujúcim `test_window` sa označí ako `oos_only` a nesmie byť champion.

**Výstup:** `{"ok", "reason", "champion", "challenger", "delta": {metric: …}}`.

**Commit:** `feat: champion versus challenger comparison`

## 4. Q2.3 — Strategy health

**Súbory:** `investment_engine/research/strategy_health.py`, `scripts/strategy_health.py`, `tests/test_strategy_health.py`.

**Funkcie:**
- `weight_drift(target: dict[str,float], current: dict[str,float], band_pct=1.0) -> list[dict]`
- `risk_score(volatility, drawdown, concentration, exposure, liquidity) -> dict` (skóre 0–100 + `green|yellow|red`)
- `evaluate(inputs: dict, thresholds: dict) -> dict` → status + `trim_suggestions`

**Prahá:** drawdown, Sharpe delta, hit-rate delta, stale data (konfigurovateľné).

**CLI:** `py -3.12 scripts/strategy_health.py [--input PATH] [--output PATH]` → `reports/strategy_health.md`. Žiadne objednávky.

**Testy:** drift math, prahy, risk score farieb, trim suggestion len pri red, žiadny broker import.

**Commit:** `feat: advisory strategy health monitor`

## 5. Q2.4 — Data health

**Súbory:** `investment_engine/research/data_health.py`, `scripts/data_health.py`, `tests/test_data_health.py`.

**Funkcie:**
- `check_symbols(symbols, db_path, as_of) -> dict` cez `price_store.freshness` a `missing_ranges`
- `render_markdown(report) -> str`

**CLI:** `py -3.12 scripts/data_health.py [--symbols ...] [--db PATH] [--output PATH]` → `reports/data_health.json` + `.md`.

**Poznámka:** samostatný advisory report; nemení `run_manifest.json` (vyhnúť sa riziku v produkčnom finalizátore).

**Commit:** `feat: local data freshness and gap report`

## 6. Q2.5 — Dokumentácia a review

- README + runbook sekcie pre scorecard/health/data health.
- Checklist Fáza 2 v hlavnom pláne vyplniť.
- Finálny whole-branch review + fix pass.

## 7. Čo NIE je vo Fáze 2

- Žiadny rebalance, žiadne objednávky, žiadne zmeny v execution/guard/ledger.
- Žiadne ML modely, žiadne nové dependency, žiadne schedulery.

## 8. Akceptácia

- `pytest tests/` zelené, `verify_environment.py` exit 0.
- Všetky nové CLI exit 0 na fixture/tmp DB.
- Scheduled run exit 0.
- Push na `origin/main`.
