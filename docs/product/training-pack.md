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

## Author: export and publish a pack

```cmd
py -3.12 scripts/export_training_pack.py --out training_pack/v2026-12-02
py -3.12 scripts/publish_training_pack.py --pack training_pack/training_pack_2026-12-02.zip --repo ../portfolio-training-pack --version 2026-12-02 --yes
```

The private repo stores `packs/` and `latest.json`. Customers receive read
access only while their license is active; revoking repository access revokes
the license.

Weekly cadence (recommended — no need to publish after every run):

```cmd
publish_pack_weekly.bat
```

The script exports the current data, publishes the zip to the private repo and
pushes. Schedule it once a week (e.g. Sunday evening).

GitHub Sponsors integration: the private repo contains
`.github/workflows/sync-sponsors.yml`, which adds active sponsors at or above
the configured tier as read-only collaborators once a week. Set the
`SPONSORS_PAT` repository secret (a PAT with `repo` scope) and the tier
threshold in the workflow. Access is add-only; revoke manually when a
sponsorship ends. Alternatively, mark the repository as sponsors-only in
GitHub repository settings (Sponsorships).

## Customer: optional license file

```cmd
py -3.12 scripts/import_training_pack.py --pack training_pack_2026-12-02.zip --license license.json
```

`license.json` is informational (`customer`, `expires`, `packs`); the real gate
is private-repository access.

## “Every run is training”

Each run appends new outcomes and the scorecard improves. The LLM weights are
**never fine-tuned**; the improvement is the deterministic feedback dataset and
the context built from it. This must be stated honestly in any sales copy.
