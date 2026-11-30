"""Tests for the ML baseline CLI (disabled by default)."""

from __future__ import annotations

import os

import pytest

from scripts import ml_baseline as cli


def test_refusal_without_env(monkeypatch, tmp_path) -> None:
    monkeypatch.delenv("ML_BASELINE_ENABLED", raising=False)
    code = cli.main(["--features", "f.csv", "--labels", "l.csv", "--output", str(tmp_path / "out.md")])
    assert code == 1


def test_dispatch_with_env(monkeypatch, tmp_path) -> None:
    monkeypatch.setenv("ML_BASELINE_ENABLED", "1")

    def fake(features, labels, output):
        Path = __import__("pathlib").Path
        Path(output).write_text("ok", encoding="utf-8")
        return 0

    monkeypatch.setattr(cli, "_run", fake)
    out = tmp_path / "out.md"
    code = cli.main(["--features", "f.csv", "--labels", "l.csv", "--output", str(out)])
    assert code == 0
    assert out.read_text() == "ok"


def test_offline(monkeypatch, tmp_path) -> None:
    import builtins

    monkeypatch.setenv("ML_BASELINE_ENABLED", "1")
    real_import = builtins.__import__

    def blocked(name, *args, **kwargs):
        if name.startswith(("yfinance", "requests")):
            raise AssertionError("network import")
        return real_import(name, *args, **kwargs)

    builtins.__import__ = blocked
    try:
        # _run is patched to avoid heavy work
        monkeypatch.setattr(cli, "_run", lambda *a, **k: 0)
        code = cli.main(["--features", "f.csv", "--labels", "l.csv", "--output", str(tmp_path / "out.md")])
    finally:
        builtins.__import__ = real_import
    assert code == 0
