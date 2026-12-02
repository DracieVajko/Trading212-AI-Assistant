# Training pack — usage

The engine ships with **empty, gitignored training data**. You can build it
yourself over time, or import a purchased pack.

## Free: build your own

```cmd
py -3.12 scripts/bootstrap_data.py
py -3.12 scripts/backfill_prices.py --symbols AAPL MSFT --start 2024-01-01
py -3.12 scripts/score_signals.py
py -3.12 scripts/signal_scorecard.py
```

Every run records new signals and outcomes; the dataset grows with use.

## Pro: import a training pack

```cmd
py -3.12 scripts/import_training_pack.py --pack training_pack_2026-12-02.zip
py -3.12 scripts/signal_scorecard.py
```

The pack is merged into `data/training_pack.db` (gitignored). Import is
idempotent: re-importing the same pack adds nothing.

## What the pack contains

- `signal_outcomes.jsonl` — anonymized signal → forward return rows.
- `trade_scores.jsonl` — closed-trade scores (no account IDs).
- `decision_outcomes.jsonl` — decision → later price action.
- `strategy_runs.jsonl` — strategy configs and metrics.
- `scorecard.json` — aggregate hit rate / excess by horizon.
- `manifest.json` — pack/schema version, engine minimum, checksums, license.

It never contains account IDs, positions, cash, absolute paths, API keys or
secrets. Export refuses a pack that contains a forbidden token.

## Author: export a pack

```cmd
py -3.12 scripts/export_training_pack.py --out training_pack/v2026-12-02
```

Publish the resulting zip to a private repository. Customers receive access
only while their license is active.

## “Every run is training”

Each run appends new outcomes and the scorecard improves. The LLM weights are
**never fine-tuned**; the improvement is the deterministic feedback dataset and
the context built from it. This must be stated honestly in any sales copy.
