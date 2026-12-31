"""Opt-in contribution packs: customer rows → owner collection.

A contribution is the same sanitized format as a training pack, but contains
only the customer's own rows newer than their last export. The owner merges
them into the local collection; the next weekly pack then includes them for
every customer.

Never contains account IDs, positions, cash or secrets. Requires explicit
consent and a stable random contributor id (not an email).
"""

from __future__ import annotations

import hashlib
import json
import shutil
import sqlite3
import tempfile
import uuid
import zipfile
from datetime import datetime, timezone
from pathlib import Path
from typing import Any

from investment_engine.product.training_pack import (
    SCHEMA_VERSION,
    _check_safe,
    _decision_rows,
    _ensure_schema,
    _insert_rows,
    _read_jsonl,
    _score_rows,
    _sha256,
    _signal_rows,
    _strategy_rows,
    _write_jsonl,
)

ROOT = Path(__file__).resolve().parents[2]
DEFAULT_STATE = ROOT / "data" / "contribution_state.json"
DEFAULT_TARGET_DB = ROOT / "data" / "training_pack.db"


def _state(path: Path) -> dict[str, Any]:
    if not path.exists():
        return {}
    try:
        return json.loads(path.read_text(encoding="utf-8"))
    except (json.JSONDecodeError, OSError):
        return {}


def _save_state(path: Path, state: dict[str, Any]) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(state, indent=2, sort_keys=True), encoding="utf-8")


def _filter_since(rows: list[dict[str, Any]], since: str | None, key: str) -> list[dict[str, Any]]:
    if not since:
        return rows
    return [row for row in rows if str(row.get(key, "") or "") > since]


def export_contribution(
    out_dir: str | Path,
    *,
    consent: bool,
    contributor_id: str | None = None,
    signals_db: str | Path = ROOT / "data" / "portfolio_signals.db",
    decisions_jsonl: str | Path = ROOT / "history" / "decision_outcomes.jsonl",
    scores_jsonl: str | Path = ROOT / "history" / "scores.jsonl",
    research_db: str | Path = ROOT / "data" / "research.db",
    state_path: str | Path = DEFAULT_STATE,
    version: str | None = None,
) -> dict[str, Any]:
    """Build a contribution pack with only rows newer than the last export."""
    if not consent:
        raise ValueError("contribution requires explicit consent")
    state_file = Path(state_path)
    state = _state(state_file)
    since = state.get("last_export_at")
    version = version or datetime.now(timezone.utc).strftime("%Y-%m-%d")
    contributor = contributor_id or state.get("contributor_id") or str(uuid.uuid4())
    state["contributor_id"] = contributor

    out = Path(out_dir)
    out.mkdir(parents=True, exist_ok=True)

    signal_rows = _filter_since(_signal_rows(Path(signals_db)), since, "timestamp")
    score_rows = _filter_since(_score_rows(Path(scores_jsonl)), since, "closed_at")
    decision_rows = _filter_since(_decision_rows(Path(decisions_jsonl)), since, "scored_at")
    strategy_rows = _strategy_rows(Path(research_db))

    payloads = {
        "signal_outcomes.jsonl": signal_rows,
        "trade_scores.jsonl": score_rows,
        "decision_outcomes.jsonl": decision_rows,
        "strategy_runs.jsonl": strategy_rows,
    }
    files: dict[str, Any] = {}
    for name, rows in payloads.items():
        path = out / name
        _write_jsonl(path, rows)
        text = path.read_text(encoding="utf-8")
        _check_safe(text, name)
        files[name] = {"sha256": _sha256(path), "rows": len(rows)}

    manifest = {
        "kind": "contribution",
        "pack_version": version,
        "schema_version": SCHEMA_VERSION,
        "created_at": datetime.now(timezone.utc).isoformat(),
        "contributor_id": contributor,
        "consent": True,
        "since": since,
        "files": files,
        "counts": {name: info["rows"] for name, info in files.items()},
    }
    manifest_text = json.dumps(manifest, indent=2, sort_keys=True)
    _check_safe(manifest_text, "manifest")
    (out / "manifest.json").write_text(manifest_text, encoding="utf-8")

    zip_path = out.parent / f"contribution_{contributor[:8]}_{version}.zip"
    with zipfile.ZipFile(zip_path, "w", zipfile.ZIP_DEFLATED) as archive:
        for name in ["manifest.json", *payloads.keys()]:
            archive.write(out / name, arcname=name)

    state["last_export_at"] = datetime.now(timezone.utc).isoformat()
    _save_state(state_file, state)
    return {"manifest": manifest, "zip": str(zip_path), "directory": str(out)}


def _unpack(source: Path) -> tuple[Path, Path | None]:
    if source.is_file() and source.suffix == ".zip":
        # App-owned temp folder (portfolio-*), never next to the user's zip.
        temp = Path(tempfile.mkdtemp(prefix="portfolio-contrib-"))
        try:
            with zipfile.ZipFile(source) as archive:
                archive.extractall(temp)
        except BaseException:
            shutil.rmtree(temp, ignore_errors=True)
            raise
        return temp, temp
    return source, None


def merge_contribution(
    contribution_path: str | Path,
    *,
    target_db: str | Path = DEFAULT_TARGET_DB,
    dry_run: bool = False,
) -> dict[str, Any]:
    """Validate one contribution pack and merge it into the collection."""
    source, temp = _unpack(Path(contribution_path))
    try:
        manifest_path = source / "manifest.json"
        if not manifest_path.is_file():
            raise ValueError("contribution has no manifest.json")
        manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
        if manifest.get("kind") != "contribution":
            raise ValueError("not a contribution pack")
        if not manifest.get("consent"):
            raise ValueError("contribution has no consent")
        if int(manifest.get("schema_version", 0)) > SCHEMA_VERSION:
            raise ValueError("contribution schema_version is newer than this engine")
        contributor = str(manifest.get("contributor_id") or "")
        if not contributor:
            raise ValueError("contribution missing contributor_id")
        for name, info in (manifest.get("files") or {}).items():
            path = source / name
            if not path.is_file():
                raise ValueError(f"contribution missing file: {name}")
            if _sha256(path) != info.get("sha256"):
                raise ValueError(f"contribution checksum mismatch: {name}")

        signal_rows = _read_jsonl(source / "signal_outcomes.jsonl")
        score_rows = _read_jsonl(source / "trade_scores.jsonl")
        decision_rows = _read_jsonl(source / "decision_outcomes.jsonl")
        strategy_rows = _read_jsonl(source / "strategy_runs.jsonl")
        for name, rows in (("signal", signal_rows), ("score", score_rows),
                           ("decision", decision_rows), ("strategy", strategy_rows)):
            _check_safe(json.dumps(rows), name)

        contribution_id = hashlib.sha256(
            (contributor + json.dumps(manifest.get("files") or {}, sort_keys=True)).encode()
        ).hexdigest()[:16]
        summary = {
            "contribution_id": contribution_id,
            "contributor_id": contributor,
            "signal_outcomes": len(signal_rows),
            "trade_scores": len(score_rows),
            "decision_outcomes": len(decision_rows),
            "strategy_runs": len(strategy_rows),
            "inserted": 0,
            "dry_run": dry_run,
        }
        if dry_run:
            return summary

        target = Path(target_db)
        target.parent.mkdir(parents=True, exist_ok=True)
        conn = sqlite3.connect(str(target))
        try:
            _ensure_schema(conn)
            conn.execute(
                "CREATE TABLE IF NOT EXISTS contributions ("
                "contribution_id TEXT PRIMARY KEY, contributor_id TEXT, received_at TEXT, "
                "manifest_json TEXT)"
            )
            if conn.execute(
                "SELECT 1 FROM contributions WHERE contribution_id = ?", (contribution_id,)
            ).fetchone():
                summary["inserted"] = 0
                return summary
            inserted = 0
            inserted += _insert_rows(conn, "signal_outcomes", signal_rows,
                                     ("ticker", "signal_type", "source", "score", "timestamp",
                                      "horizon_days", "actual_return", "benchmark_return",
                                      "excess_return", "status"))
            inserted += _insert_rows(conn, "trade_scores", score_rows,
                                     ("symbol", "side", "executed_at", "closed_at", "pnl_eur",
                                      "pnl_pct", "score", "reason", "mode"))
            inserted += _insert_rows(conn, "decision_outcomes", decision_rows,
                                     ("symbol", "action", "benchmark", "correct", "mode",
                                      "price_at_decision", "price_now", "return_pct", "score",
                                      "scored_at", "scored_ticker", "ts"))
            before = conn.total_changes
            for row in strategy_rows:
                conn.execute(
                    "INSERT OR IGNORE INTO strategy_runs (run_id, created_at, git_commit, "
                    "experiment, config_hash, data_hash, start_date, end_date, metrics_json, "
                    "params_json, notes) VALUES (?,?,?,?,?,?,?,?,?,?,?)",
                    (row.get("run_id"), row.get("created_at"), row.get("git_commit"),
                     row.get("experiment"), row.get("config_hash"), row.get("data_hash"),
                     row.get("start_date"), row.get("end_date"),
                     json.dumps(row.get("metrics") or {}, sort_keys=True),
                     json.dumps(row.get("params") or {}, sort_keys=True), row.get("notes")),
                )
            inserted += conn.total_changes - before
            conn.execute(
                "INSERT INTO contributions (contribution_id, contributor_id, received_at, "
                "manifest_json) VALUES (?,?,?,?)",
                (contribution_id, contributor, datetime.now(timezone.utc).isoformat(),
                 json.dumps(manifest, sort_keys=True)),
            )
            conn.commit()
            summary["inserted"] = int(inserted)
        finally:
            conn.close()
        return summary
    finally:
        if temp is not None and temp.exists():
            shutil.rmtree(temp)
