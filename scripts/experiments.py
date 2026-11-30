"""CLI for the local backtest experiment registry (advisory research only)."""

from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
if str(ROOT) not in sys.path:
    sys.path.insert(0, str(ROOT))

from investment_engine.backtesting import experiments  # noqa: E402


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--db", default=None)
    sub = parser.add_subparsers(dest="command", required=True)

    log = sub.add_parser("log", help="Log a run from a JSON result file.")
    log.add_argument("--run-json", required=True)

    sub.add_parser("list", help="List runs.")

    cmp = sub.add_parser("compare", help="Compare two runs.")
    cmp.add_argument("run_ids", nargs=2)

    champ = sub.add_parser("champion", help="Compare champion with challenger on the same window.")
    champ.add_argument("run_ids", nargs=2)
    champ.add_argument("--experiment", default=None)

    best = sub.add_parser("best", help="Show the best run by metric.")
    best.add_argument("--metric", default="sharpe_ratio")
    best.add_argument("--experiment", default=None)

    # --db is accepted both before and after the subcommand.
    for action in parser._actions:
        if action.dest == "command" and hasattr(action, "choices"):
            for child in action.choices.values():
                child.add_argument("--db", default=None)
    args = parser.parse_args(argv)
    db = args.db or str(experiments.DEFAULT_DB_PATH)

    if args.command == "log":
        result = json.loads(Path(args.run_json).read_text(encoding="utf-8"))
        run_id = experiments.log_run(result, db)
        if run_id is None:
            print("already logged: skipped")
        else:
            print(f"logged: {run_id}")
        return 0

    if args.command == "list":
        for row in experiments.list_runs(args.experiment if hasattr(args, "experiment") else None, db):
            print(f"{row['run_id']}  {row['experiment']}  {row['created_at']}")
        return 0

    if args.command == "compare":
        for run_id, row in experiments.compare_runs(args.run_ids[0], args.run_ids[1], db).items():
            print(f"{run_id}: {json.dumps(row['metrics'], sort_keys=True)}")
        return 0

    if args.command == "champion":
        result = experiments.champion_challenger(
            getattr(args, "experiment", None), args.run_ids[0], args.run_ids[1], db
        )
        print(json.dumps(result, sort_keys=True, default=str))
        return 0

    row = experiments.best_run(args.experiment, args.metric, db)
    if row is None:
        print("no runs")
    else:
        print(f"best: {row['run_id']} {args.metric}={row['metrics'][args.metric]}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
