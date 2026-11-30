"""The RL sandbox skeleton must stay dependency-free and isolated."""

from __future__ import annotations

import importlib.util
from pathlib import Path


def test_skeleton_imports_without_heavy_deps() -> None:
    spec = importlib.util.spec_from_file_location(
        "rl_skeleton", Path("experimental/rl/skeleton.py")
    )
    assert spec is not None and spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    assert module.describe_experiment()["live"] == "never - advisory research only"


def test_skeleton_does_not_import_production_or_heavy() -> None:
    source = Path("experimental/rl/skeleton.py").read_text(encoding="utf-8")
    for forbidden in ("tensorflow", "ray", "gym", "tensortrade", "investment_engine"):
        assert forbidden not in source
