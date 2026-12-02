"""Tests for opt-in contribution export/merge (offline)."""

from __future__ import annotations

import json
import sqlite3
from pathlib import Path

import pytest

from investment_engine import storage
from investment_engine.product import contributions


def _signals_db(tmp_path: Path) -> Path:
    db = tmp_path / "signals.db"
    conn = storage._connect(str(db))
    for sid, ticker in ((1, "AAPL"), (2, "MSFT")):
        conn.execute(
            "INSERT OR IGNORE INTO trade_signals (id,run_id,ticker,signal_type,score,source,timestamp) "
            "VALUES (?,?,?,?,?,?,?)",
            (sid, "run", ticker, "momentum", 0.8, "engine", "2024-01-02T10:00:00"),
        )
        conn.execute(
            "INSERT OR IGNORE INTO signal_outcomes (signal_id,horizon_days,actual_return,"
            "benchmark_return,excess_return,status) VALUES (?,?,?,?,?,'ok')",
            (sid, 1, 0.02, 0.01, 0.01),
        )
    conn.commit()
    conn.close()
    return db


def _export(tmp_path: Path, *, consent: bool = True, state: Path | None = None) -> dict:
    return contributions.export_contribution(
        tmp_path / "out",
        consent=consent,
        state_path=state or (tmp_path / "state.json"),
        signals_db=_signals_db(tmp_path),
        decisions_jsonl=tmp_path / "none.jsonl",
        scores_jsonl=tmp_path / "none.jsonl",
        research_db=tmp_path / "none.db",
    )


def test_consent_required(tmp_path: Path) -> None:
    with pytest.raises(ValueError):
        _export(tmp_path, consent=False)


def test_export_only_new_rows(tmp_path: Path) -> None:
    state = tmp_path / "state.json"
    first = _export(tmp_path, state=state)
    assert first["manifest"]["counts"]["signal_outcomes.jsonl"] == 2
    second = _export(tmp_path, state=state)
    assert second["manifest"]["counts"]["signal_outcomes.jsonl"] == 0


def test_merge_idempotent(tmp_path: Path) -> None:
    result = _export(tmp_path)
    target = tmp_path / "collection.db"
    first = contributions.merge_contribution(result["zip"], target_db=target)
    second = contributions.merge_contribution(result["zip"], target_db=target)
    assert first["inserted"] == 2
    assert second["inserted"] == 0
    with sqlite3.connect(target) as conn:
        assert conn.execute("SELECT COUNT(*) FROM signal_outcomes").fetchone()[0] == 2
        assert conn.execute("SELECT COUNT(*) FROM contributions").fetchone()[0] == 1


def test_merge_rejects_missing_consent(tmp_path: Path) -> None:
    result = _export(tmp_path)
    manifest = json.loads((Path(result["directory"]) / "manifest.json").read_text(encoding="utf-8"))
    manifest["consent"] = False
    (Path(result["directory"]) / "manifest.json").write_text(json.dumps(manifest), encoding="utf-8")
    with pytest.raises(ValueError):
        contributions.merge_contribution(Path(result["directory"]), target_db=tmp_path / "c.db")


def test_merge_dry_run(tmp_path: Path) -> None:
    result = _export(tmp_path)
    summary = contributions.merge_contribution(result["zip"], target_db=tmp_path / "c.db", dry_run=True)
    assert summary["signal_outcomes"] == 2
    assert not (tmp_path / "c.db").exists()
