"""Advisory ML baseline scaffold (pure numpy, no training on real data).

Logistic regression + walk-forward validation. Advisory only: never places
orders, never imports a broker or secrets. Disabled by default at the CLI.
"""

from __future__ import annotations

import math
from typing import Any

import numpy as np


def _sigmoid(values: np.ndarray) -> np.ndarray:
    return 1.0 / (1.0 + np.exp(-np.clip(values, -30.0, 30.0)))


def fit_logistic(
    X: list[list[float]] | np.ndarray,
    y: list[float] | np.ndarray,
    lr: float = 0.1,
    epochs: int = 100,
) -> dict[str, Any]:
    """Fit a tiny logistic regression with gradient descent (pure numpy)."""
    matrix = np.asarray(X, dtype=float)
    labels = np.asarray(y, dtype=float).reshape(-1)
    if matrix.ndim == 1:
        matrix = matrix.reshape(-1, 1)
    n_samples, n_features = matrix.shape
    weights = np.zeros(n_features, dtype=float)
    bias = 0.0
    for _ in range(max(1, int(epochs))):
        logits = matrix @ weights + bias
        probs = _sigmoid(logits)
        error = probs - labels
        weights -= lr * (matrix.T @ error) / max(n_samples, 1)
        bias -= lr * float(error.mean()) if n_samples else 0.0
    return {"weights": weights.tolist(), "bias": float(bias)}


def predict_proba(
    weights: list[float] | np.ndarray,
    bias: float,
    X: list[list[float]] | np.ndarray,
) -> list[float]:
    matrix = np.asarray(X, dtype=float)
    if matrix.ndim == 1:
        matrix = matrix.reshape(-1, 1)
    logits = matrix @ np.asarray(weights, dtype=float) + float(bias)
    return [float(p) for p in _sigmoid(logits)]


def walk_forward(
    features: list[list[float]] | np.ndarray,
    labels: list[float] | np.ndarray,
    train_size: int,
    test_size: int,
) -> list[dict[str, Any]]:
    """Walk-forward: train on [i, i+train_size), test on the next test_size."""
    features = list(features)
    labels = list(labels)
    total = len(features)
    step = max(1, test_size)
    results: list[dict[str, Any]] = []
    start = 0
    while start + train_size + test_size <= total:
        train_end = start + train_size
        test_end = train_end + test_size
        model = fit_logistic(features[start:train_end], labels[start:train_end])
        probs = predict_proba(model["weights"], model["bias"], features[train_end:test_end])
        preds = [1.0 if p >= 0.5 else 0.0 for p in probs]
        actual = [float(v) for v in labels[train_end:test_end]]
        correct = sum(1 for p, a in zip(preds, actual) if p == a)
        accuracy = correct / max(len(actual), 1)
        results.append(
            {
                "train_start": start,
                "train_end": train_end - 1,
                "test_start": train_end,
                "test_end": test_end - 1,
                "metrics": {"accuracy": accuracy, "count": len(actual)},
            }
        )
        start += step
    return results


def render_markdown(results: list[dict[str, Any]]) -> str:
    lines = ["# ML baseline (advisory)", ""]
    if not results:
        lines.append("No walk-forward folds.")
    else:
        lines.append("| Fold | Train | Test | accuracy |")
        lines.append("|---|---|---|---|")
        for index, item in enumerate(results):
            lines.append(
                f"| {index + 1} | {item['train_start']}-{item['train_end']} | "
                f"{item['test_start']}-{item['test_end']} | "
                f"{item['metrics'].get('accuracy', 0.0):.2f} |"
            )
    lines.extend(["", "_Advisory research only — not executed. Not trained on live data._"])
    return "\n".join(lines)
