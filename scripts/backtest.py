"""Advisory backtest research CLI — never places orders.

Usage:
  py -3.12 scripts/backtest.py run --config PATH --data PATH [--fx PATH] [--output DIR]
  py -3.12 scripts/backtest.py walkforward --config PATH
  py -3.12 scripts/backtest.py compare --config PATH

Reports are written to reports/backtest/ (gitignored).
"""

from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
if str(ROOT) not in sys.path:
    sys.path.insert(0, str(ROOT))

from investment_engine.backtesting import (  # noqa: E402
    BacktestEngine,
    compare,
    io,
    walkforward,
)

DEFAULT_FX = ROOT / "experimental" / "backtest" / "config" / "fx_rates.json"
DEFAULT_OUTPUT = ROOT / "reports" / "backtest"


def _config_hash(config_path: str) -> str:
    import hashlib

    path = Path(config_path)
    payload = path.read_bytes() if path.is_file() else config_path.encode("utf-8")
    return hashlib.sha256(payload).hexdigest()


def _normalize_result(result: dict, artifact_dir: str | None = None) -> dict:
    """Map any CLI artifact shape to the registry/tear-sheet contract."""
    out = dict(result)
    variants = out.get("all_metrics")
    if not isinstance(out.get("metrics"), dict) and isinstance(variants, dict):
        out["metrics"] = dict(variants.get("strategy") or {})
    if not isinstance(out.get("benchmark"), dict) and isinstance(variants, dict):
        benchmark = dict(variants.get("buy_and_hold") or variants.get("periodic_rebalance") or {})
        if benchmark:
            out["benchmark"] = benchmark
    if not isinstance(out.get("params"), dict) and isinstance(out.get("strategy_config"), dict):
        out["params"] = dict(out["strategy_config"])
    if artifact_dir:
        out["artifact_dir"] = artifact_dir
    return out


def _write_run_json(result: dict, output_dir: str) -> Path:
    out = Path(output_dir)
    out.mkdir(parents=True, exist_ok=True)
    suffix = str(result.get("run_id") or result.get("data_hash", ""))[:12] or "run"
    path = out / f"run_{suffix}.json"
    path.write_text(json.dumps(_normalize_result(result, str(out)), indent=2, default=str), encoding="utf-8")
    return path


def _cmd_run(args: argparse.Namespace) -> int:
    fx = args.fx or str(DEFAULT_FX)
    output = args.output or str(DEFAULT_OUTPUT)
    frame, meta = io.load_ohlcv(args.data, fx)
    engine = BacktestEngine(args.config, fx_config_path=fx)
    result = engine.run_and_write(frame, meta, output_dir=output)
    result["run_id"] = result.get("run_id") or str(meta.get("data_hash", ""))[:12]
    result["strategy_name"] = result.get("strategy_name") or Path(args.config).stem
    result["config_hash"] = _config_hash(args.config)
    result["data_hash"] = meta.get("data_hash", "")
    result["metrics"] = result.get("metrics_dict") or {}
    path = _write_run_json(result, output)
    print(f"backtest run: sharpe={result['metrics'].get('sharpe_ratio')} trades={result['metrics'].get('trade_count')}")
    print(f"run json: {path}")
    return 0


def _cmd_walkforward(args: argparse.Namespace) -> int:
    result = walkforward.run_walkforward(args.config, output_dir=args.output or str(DEFAULT_OUTPUT))
    print(f"walkforward: run_id={result.get('run_id')} folds={len(result.get('folds', []))}")
    return 0


def _cmd_compare(args: argparse.Namespace) -> int:
    output = args.output or str(DEFAULT_OUTPUT)
    result = compare.run_comparison(args.config, output_dir=output)
    path = _write_run_json(result, output)
    print(f"compare: run_id={result.get('run_id')} → {path}")
    return 0


def _cmd_report(args: argparse.Namespace) -> int:
    from investment_engine.backtesting import tear_sheet

    result = _normalize_result(json.loads(Path(args.run_json).read_text(encoding="utf-8")))
    out = Path(args.output or DEFAULT_OUTPUT)
    out.mkdir(parents=True, exist_ok=True)
    stem = Path(args.run_json).stem
    (out / f"{stem}.md").write_text(tear_sheet.render_markdown(result), encoding="utf-8")
    (out / f"{stem}.html").write_text(tear_sheet.render_html(result), encoding="utf-8")
    print(f"tear sheet: {out / (stem + '.md')} and {out / (stem + '.html')}")
    return 0


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="command", required=True)

    run = sub.add_parser("run", help="Run one strategy on local OHLCV CSV.")
    run.add_argument("--config", required=True)
    run.add_argument("--data", required=True)
    run.add_argument("--fx", default=None)
    run.add_argument("--output", default=None)
    run.set_defaults(func=_cmd_run)

    wf = sub.add_parser("walkforward", help="Run walk-forward validation.")
    wf.add_argument("--config", required=True)
    wf.add_argument("--output", default=None)
    wf.set_defaults(func=_cmd_walkforward)

    cmp = sub.add_parser("compare", help="Compare strategy with benchmarks.")
    cmp.add_argument("--config", required=True)
    cmp.add_argument("--output", default=None)
    cmp.set_defaults(func=_cmd_compare)

    rep = sub.add_parser("report", help="Render a Markdown/HTML tear sheet.")
    rep.add_argument("--run-json", required=True)
    rep.add_argument("--output", default=None)
    rep.set_defaults(func=_cmd_report)

    args = parser.parse_args(argv)
    return int(args.func(args))


if __name__ == "__main__":
    raise SystemExit(main())
