# Runbook

Requires Python 3.12 (`py -3.12`) and `api.env` (copied from `api.env.example`).

1. Install: `py -3.12 -m pip install -r requirements.txt`
   - Playwright browser (once per machine, for the automatic research sweep):
     `py -3.12 -m playwright install chromium`. Without it the sweep degrades
     gracefully (Yahoo/RSS data only) — the verifier reports the pip package,
     not the browser.
2. Verify (offline): `py -3.12 scripts/verify_environment.py`
   plus `py -3.12 scripts/verify_indicators.py` (compare the printed
   `snapshot_sha256` across PCs — must match).
3. Smoke: `py -3.12 scripts/verify_environment.py --smoke`
4. Full run: `py -3.12 portfolio_ai_assistant.py --config portfolio_config.json --investment-engine --generate-full-report`
   (or double-click `run_full_report.bat`). Needs live T212 + market network;
   without local LLMs all stages fall back to deterministic output (LM Studio
   is disabled by default: `LMSTUDIO_ENABLED=1` to enable).
5. Read `reports/current/portfolio_intelligence_brief.md` first (≤60 lines),
   then `portfolio_decision_brief.md`, `t212_portfolio_snapshot.md`.
6. Machine readers: `reports/current/portfolio_analysis.json` (+ `run_manifest.json`
   for sha256, recon, providers-per-stage, indicator engine, skill/policy versions).
7. Full evidence: `reports/ai_context/research_corpus_<run_id>.md`.
8. Debug: `reports/debug/<run_id>/` (raw dump, recon diagnostics, run log).
9. Manual T212 CLI: `py -3.12 tools/t212_cli.py --health --config api.env`
   (also `--analyze`, `--export <path>`). Read-only.
10. Cleanup old artifacts: `cleanup.bat` (respects 30-day retention; never touches sources).
11. Advisory backtest research: run one strategy, log the run, render a tear sheet:
    ```cmd
    py -3.12 scripts/backtest.py run --config experimental/backtest/config/tech_pie_pullback_v1.json --data tests/backtest/fixtures/sample_ohlcv.csv --fx experimental/backtest/config/fx_rates.json --output reports/backtest/smoke
    py -3.12 scripts/experiments.py log --run-json reports/backtest/smoke/run_<hash>.json
    py -3.12 scripts/backtest.py report --run-json reports/backtest/smoke/run_<hash>.json
    ```
12. Decision quality (advisory, offline):
    ```cmd
    py -3.12 scripts/signal_scorecard.py --db data/portfolio_signals.db --output reports/signal_scorecard.md
    py -3.12 scripts/strategy_health.py --input reports/strategy_health_input.json --output reports/strategy_health.md
    py -3.12 scripts/data_health.py --symbols AAPL MSFT --db data/market_data.db --output reports/data_health
    ```
13. Target-position rebalance (advisory by default; demo only with `T212_REBALANCE_DEMO=1`):
    ```cmd
    py -3.12 scripts/rebalance.py --target target_weights.json --positions positions.json --prices prices.json --cash 1000 --equity 2000 --output reports/rebalance.md
    ```
14. ML baseline (disabled by default; needs `ML_BASELINE_ENABLED=1`):
    ```cmd
    set ML_BASELINE_ENABLED=1
    py -3.12 scripts/ml_baseline.py --features features.csv --labels labels.csv --output reports/ml_baseline.md
    ```
    Backtest results are advisory research only — they never reach the broker.

Exit codes: `0` ok · `1` report/LLM-stage failure · `2` config/flag error.
`scripts/verify_environment.py`: `0` ok · `1` missing core · `2` secrets exposed.
