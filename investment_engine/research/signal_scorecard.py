"""Advisory scorecard for recorded signals and their forward outcomes.

Read-only: never places orders, never modifies the signals database.
"""

from __future__ import annotations

import sqlite3
from pathlib import Path
from typing import Any

import pandas as pd

from investment_engine import storage

ROOT = Path(__file__).resolve().parents[2]
DEFAULT_DB_PATH = ROOT / "data" / "portfolio_signals.db"


DEFAULT_TRAINING_DB = ROOT / "data" / "training_pack.db"


def _load(db_path: str | Path, training_db: str | Path | None = None) -> pd.DataFrame:
    conn = storage._connect(str(db_path))
    try:
        conn.row_factory = sqlite3.Row
        rows = [dict(row) for row in conn.execute(
            "SELECT t.id, t.signal_type, t.source, t.score, "
            "o.horizon_days, o.actual_return, o.benchmark_return, o.excess_return, o.status "
            "FROM trade_signals t LEFT JOIN signal_outcomes o ON o.signal_id = t.id"
        ).fetchall()]
    finally:
        conn.close()
    columns = ["id", "signal_type", "source", "score", "horizon_days",
               "actual_return", "benchmark_return", "excess_return", "status"]
    pack_path = Path(training_db) if training_db else DEFAULT_TRAINING_DB
    if pack_path.exists():
        try:
            with sqlite3.connect("file:" + str(pack_path) + "?mode=ro", uri=True) as conn:
                conn.row_factory = sqlite3.Row
                for row in conn.execute(
                    "SELECT NULL AS id, signal_type, source, score, horizon_days, "
                    "actual_return, benchmark_return, excess_return, status "
                    "FROM signal_outcomes"
                ).fetchall():
                    rows.append(dict(row))
        except sqlite3.Error:
            pass
    return pd.DataFrame(rows, columns=columns)


def _stats(frame: pd.DataFrame) -> dict[str, Any]:
    usable = frame[frame["excess_return"].notna()]
    count = int(len(usable))
    if count == 0:
        return {"count": 0, "hit_rate": None, "mean_excess": None,
                "median_excess": None, "ic": None, "t_stat": None}
    scores = pd.to_numeric(usable["score"], errors="coerce")
    actual = pd.to_numeric(usable["actual_return"], errors="coerce")
    ic = float(scores.corr(actual, method="spearman")) if scores.notna().sum() > 1 and actual.notna().sum() > 1 else None
    excess = pd.to_numeric(usable["excess_return"], errors="coerce").dropna()
    mean_excess = float(excess.mean())
    # t-stat of the mean excess return: mean / (std / sqrt(n)); None when
    # undefined (single observation or zero variance) instead of a fake 0.
    t_stat = None
    if len(excess) > 1:
        std = float(excess.std(ddof=1))
        if std > 0:
            t_stat = float(mean_excess / (std / len(excess) ** 0.5))
    return {
        "count": count,
        "hit_rate": float((usable["excess_return"] > 0).mean()),
        "mean_excess": mean_excess,
        "median_excess": float(usable["excess_return"].median()),
        "ic": ic,
        "t_stat": t_stat,
    }


def compute_scorecard(
    db_path: str | Path = DEFAULT_DB_PATH,
    horizons: tuple[int, ...] = (1, 5, 20),
    training_db: str | Path | None = None,
) -> dict[str, Any]:
    frame = _load(db_path, training_db=training_db)
    total = int(len(frame)) if not frame.empty else 0
    result: dict[str, Any] = {
        "total_signals": total,
        "horizons": {},
        "by_signal_type": {},
        "by_source": {},
        "by_score_bucket": {},
        "score_spread": {},
    }
    for horizon in horizons:
        subset = frame[frame["horizon_days"] == horizon] if not frame.empty else frame
        result["horizons"][str(horizon)] = _stats(subset)

    usable = frame[frame["excess_return"].notna()] if not frame.empty else frame
    if not usable.empty:
        for column, target in (
            ("signal_type", "by_signal_type"),
            ("source", "by_source"),
        ):
            for key, group in usable.groupby(column, dropna=False):
                result[target][str(key)] = _stats(group)
        scores = pd.to_numeric(usable["score"], errors="coerce")
        if scores.notna().any():
            buckets = pd.qcut(scores.rank(method="first"), 4, labels=False, duplicates="drop")
            for bucket, group in usable.assign(_bucket=buckets).groupby("_bucket"):
                result["by_score_bucket"][f"Q{int(bucket) + 1}"] = _stats(group)
            labels = list(result["by_score_bucket"])
            if len(labels) >= 2:
                low = result["by_score_bucket"][labels[0]]["mean_excess"]
                high = result["by_score_bucket"][labels[-1]]["mean_excess"]
                if low is not None and high is not None:
                    # Factor spread: what the top score bucket earns over the
                    # bottom one. Positive = the score ranks outcomes usefully.
                    result["score_spread"] = {
                        "low_bucket": labels[0],
                        "high_bucket": labels[-1],
                        "mean_excess_spread": float(high - low),
                    }
    return result


def render_markdown(card: dict[str, Any]) -> str:
    lines = ["# Signal scorecard", "", f"Total signals: {card.get('total_signals', 0)}", ""]
    for horizon, stats in (card.get("horizons") or {}).items():
        lines.extend([
            f"## Horizon {horizon}",
            "",
            "| Metric | Value |",
            "|---|---|",
            f"| Count | {stats['count']} |",
            f"| Hit rate | {_fmt(stats['hit_rate'])} |",
            f"| Mean excess | {_fmt(stats['mean_excess'])} |",
            f"| Median excess | {_fmt(stats['median_excess'])} |",
            f"| IC | {_fmt(stats['ic'])} |",
            f"| t-stat | {_fmt(stats.get('t_stat'))} |",
            "",
        ])
    for title, key in (("Signal type", "by_signal_type"), ("Source", "by_source"), ("Score bucket", "by_score_bucket")):
        lines.append(f"## By {title}")
        lines.append("")
        lines.append("| Group | Count | Hit rate | Mean excess | t-stat |")
        lines.append("|---|---|---|---|---|")
        for name, stats in (card.get(key) or {}).items():
            lines.append(
                f"| {name} | {stats['count']} | {_fmt(stats['hit_rate'])} | {_fmt(stats['mean_excess'])} | {_fmt(stats.get('t_stat'))} |"
            )
        lines.append("")
    spread = card.get("score_spread") or {}
    if spread:
        lines.extend([
            "## Score spread",
            "",
            f"{spread['high_bucket']} minus {spread['low_bucket']} mean excess: {_fmt(spread.get('mean_excess_spread'))}",
            "",
        ])
    lines.append("_Advisory research only — not executed._")
    return "\n".join(lines)


def _fmt(value: Any) -> str:
    if value is None:
        return "n/a"
    return f"{float(value):.4f}"
