"""SQLite registry for advisory backtest runs (MLflow-lite).

No network, no broker, no secrets. All runs are local research records.
"""

from __future__ import annotations

import hashlib
import json
import sqlite3
import subprocess
from datetime import datetime, timezone
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parents[2]
DEFAULT_DB_PATH = ROOT / "data" / "research.db"


def _connect(db_path: str | Path = DEFAULT_DB_PATH) -> sqlite3.Connection:
    path = Path(db_path)
    path.parent.mkdir(parents=True, exist_ok=True)
    conn = sqlite3.connect(str(path))
    conn.row_factory = sqlite3.Row
    return conn


def init_db(db_path: str | Path = DEFAULT_DB_PATH) -> None:
    with _connect(db_path) as conn:
        conn.executescript(
            """
            CREATE TABLE IF NOT EXISTS experiments (
              name TEXT PRIMARY KEY,
              description TEXT
            );
            CREATE TABLE IF NOT EXISTS runs (
              run_id TEXT PRIMARY KEY,
              created_at TEXT NOT NULL,
              git_commit TEXT,
              experiment TEXT NOT NULL,
              config_hash TEXT NOT NULL,
              data_hash TEXT NOT NULL,
              start_date TEXT,
              end_date TEXT,
              metrics_json TEXT NOT NULL,
              params_json TEXT NOT NULL,
              artifact_dir TEXT,
              notes TEXT
            );
            CREATE INDEX IF NOT EXISTS idx_runs_experiment ON runs(experiment);
            """
        )


def _git_commit() -> str:
    try:
        return subprocess.run(
            ["git", "rev-parse", "--short", "HEAD"],
            cwd=str(ROOT), capture_output=True, text=True, timeout=5,
            check=False,
        ).stdout.strip()
    except Exception:
        return ""


def _run_id(result: dict[str, Any]) -> str:
    if result.get("run_id"):
        return str(result["run_id"])
    material = "|".join(
        str(result.get(key, ""))
        for key in ("strategy_name", "config_hash", "data_hash")
    ) + "|" + _git_commit()
    return hashlib.sha256(material.encode("utf-8")).hexdigest()[:12]


def log_run(
    result: dict[str, Any],
    db_path: str | Path = DEFAULT_DB_PATH,
) -> str | None:
    """Store one run. Returns its run_id, or None when already present."""
    required = ("strategy_name", "config_hash", "data_hash", "metrics")
    missing = [key for key in required if key not in result]
    if missing:
        raise ValueError(f"missing run fields: {', '.join(missing)}")
    if not isinstance(result["metrics"], dict):
        raise ValueError("metrics must be a dict")

    init_db(db_path)
    run_id = _run_id(result)
    with _connect(db_path) as conn:
        if conn.execute("SELECT 1 FROM runs WHERE run_id = ?", (run_id,)).fetchone():
            return None
        experiment = str(result.get("experiment") or result["strategy_name"])
        conn.execute(
            "INSERT OR IGNORE INTO experiments (name, description) VALUES (?, ?)",
            (experiment, result.get("description")),
        )
        conn.execute(
            "INSERT INTO runs (run_id, created_at, git_commit, experiment, "
            "config_hash, data_hash, start_date, end_date, metrics_json, "
            "params_json, artifact_dir, notes) VALUES (?,?,?,?,?,?,?,?,?,?,?,?)",
            (
                run_id,
                result.get("created_at") or datetime.now(timezone.utc).isoformat(),
                result.get("git_commit") or _git_commit(),
                experiment,
                str(result["config_hash"]),
                str(result["data_hash"]),
                result.get("start_date"),
                result.get("end_date"),
                json.dumps(result["metrics"], sort_keys=True),
                json.dumps(result.get("params") or {}, sort_keys=True),
                result.get("artifact_dir"),
                result.get("notes"),
            ),
        )
    return run_id


def _decode(row: sqlite3.Row) -> dict[str, Any]:
    data = dict(row)
    data["metrics"] = json.loads(data.pop("metrics_json") or "{}")
    data["params"] = json.loads(data.pop("params_json") or "{}")
    return data


def list_runs(
    experiment: str | None = None,
    db_path: str | Path = DEFAULT_DB_PATH,
) -> list[dict[str, Any]]:
    init_db(db_path)
    with _connect(db_path) as conn:
        if experiment:
            rows = conn.execute(
                "SELECT * FROM runs WHERE experiment = ? ORDER BY created_at DESC",
                (experiment,),
            ).fetchall()
        else:
            rows = conn.execute("SELECT * FROM runs ORDER BY created_at DESC").fetchall()
    return [_decode(row) for row in rows]


def compare_runs(
    run_id_a: str,
    run_id_b: str,
    db_path: str | Path = DEFAULT_DB_PATH,
) -> dict[str, dict[str, Any]]:
    runs = {row["run_id"]: row for row in list_runs(db_path=db_path)}
    return {key: runs[key] for key in (run_id_a, run_id_b) if key in runs}


def champion_challenger(
    experiment: str | None = None,
    champion_id: str = "",
    challenger_id: str = "",
    db_path: str | Path = DEFAULT_DB_PATH,
) -> dict[str, Any]:
    """Compare two runs only on the same window/experiment; never crown an OOS-only run."""
    runs = {row["run_id"]: row for row in list_runs(experiment, db_path)}
    for label, run_id in (("champion", champion_id), ("challenger", challenger_id)):
        if run_id not in runs:
            return {"ok": False, "reason": f"missing {label} run: {run_id}"}
    champion = runs[champion_id]
    challenger = runs[challenger_id]
    if champion.get("experiment") != challenger.get("experiment"):
        return {"ok": False, "reason": "different experiment"}
    notes = str(champion.get("notes") or "").lower()
    if "test_window" in notes or "oos_only" in notes:
        return {"ok": False, "reason": "champion_is_oos_only"}
    for key in ("start_date", "end_date"):
        if champion.get(key) != challenger.get(key):
            return {"ok": False, "reason": f"different window ({key})"}
    delta = {}
    for metric, value in challenger["metrics"].items():
        if isinstance(value, (int, float)):
            delta[metric] = float(value) - float(champion["metrics"].get(metric, 0.0))
    return {
        "ok": True,
        "reason": "same_window",
        "champion": champion_id,
        "challenger": challenger_id,
        "delta": delta,
    }


def best_run(
    experiment: str | None,
    metric: str,
    db_path: str | Path = DEFAULT_DB_PATH,
) -> dict[str, Any] | None:
    candidates = [
        row for row in list_runs(experiment, db_path)
        if isinstance(row["metrics"].get(metric), (int, float))
    ]
    if not candidates:
        return None
    return max(candidates, key=lambda row: row["metrics"][metric])
