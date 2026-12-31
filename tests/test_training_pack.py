"""Tests for sanitized training-pack export/import (offline)."""

from __future__ import annotations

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


def test_import_cli_merges_multiple_packs(tmp_path: Path, monkeypatch) -> None:
    from scripts import import_training_pack as import_cli

    calls = []

    def fake_import(pack, target_db=None, dry_run=False, license_path=None):
        calls.append((pack, str(target_db)))
        return {"pack_version": "v1", "signal_outcomes": 1, "trade_scores": 0,
                "decision_outcomes": 0, "strategy_runs": 0, "inserted": 1,
                "dry_run": dry_run}

    monkeypatch.setattr(import_cli, "import_pack", fake_import)
    db = tmp_path / "training_pack.db"
    assert import_cli.main(["--pack", "a.zip", "b.zip", "--db", str(db)]) == 0
    assert [c[0] for c in calls] == ["a.zip", "b.zip"]
    assert all(c[1] == str(db) for c in calls)


def test_zip_unpacks_to_app_temp_and_is_removed_on_error(tmp_path: Path, monkeypatch) -> None:
    import tempfile
    import zipfile

    fake_temp = tmp_path / "systemp"
    fake_temp.mkdir()
    monkeypatch.setattr(tempfile, "tempdir", str(fake_temp))
    bad = tmp_path / "user" / "nomanifest.zip"
    bad.parent.mkdir()
    with zipfile.ZipFile(bad, "w") as archive:
        archive.writestr("readme.txt", "x")
    keep = tmp_path / "user" / "nomanifest_unpacked"
    keep.mkdir()
    (keep / "mine.txt").write_text("user file", encoding="utf-8")
    seen: list[str] = []
    real_mkdtemp = tempfile.mkdtemp

    def spy(*args, **kwargs):
        path = real_mkdtemp(*args, **kwargs)
        seen.append(path)
        return path

    monkeypatch.setattr(tempfile, "mkdtemp", spy)
    with pytest.raises(ValueError):
        training_pack.import_pack(bad, target_db=tmp_path / "t.db")
    assert seen and Path(seen[0]).name.startswith("portfolio-pack-")
    assert list(fake_temp.iterdir()) == []
    assert (keep / "mine.txt").is_file()
