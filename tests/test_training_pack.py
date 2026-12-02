"""Tests for sanitized training-pack export/import (offline)."""

from __future__ import annotations

import json
import sqlite3
from pathlib import Path

import pytest

from investment_engine import storage
from investment_engine.product import training_pack


def _signals_db(tmp_path: Path) -> Path:
    db = tmp_path / "signals.db"
    conn = storage._connect(str(db))
    for sid, ticker in ((1, "AAPL"), (2, "MSFT")):
        conn.execute(
            "INSERT INTO trade_signals (id,run_id,ticker,signal_type,score,source,timestamp,metadata_json) "
            "VALUES (?,?,?,?,?,?,?,?)",
            (sid, "run", ticker, "momentum", 0.8, "engine", "2024-01-02T10:00:00", "{}"),
        )
        conn.execute(
            "INSERT INTO signal_outcomes (signal_id,horizon_days,actual_return,"
            "benchmark_return,excess_return,status) VALUES (?,?,?,?,?,'ok')",
            (sid, 1, 0.02, 0.01, 0.01),
        )
    conn.commit()
    conn.close()
    return db


def test_export_creates_sanitized_pack(tmp_path: Path) -> None:
    signals = _signals_db(tmp_path)
    result = training_pack.export_pack(
        tmp_path / "pack", signals_db=signals,
        decisions_jsonl=tmp_path / "none.jsonl",
        scores_jsonl=tmp_path / "none.jsonl",
        research_db=tmp_path / "none.db",
    )
    manifest = result["manifest"]
    assert manifest["schema_version"] == training_pack.SCHEMA_VERSION
    assert manifest["counts"]["signal_outcomes.jsonl"] == 2
    text = (tmp_path / "pack" / "signal_outcomes.jsonl").read_text(encoding="utf-8")
    assert "run_id" not in text
    assert "metadata_json" not in text
    assert "T212_" not in text


def test_import_is_idempotent(tmp_path: Path) -> None:
    signals = _signals_db(tmp_path)
    result = training_pack.export_pack(
        tmp_path / "pack", signals_db=signals,
        decisions_jsonl=tmp_path / "none.jsonl",
        scores_jsonl=tmp_path / "none.jsonl",
        research_db=tmp_path / "none.db",
    )
    target = tmp_path / "training_pack.db"
    first = training_pack.import_pack(result["zip"], target_db=target)
    second = training_pack.import_pack(result["zip"], target_db=target)
    assert first["inserted"] == 2
    assert second["inserted"] == 0
    with sqlite3.connect(target) as conn:
        assert conn.execute("SELECT COUNT(*) FROM signal_outcomes").fetchone()[0] == 2


def test_forbidden_token_rejected(tmp_path: Path) -> None:
    db = tmp_path / "signals.db"
    conn = storage._connect(str(db))
    conn.execute(
        "INSERT INTO trade_signals (id,run_id,ticker,signal_type,score,source,timestamp) "
        "VALUES (1,'run','C:\\\\secret','momentum',0.8,'engine','2024-01-02T10:00:00')"
    )
    conn.execute(
        "INSERT INTO signal_outcomes (signal_id,horizon_days,actual_return,status) "
        "VALUES (1,1,0.01,'ok')"
    )
    conn.commit()
    conn.close()
    with pytest.raises(ValueError):
        training_pack.export_pack(tmp_path / "pack", signals_db=db)


def test_checksum_mismatch_rejected(tmp_path: Path) -> None:
    signals = _signals_db(tmp_path)
    result = training_pack.export_pack(
        tmp_path / "pack", signals_db=signals,
        decisions_jsonl=tmp_path / "none.jsonl",
        scores_jsonl=tmp_path / "none.jsonl",
        research_db=tmp_path / "none.db",
    )
    target = tmp_path / "training_pack.db"
    import zipfile
    bad = tmp_path / "bad.zip"
    with zipfile.ZipFile(result["zip"]) as src, zipfile.ZipFile(bad, "w") as dst:
        for name in src.namelist():
            data = src.read(name)
            if name == "signal_outcomes.jsonl":
                data = data + b"\n{}\n"
            dst.writestr(name, data)
    with pytest.raises(ValueError):
        training_pack.import_pack(bad, target_db=target)


def test_scorecard_includes_pack(tmp_path: Path) -> None:
    from investment_engine.research import signal_scorecard

    signals = _signals_db(tmp_path)
    result = training_pack.export_pack(
        tmp_path / "pack", signals_db=signals,
        decisions_jsonl=tmp_path / "none.jsonl",
        scores_jsonl=tmp_path / "none.jsonl",
        research_db=tmp_path / "none.db",
    )
    target = tmp_path / "training_pack.db"
    training_pack.import_pack(result["zip"], target_db=target)
    card = signal_scorecard.compute_scorecard(signals, horizons=(1,), training_db=target)
    assert card["total_signals"] >= 2
    assert card["horizons"]["1"]["count"] == 4
