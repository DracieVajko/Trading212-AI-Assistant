"""Training-pack export/import (sanitized, versioned, idempotent).

A pack contains only anonymized signal outcomes, trade scores, decision
outcomes, strategy run metrics and an aggregate scorecard. It never contains
account IDs, positions, cash, absolute paths, API keys or secrets.
"""

from __future__ import annotations

import hashlib
import json
import shutil
import tempfile
import sqlite3
import zipfile
from datetime import datetime, timezone
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parents[2]
SCHEMA_VERSION = 1
ENGINE_MIN = "0.1.0"
PACK_PREFIX = "training_pack"

_FORBIDDEN = (
    "T212_", "ACCOUNT_ID", "api.env", "api_key", "API_KEY",
    "secret", "SECRET", "C:\\", "/Users/", "/home/",
)

_SIGNAL_SQL = """
SELECT t.ticker, t.signal_type, t.source, t.score, t.timestamp,
       o.horizon_days, o.actual_return, o.benchmark_return,
       o.excess_return, o.status
FROM trade_signals t
JOIN signal_outcomes o ON o.signal_id = t.id
WHERE o.status = 'ok'
ORDER BY t.timestamp, t.ticker, o.horizon_days
"""

_DECISION_KEYS = (
    "action", "benchmark", "correct", "mode", "price_at_decision",
    "price_now", "return_pct", "score", "scored_at", "scored_ticker",
    "symbol", "ts",
)

_SCORE_KEYS = (
    "symbol", "side", "executed_at", "closed_at", "pnl_eur", "pnl_pct",
    "score", "reason", "mode",
)


def _sha256(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def _check_safe(text: str, source: str) -> None:
    for needle in _FORBIDDEN:
        if needle in text:
            raise ValueError(f"training pack refused: forbidden token {needle!r} in {source}")


def _write_jsonl(path: Path, rows: list[dict[str, Any]]) -> None:
    with path.open("w", encoding="utf-8") as handle:
        for row in rows:
            handle.write(json.dumps(row, sort_keys=True, ensure_ascii=False) + "\n")


def _read_jsonl(path: Path) -> list[dict[str, Any]]:
    if not path.exists():
        return []
    rows = []
    for line in path.read_text(encoding="utf-8").splitlines():
        line = line.strip()
        if not line:
            continue
        try:
            row = json.loads(line)
        except (json.JSONDecodeError, ValueError):
            continue
        if isinstance(row, dict):
            rows.append(row)
    return rows


def _signal_rows(signals_db: Path) -> list[dict[str, Any]]:
    if not signals_db.exists():
        return []
    with sqlite3.connect("file:" + str(signals_db) + "?mode=ro", uri=True) as conn:
        conn.row_factory = sqlite3.Row
        return [dict(row) for row in conn.execute(_SIGNAL_SQL).fetchall()]


def _decision_rows(path: Path) -> list[dict[str, Any]]:
    return [{k: row.get(k) for k in _DECISION_KEYS} for row in _read_jsonl(path)]


def _score_rows(path: Path) -> list[dict[str, Any]]:
    return [{k: row.get(k) for k in _SCORE_KEYS} for row in _read_jsonl(path)]


def _strategy_rows(research_db: Path) -> list[dict[str, Any]]:
    if not research_db.exists():
        return []
    with sqlite3.connect("file:" + str(research_db) + "?mode=ro", uri=True) as conn:
        conn.row_factory = sqlite3.Row
        try:
            rows = conn.execute(
                "SELECT run_id, created_at, git_commit, experiment, config_hash, "
                "data_hash, start_date, end_date, metrics_json, params_json, notes "
                "FROM runs ORDER BY created_at"
            ).fetchall()
        except sqlite3.OperationalError:
            return []
    out = []
    for row in rows:
        item = dict(row)
        item["metrics"] = json.loads(item.pop("metrics_json") or "{}")
        item["params"] = json.loads(item.pop("params_json") or "{}")
        out.append(item)
    return out


def _scorecard(signal_rows: list[dict[str, Any]]) -> dict[str, Any]:
    card: dict[str, Any] = {"total": len(signal_rows), "horizons": {}}
    for horizon in sorted({int(r["horizon_days"]) for r in signal_rows}):
        subset = [r for r in signal_rows if int(r["horizon_days"]) == horizon]
        excess = [float(r["excess_return"]) for r in subset if r.get("excess_return") is not None]
        card["horizons"][str(horizon)] = {
            "count": len(subset),
            "hit_rate": (sum(1 for v in excess if v > 0) / len(excess)) if excess else None,
            "mean_excess": (sum(excess) / len(excess)) if excess else None,
        }
    return card


def export_pack(
    out_dir: str | Path,
    *,
    signals_db: str | Path = ROOT / "data" / "portfolio_signals.db",
    decisions_jsonl: str | Path = ROOT / "history" / "decision_outcomes.jsonl",
    scores_jsonl: str | Path = ROOT / "history" / "scores.jsonl",
    research_db: str | Path = ROOT / "data" / "research.db",
    pack_version: str | None = None,
) -> dict[str, Any]:
    """Build a sanitized pack directory + zip. Returns the manifest."""
    out = Path(out_dir)
    out.mkdir(parents=True, exist_ok=True)
    version = pack_version or datetime.now(timezone.utc).strftime("%Y-%m-%d")

    signal_rows = _signal_rows(Path(signals_db))
    decision_rows = _decision_rows(Path(decisions_jsonl))
    score_rows = _score_rows(Path(scores_jsonl))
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

    scorecard_path = out / "scorecard.json"
    scorecard_path.write_text(json.dumps(_scorecard(signal_rows), indent=2), encoding="utf-8")
    files["scorecard.json"] = {"sha256": _sha256(scorecard_path), "rows": 1}

    manifest = {
        "pack_version": version,
        "schema_version": SCHEMA_VERSION,
        "engine_min": ENGINE_MIN,
        "created_at": datetime.now(timezone.utc).isoformat(),
        "license": "personal-use-only; no redistribution",
        "files": files,
        "counts": {name: info["rows"] for name, info in files.items()},
    }
    manifest_text = json.dumps(manifest, indent=2, sort_keys=True)
    _check_safe(manifest_text, "manifest")
    (out / "manifest.json").write_text(manifest_text, encoding="utf-8")

    zip_path = out.parent / f"{PACK_PREFIX}_{version}.zip"
    with zipfile.ZipFile(zip_path, "w", zipfile.ZIP_DEFLATED) as archive:
        for name in ["manifest.json", *payloads.keys(), "scorecard.json"]:
            archive.write(out / name, arcname=name)
    return {"manifest": manifest, "zip": str(zip_path), "directory": str(out)}


def _ensure_schema(conn: sqlite3.Connection) -> None:
    conn.executescript(
        """
        CREATE TABLE IF NOT EXISTS signal_outcomes (
          ticker TEXT, signal_type TEXT, source TEXT, score REAL, timestamp TEXT,
          horizon_days INTEGER, actual_return REAL, benchmark_return REAL,
          excess_return REAL, status TEXT,
          UNIQUE(ticker, signal_type, timestamp, horizon_days)
        );
        CREATE TABLE IF NOT EXISTS trade_scores (
          symbol TEXT, side TEXT, executed_at TEXT, closed_at TEXT, pnl_eur REAL,
          pnl_pct REAL, score REAL, reason TEXT, mode TEXT,
          UNIQUE(symbol, side, executed_at, closed_at)
        );
        CREATE TABLE IF NOT EXISTS decision_outcomes (
          symbol TEXT, action TEXT, benchmark TEXT, correct INTEGER, mode TEXT,
          price_at_decision REAL, price_now REAL, return_pct REAL, score REAL,
          scored_at TEXT, scored_ticker TEXT, ts TEXT,
          UNIQUE(symbol, action, ts)
        );
        CREATE TABLE IF NOT EXISTS strategy_runs (
          run_id TEXT PRIMARY KEY, created_at TEXT, git_commit TEXT, experiment TEXT,
          config_hash TEXT, data_hash TEXT, start_date TEXT, end_date TEXT,
          metrics_json TEXT, params_json TEXT, notes TEXT
        );
        CREATE TABLE IF NOT EXISTS pack_meta (
          pack_version TEXT PRIMARY KEY, imported_at TEXT, manifest_json TEXT
        );
        """
    )


def _insert_rows(conn: sqlite3.Connection, table: str, rows: list[dict[str, Any]], columns: tuple[str, ...]) -> int:
    if not rows:
        return 0
    placeholders = ",".join(["?"] * len(columns))
    sql = f"INSERT OR IGNORE INTO {table} ({','.join(columns)}) VALUES ({placeholders})"
    before = conn.total_changes
    for row in rows:
        conn.execute(sql, tuple(row.get(col) for col in columns))
    return conn.total_changes - before


def import_pack(
    pack_path: str | Path,
    *,
    target_db: str | Path = ROOT / "data" / "training_pack.db",
    dry_run: bool = False,
    license_path: str | Path | None = None,
) -> dict[str, Any]:
    """Import a pack directory or zip into a local training DB (idempotent)."""
    source = Path(pack_path)
    if not (source.is_file() and source.suffix == ".zip"):
        return _import_source(source, target_db=target_db, dry_run=dry_run,
                              license_path=license_path)
    # App-owned temp folder (portfolio-*), never next to the user's zip, and
    # removed on every exit path, including validation errors and dry runs.
    temp_dir = Path(tempfile.mkdtemp(prefix="portfolio-pack-"))
    try:
        with zipfile.ZipFile(source) as archive:
            archive.extractall(temp_dir)
        return _import_source(temp_dir, target_db=target_db, dry_run=dry_run,
                              license_path=license_path)
    finally:
        shutil.rmtree(temp_dir, ignore_errors=True)


def _import_source(
    source: Path,
    *,
    target_db: str | Path,
    dry_run: bool,
    license_path: str | Path | None,
) -> dict[str, Any]:
    manifest_path = source / "manifest.json"
    if not manifest_path.is_file():
        raise ValueError("pack has no manifest.json")
    manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
    from investment_engine.product.license import validate_license

    license_result = validate_license(license_path, manifest.get("pack_version"))
    if not license_result["ok"]:
        raise ValueError(f"license rejected: {license_result['reason']}")
    if int(manifest.get("schema_version", 0)) > SCHEMA_VERSION:
        raise ValueError("pack schema_version is newer than this engine")
    for name, info in (manifest.get("files") or {}).items():
        path = source / name
        if not path.is_file():
            raise ValueError(f"pack missing file: {name}")
        if _sha256(path) != info.get("sha256"):
            raise ValueError(f"pack checksum mismatch: {name}")

    signal_rows = _read_jsonl(source / "signal_outcomes.jsonl")
    score_rows = _read_jsonl(source / "trade_scores.jsonl")
    decision_rows = _read_jsonl(source / "decision_outcomes.jsonl")
    strategy_rows = _read_jsonl(source / "strategy_runs.jsonl")
    for name, rows in (("signal", signal_rows), ("score", score_rows),
                       ("decision", decision_rows), ("strategy", strategy_rows)):
        _check_safe(json.dumps(rows), name)

    summary = {
        "pack_version": manifest.get("pack_version"),
        "dry_run": dry_run,
        "signal_outcomes": len(signal_rows),
        "trade_scores": len(score_rows),
        "decision_outcomes": len(decision_rows),
        "strategy_runs": len(strategy_rows),
        "inserted": 0,
    }
    if dry_run:
        return summary

    target = Path(target_db)
    target.parent.mkdir(parents=True, exist_ok=True)
    conn = sqlite3.connect(str(target))
    try:
        _ensure_schema(conn)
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
        before_strategy = conn.total_changes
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
        inserted += conn.total_changes - before_strategy
        conn.execute(
            "INSERT OR REPLACE INTO pack_meta (pack_version, imported_at, manifest_json) "
            "VALUES (?,?,?)",
            (manifest.get("pack_version"), datetime.now(timezone.utc).isoformat(),
             json.dumps(manifest, sort_keys=True)),
        )
        conn.commit()
        summary["inserted"] = int(inserted)
    finally:
        conn.close()
    return summary
