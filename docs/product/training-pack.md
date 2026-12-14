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
py -3.12 scripts/import_training_pack.py --pack pack_a.zip pack_b.zip   # merge several sources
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
`SPONSORS_PAT` repository secret and the tier threshold in the workflow. The
workflow keeps a `managed-collaborators.json` whitelist: it adds new sponsors
and revokes only users it previously managed, so manually added collaborators
are never touched. Alternatively, mark the repository as sponsors-only in
GitHub repository settings (Sponsorships) — that native option requires an
organization-owned repository.

`SPONSORS_PAT` must be a **classic** personal access token with all three
scopes: `repo` (checkout, push, collaborator add/remove), `user`
(`sponsorshipsAsMaintainer`) and `read:org`. Do not use a fine-grained token:
the sponsors query is account-level GraphQL and fine-grained tokens cannot
read it. Without `read:org` the query fails on
`sponsorEntity { ... on User { login } }` with "The 'login' field requires one
of the following scopes: ['read:org']" — that is resolving *other* users'
logins, not your own, so `repo` and `user` alone are not enough.

Note on verification: until the first paying sponsor exists, only the query,
authentication and checkout paths have run in CI. The grant (`PUT`), revoke
(`DELETE`) and whitelist-commit branches stay unexercised, so the first real
sponsor is also the first real test of them.

Offline harness (no token needed):

```bash
bash .github/scripts/test-sync-sponsors.sh
```

It uses a fake `gh` and a temporary git repository to exercise grant, revoke,
whitelist persistence, protection of manually added collaborators, and the
fail-closed paths: a missing `read:org` scope, a malformed sponsor response, a
GraphQL error or a malformed whitelist abort without changing any collaborator.
It verifies branching logic, not the live API contract — the first real sponsor
still exercises `PUT`/`DELETE` against GitHub.

## Customer: optional license file

```cmd
py -3.12 scripts/import_training_pack.py --pack training_pack_2026-12-02.zip --license license.json
```

`license.json` is informational (`customer`, `expires`, `packs`); the real gate
is private-repository access.

## Two-way loop: customer data improves the shared pack (opt-in)

Customers can contribute their **new anonymized rows** back. The owner merges
them into the collection; the next weekly pack includes them for everyone.

Customer side:

```cmd
py -3.12 scripts/contribute_training_pack.py --consent --out contributions
```

This writes `contributions/contribution_<id>_<date>.zip` with only rows newer
than the last contribution (watermark in `data/contribution_state.json`).
A random contributor id is used; no email, account ID or positions.

Owner side:

```cmd
py -3.12 scripts/merge_contributions.py --path contributions --dry-run
py -3.12 scripts/merge_contributions.py --path contributions
```

The merge validates consent, schema and checksums, rejects forbidden tokens,
dedupes by row key and records each contribution id (idempotent).

### Upload channel

There is no server in this project, so pick one:

1. **Manual**: customer sends the zip (email/cloud); owner saves it to
   `contributions/` and runs the merge.
2. **Form with file upload** (Tally / Google Forms): the app opens the form;
   owner downloads the zips and merges.
3. **Small serverless endpoint** (Cloudflare Worker + R2): the app POSTs the
   zip with a per-customer token; the owner pulls and merges. Requires
   infrastructure and a privacy notice.

### Incentive and safety

- Contributors get e.g. +1 month of updates per accepted contribution
  (track `contributor_id` in `data/training_pack.db` → `contributions`).
- Only sanitized rows; consent is explicit; checksums and schema validated.
- Outlier/poisoning risk: owner reviews `--dry-run` before merging; rows are
  deduped and capped per contribution. Never merge unreviewed data into the
  paid pack.

## “Every run is training”

Each run appends new outcomes and the scorecard improves. The LLM weights are
**never fine-tuned**; the improvement is the deterministic feedback dataset and
the context built from it. This must be stated honestly in any sales copy.
