# QuantScience operator workshop — notes (2026-11-12)

Source: 151-minute live workshop "How to become an algorithmic trading operator"
by Matt Dancher and Jason Strimple (QuantScience). Long middle section is a live
demo of their production trading stack; the rest is a sales pitch for their paid
program. Facts below are what was demonstrated or claimed on the call.

## Demonstrated stack

| Layer | What they showed |
|---|---|
| Orchestration | Prefect; one entrypoint (`uv run python momentum`) runs the whole chain |
| Data | Financial Modeling Prep API (prices + fundamentals), Parquet cache, local data lake in DuckDB, Polars |
| Bundling | Zipline Reloaded bundle built from the data lake (was a 1-hour script, rebuilt to ~30 s) |
| Backtesting | Zipline Reloaded (event-based) wrapped by their own `QS Research`; one-line config-driven backtest |
| Experiment tracking | MLflow: 50 parameters, 78 metrics, HTML tear sheets (Sharpe, drawdown, IC, t-stat) |
| Execution | Their own SDK `Omega` over the Interactive Brokers socket API; local SQL database of executions |
| Broker | Interactive Brokers (smart order routing, lowest total cost in their view) |

## End-to-end workflow (their six steps)

1. Download prices, 2. download fundamentals, 3. build the data lake,
4. bundle for the backtester, 5. backtest (~13 min), 6. execute trades (~5 min).

The backtest is the order generator: it outputs target positions, the execution
engine compares them with current positions and sends only the deltas.

## Ideas worth keeping

- **Backtest as order generator + delta execution.** Reconcile target vs current
  positions; the backtest decides *what*, the executor only moves the difference.
- **Test the whole pipeline as one unit**, not just the algorithm: data,
  preprocessing/universe, algorithm, position sizing, portfolio construction.
- **Asymmetric information beats chart patterns.** They argue fundamental data
  is the edge most retail traders don't have (not insider trading, just more and
  better organised data).
- **Quantify alpha on factors**: information coefficient (IC), t-statistic of the
  spread, and returns by forward horizon; a positive spread between top and
  bottom quantile is what the strategy earns.
- **Track experiments to separate model change from data change** (is alpha
  eroding, is the strategy dying?).
- **Paper trade first, scale in slowly.** They keep risk limits in the operator
  loop ("strategy watcher") instead of manual trading.

## Marketing / pitch parts

- "$60,000 value" stack, launch price $3,999 (from $4,999), 25-seat cohort,
  testimonial win screenshots. Treat claims (returns, student results, seat
  scarcity) as unverified sales material.

## In this repo

- Already covered: target-position rebalance with guards and advisory/live
  gating (`investment_engine/portfolio/rebalance.py`,
  `scripts/rebalance.py`); experiment tracking (`investment_engine/backtesting/experiments.py`);
  IC in the signal scorecard (`investment_engine/research/signal_scorecard.py`).
- Adopted from this workshop: t-statistic of mean excess return and the
  top-minus-bottom score-bucket spread in the signal scorecard.
- Not adopted: their commercial stack (Prefect, DuckDB lake, MLflow, Omega) —
  our equivalents are local and dependency-light.
