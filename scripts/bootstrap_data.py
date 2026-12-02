"""Bootstrap empty local databases for a fresh clone (no training data).

Creates data/portfolio_signals.db, data/market_data.db and data/research.db
with empty tables, then explains the next steps. Never downloads data.
"""

from __future__ import annotations

import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
if str(ROOT) not in sys.path:
    sys.path.insert(0, str(ROOT))

from investment_engine import storage  # noqa: E402
from investment_engine.backtesting import experiments  # noqa: E402
from investment_engine.research import price_store  # noqa: E402


def main() -> int:
    signals = ROOT / "data" / "portfolio_signals.db"
    prices = ROOT / "data" / "market_data.db"
    research = ROOT / "data" / "research.db"
    storage._connect(signals).close()
    price_store._connect(prices).close()
    experiments.init_db(research)
    print("bootstrap: empty databases ready")
    print(f"  {signals.relative_to(ROOT)}")
    print(f"  {prices.relative_to(ROOT)}")
    print(f"  {research.relative_to(ROOT)}")
    print("")
    print("Next steps:")
    print("  1. py -3.12 scripts/backfill_prices.py --symbols AAPL MSFT --start 2024-01-01")
    print("  2. run the assistant (each run records new signals/outcomes)")
    print("  3. py -3.12 scripts/score_signals.py")
    print("  4. py -3.12 scripts/signal_scorecard.py")
    print("")
    print("Training data grows with every run. A purchased training pack can be")
    print("imported with: py -3.12 scripts/import_training_pack.py --pack <file>.zip")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
