"""Manage the permanent watchlist in the local config (no broker, no secrets).

Usage:
  py -3.12 scripts/watch.py list
  py -3.12 scripts/watch.py add AAPL MSFT
  py -3.12 scripts/watch.py remove MSFT
"""

from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def _load(path: Path) -> dict:
    if not path.is_file():
        return {}
    data = json.loads(path.read_text(encoding="utf-8"))
    if not isinstance(data, dict):
        raise ValueError("config must be a JSON object")
    return data


def _save(path: Path, data: dict) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    tmp = path.with_suffix(path.suffix + ".tmp")
    tmp.write_text(json.dumps(data, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    tmp.replace(path)


def _tickers(config: dict) -> list[str]:
    """Read the watchlist from either shape: a plain list or {manual_tickers}."""
    settings = config.setdefault("settings", {})
    watch = settings.get("watchlist")
    if watch is None:
        settings["watchlist"] = []
        return []
    if isinstance(watch, list):
        return [str(v).strip().upper() for v in watch if str(v).strip()]
    if isinstance(watch, dict):
        values = watch.get("manual_tickers")
        if values is None:
            return []
        if not isinstance(values, list):
            raise ValueError("settings.watchlist.manual_tickers must be a list")
        return [str(v).strip().upper() for v in values if str(v).strip()]
    raise ValueError("settings.watchlist must be a list or an object")


def _store_tickers(config: dict, tickers: list[str]) -> None:
    """Write back in the shape the config already uses."""
    settings = config.setdefault("settings", {})
    if isinstance(settings.get("watchlist"), dict):
        settings["watchlist"]["manual_tickers"] = tickers
    else:
        settings["watchlist"] = tickers


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--config", default=str(ROOT / "portfolio_config.json"))
    sub = parser.add_subparsers(dest="command", required=True)
    sub.add_parser("list")
    add = sub.add_parser("add")
    add.add_argument("symbols", nargs="+")
    remove = sub.add_parser("remove")
    remove.add_argument("symbols", nargs="+")
    args = parser.parse_args(argv)

    path = Path(args.config)
    try:
        config = _load(path)
        tickers = _tickers(config)
        if args.command == "add":
            for symbol in args.symbols:
                value = str(symbol).strip().upper()
                if value and value not in tickers:
                    tickers.append(value)
        elif args.command == "remove":
            drop = {str(s).strip().upper() for s in args.symbols}
            tickers = [t for t in tickers if t not in drop]
        _store_tickers(config, tickers)
    except (ValueError, OSError) as exc:
        print(f"watch: {exc}", file=sys.stderr)
        return 1

    if args.command != "list":
        _save(path, config)
    print("\n".join(tickers) if tickers else "(no watch tickers)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
