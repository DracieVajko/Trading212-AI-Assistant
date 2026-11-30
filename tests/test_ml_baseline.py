"""Tests for the pure-numpy ML baseline scaffold (offline, no sklearn)."""

from __future__ import annotations

import numpy as np

from investment_engine.research import ml_baseline


def test_fit_logistic_separates_linearly() -> None:
    X = [[0.0], [1.0], [2.0], [3.0]]
    y = [0.0, 0.0, 1.0, 1.0]
    model = ml_baseline.fit_logistic(X, y, lr=0.5, epochs=500)
    assert "weights" in model and "bias" in model
    probs = ml_baseline.predict_proba(model["weights"], model["bias"], [[0.0], [3.0]])
    assert probs[0] < 0.5 < probs[1]


def test_predict_proba_range() -> None:
    probs = ml_baseline.predict_proba([1.0], 0.0, [[-10.0], [0.0], [10.0]])
    assert all(0.0 <= p <= 1.0 for p in probs)
    assert probs[0] < probs[1] < probs[2]


def test_walk_forward_windows() -> None:
    features = [[float(i)] for i in range(20)]
    labels = [0.0 if i < 10 else 1.0 for i in range(20)]
    results = ml_baseline.walk_forward(features, labels, train_size=8, test_size=4)
    assert len(results) >= 1
    for item in results:
        assert set(item).issuperset({"train_start", "train_end", "test_start", "test_end", "metrics"})
        assert item["train_end"] < item["test_start"]


def test_render_markdown() -> None:
    results = [{"train_start": 0, "train_end": 7, "test_start": 8, "test_end": 11,
                "metrics": {"accuracy": 0.75}}]
    text = ml_baseline.render_markdown(results)
    assert "accuracy" in text
    assert "0.75" in text


def test_no_network_or_broker_import() -> None:
    import inspect

    src = inspect.getsource(ml_baseline)
    imports = [line for line in src.splitlines() if line.strip().startswith(("import ", "from "))]
    joined = "\n".join(imports)
    for forbidden in ("yfinance", "requests", "broker", "order_ledger", "t212_orders", "secrets"):
        assert forbidden not in joined
