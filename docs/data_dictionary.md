# Local data dictionary

All databases are local and gitignored. No credentials or account identifiers
are stored. Values are research/trading records only.

## `data/market_data.db` — local OHLCV bars

Writer: `investment_engine/research/price_store.py`
Readers: `price_store.get_bars`, `scripts/score_signals.py`, future backtests.

### `bars`
| Column | Type | Meaning |
|---|---|---|
| symbol | TEXT (PK part) | Uppercase ticker |
| date | TEXT (PK part) | `YYYY-MM-DD` |
| open/high/low/close/volume | REAL | Raw daily OHLCV; unadjusted |
| adjusted | INTEGER | 1 = adjusted close used; 0 = raw (currently 0 for all) |
| source | TEXT | Source label, e.g. `yfinance` |
| fetched_at | TEXT | UTC ISO timestamp of first insert |

Retention: append-only; conflicts refresh prices but keep the original
`fetched_at`. Backfill is manual via `scripts/backfill_prices.py`.

## `data/portfolio_signals.db` — signal and outcome records

Writer: `investment_engine/storage.py`, `investment_engine/signals/signal_recorder.py`
Reader: `scripts/score_signals.py`, future scorecards.

### `trade_signals`
| Column | Type | Meaning |
|---|---|---|
| id | INTEGER PK | Signal identity |
| run_id | TEXT | Producing run |
| ticker | TEXT | Symbol |
| signal_type | TEXT | Signal family |
| score / confidence | REAL / INTEGER | Signal strength |
| source | TEXT | Producing module |
| timestamp | TEXT | Signal time |
| metadata_json | TEXT | Extra context |

### `signal_outcomes`
| Column | Type | Meaning |
|---|---|---|
| id | INTEGER PK | Outcome identity |
| signal_id | INTEGER FK | `trade_signals.id` |
| horizon_days | INTEGER | 1, 5, 20 business days |
| actual_return / benchmark_return / excess_return | REAL | Forward returns; excess = actual − benchmark |
| evaluated_at / computed_at | TEXT | Evaluation and write timestamps |
| status | TEXT | `ok`, `missing_data`, `missing_benchmark` |

Constraint: `UNIQUE(signal_id, horizon_days)` — idempotent scoring.

### Other tables
- `portfolio_snapshots`: run equity/cash/positions snapshot.
- `sentiment_logs`, `investor_events`: research context.

## `history/history.db` — permanent trades and decisions

Writer: `investment_engine/history.py`
Readers: `scripts/score_decisions.py`, `scripts/decision_log.py`.

### `trades`
Append-only order records (demo and live), one row per executed order.

### `decisions`
Append-only verdicts (stance, confidence, reasoning), scored once by
`scripts/score_decisions.py`; results land in `history/decision_outcomes.jsonl`.

## `data/research.db` — experiment registry (Fáza 1)

Writer: `investment_engine/backtesting/experiments.py`, `scripts/experiments.py`
Readers: `scripts/experiments.py list|compare|best`.

### `experiments`
| Column | Type | Meaning |
|---|---|---|
| name | TEXT PK | Strategy/experiment name |
| description | TEXT | Optional note |

### `runs`
| Column | Type | Meaning |
|---|---|---|
| run_id | TEXT PK | Deterministic 12-char hash or supplied id |
| created_at / git_commit | TEXT | Provenance |
| experiment / config_hash / data_hash | TEXT | Identity and inputs |
| start_date / end_date | TEXT | Backtest window |
| metrics_json / params_json | TEXT | JSON metrics and params |
| artifact_dir / notes | TEXT | Output location and notes |

Retention: local, gitignored. Runs are never overwritten (duplicate id skipped).

## Retention and safety

- Reports may be deleted; trades, scores, decisions and prices are permanent.
- Never commit these DB files; never put secrets or private paths in them.
- Schema changes must be additive (`ALTER TABLE`), with a guarded migration.
