"""CLI for the advisory ML baseline (disabled by default)."""

from __future__ import annotations

import argparse
import json
import os
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
if str(ROOT) not in sys.path:
    sys.path.insert(0, str(ROOT))

from investment_engine.research import ml_baseline  # noqa: E402


def _run(features: str, labels: str, output: str) -> int:
    import csv

    def _read(path: str) -> list[list[float]]:
        with open(path, newline="", encoding="utf-8") as handle:
            return [[float(value) for value in row] for row in csv.reader(handle) if row]

    X = _read(features)
    y = [float(row[0]) for row in _read(labels)]
    model = ml_baseline.fit_logistic(X, y)
    results = ml_baseline.walk_forward(X, y, train_size=max(2, len(X) // 2), test_size=max(1, len(X) // 4))
    out = Path(output)
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text(ml_baseline.render_markdown(results), encoding="utf-8")
    print(f"ml_baseline: trained on {len(X)} rows → {out}")
    return 0


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--features", required=True)
    parser.add_argument("--labels", required=True)
    parser.add_argument("--output", default=str(ROOT / "reports" / "ml_baseline.md"))
    args = parser.parse_args(argv)

    if os.getenv("ML_BASELINE_ENABLED", "0").strip() != "1":
        print("ml baseline disabled: set ML_BASELINE_ENABLED=1")
        return 1
    return _run(args.features, args.labels, args.output)


if __name__ == "__main__":
    raise SystemExit(main())
