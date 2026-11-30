"""Advisory strategy health monitor.

Read-only: reports drift and risk scores, never places orders.
"""

from __future__ import annotations

from typing import Any


def _clamp(value: float, low: float = 0.0, high: float = 100.0) -> float:
    return max(low, min(high, float(value)))


def weight_drift(
    target: dict[str, float],
    current: dict[str, float],
    band_pct: float = 1.0,
) -> list[dict[str, Any]]:
    """Return symbols whose weight differs from target by more than band_pct."""
    drifts: list[dict[str, Any]] = []
    symbols = sorted(set(target) | set(current))
    for symbol in symbols:
        tgt = float(target.get(symbol, 0.0))
        cur = float(current.get(symbol, 0.0))
        delta_pct = (cur - tgt) * 100.0
        if abs(delta_pct) > band_pct:
            drifts.append(
                {
                    "symbol": symbol,
                    "target": tgt,
                    "current": cur,
                    "delta": delta_pct,
                    "exceeds": True,
                }
            )
    return drifts


def risk_score(
    volatility: float,
    drawdown: float,
    concentration: float,
    exposure: float,
    liquidity: float,
) -> dict[str, Any]:
    """Combine five 0..1 inputs into a 0..100 score and a traffic-light color."""
    vol_score = _clamp(100.0 * (1.0 - float(volatility) / 0.5))
    dd_score = _clamp(100.0 * (1.0 - float(drawdown) / 0.3))
    conc_score = _clamp(100.0 * (1.0 - float(concentration) / 0.5))
    exp_score = _clamp(100.0 * (1.0 - float(exposure)))
    liq_score = _clamp(float(liquidity) * 100.0)
    total = (vol_score + dd_score + conc_score + exp_score + liq_score) / 5.0
    if total >= 70.0:
        color = "green"
    elif total >= 40.0:
        color = "yellow"
    else:
        color = "red"
    return {
        "score": total,
        "color": color,
        "components": {
            "volatility": vol_score,
            "drawdown": dd_score,
            "concentration": conc_score,
            "exposure": exp_score,
            "liquidity": liq_score,
        },
    }


def evaluate(inputs: dict[str, Any], thresholds: dict[str, Any] | None = None) -> dict[str, Any]:
    """Evaluate strategy health and propose advisory trims only."""
    thresholds = thresholds or {}
    drifts = weight_drift(
        inputs.get("target_weights", {}) or {},
        inputs.get("current_weights", {}) or {},
        band_pct=float(inputs.get("band_pct", 1.0)),
    )
    score = risk_score(
        float(inputs.get("metrics", {}).get("volatility", 0.0)),
        float(inputs.get("metrics", {}).get("drawdown", 0.0)),
        float(inputs.get("metrics", {}).get("concentration", 0.0)),
        float(inputs.get("metrics", {}).get("exposure", 0.0)),
        float(inputs.get("metrics", {}).get("liquidity", 1.0)),
    )
    metrics = inputs.get("metrics", {}) or {}
    reasons: list[str] = []
    drawdown = float(inputs.get("drawdown", metrics.get("drawdown", 0.0)))
    sharpe = float(inputs.get("sharpe", metrics.get("sharpe", 0.0)))
    hit_rate = float(inputs.get("hit_rate", metrics.get("hit_rate", 0.0)))
    stale_days = int(inputs.get("stale_days", metrics.get("stale_days", 0)))
    if drawdown > float(thresholds.get("drawdown_max", 0.2)):
        reasons.append("drawdown above threshold")
    if sharpe < float(thresholds.get("sharpe_min", 1.0)):
        reasons.append("sharpe below threshold")
    if hit_rate < float(thresholds.get("hit_rate_min", 0.5)):
        reasons.append("hit rate below threshold")
    if stale_days > int(thresholds.get("stale_days_max", 5)):
        reasons.append("stale data")
    if drifts:
        reasons.append("weight drift")
    if score["color"] == "red":
        reasons.append("risk score red")

    if score["color"] == "red" or reasons:
        status = "red" if score["color"] == "red" else ("yellow" if reasons else "green")
    else:
        status = "green"
    if score["color"] == "yellow" and status == "green":
        status = "yellow"

    trim_suggestions: list[str] = []
    if drifts:
        for drift in drifts:
            trim_suggestions.append(
                f"Rebalance {drift['symbol']} toward target weight "
                f"({drift['current']:.2%} -> {drift['target']:.2%})"
            )
    if score["color"] == "red":
        trim_suggestions.append("Review position sizing — risk score is red")

    return {
        "status": status,
        "risk_score": score,
        "drifts": drifts,
        "reasons": reasons,
        "trim_suggestions": trim_suggestions,
    }
