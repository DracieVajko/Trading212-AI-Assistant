"""CLI for managing manually tracked tickers in portfolio_config.json.

Usage:
    py -3.12 scripts/tickers.py add SYM [SYM ...]
    py -3.12 scripts/tickers.py remove SYM [SYM ...]
    py -3.12 scripts/tickers.py list

Manual tickers are stored at ``settings.discovery2.manual_tickers``. This tool
only edits that local (gitignored) config file: it never reads secret files and
never contacts a broker.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import sys
import tempfile
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parent.parent
CONFIG_PATH = ROOT / "portfolio_config.json"

SYMBOL_RE = re.compile(r"^[A-Z0-9][A-Z0-9._-]{0,15}$")
_DEFAULTS: dict[str, Any] = {
    "enabled": True,
    "shortlist_size": 8,
    "sector_etfs_enabled": True,
}
_SHORTLIST_PATH = ROOT / "data" / "day_trader" / "trader" / "discovery_shortlist.json"


def load_config() -> dict[str, Any]:
    """Load the config, materialising the discovery2 defaults in memory.

    An existing config that cannot be read, parsed, or has an unexpected shape
    is a hard error: silently resetting it would let the next save overwrite
    unrelated settings. Missing keys are fine; malformed existing data is not.
    """
    cfg: Any = {}
    if CONFIG_PATH.is_file():
        try:
            raw = CONFIG_PATH.read_text(encoding="utf-8")
        except OSError as exc:
            raise SystemExit(
                f"cannot read config {CONFIG_PATH}: {type(exc).__name__}; refusing to write"
            ) from exc
        try:
            cfg = json.loads(raw)
        except json.JSONDecodeError as exc:
            raise SystemExit(
                f"cannot parse config {CONFIG_PATH}: invalid JSON "
                f"(line {exc.lineno}, column {exc.colno}); refusing to write"
            ) from exc
        if not isinstance(cfg, dict):
            raise SystemExit(
                f"cannot use config {CONFIG_PATH}: top level must be a JSON object; "
                "refusing to write"
            )

    settings = cfg.get("settings")
    if settings is None:
        settings = {}
        cfg["settings"] = settings
    elif not isinstance(settings, dict):
        raise SystemExit(
            f"cannot use config {CONFIG_PATH}: 'settings' must be a JSON object; "
            "refusing to write"
        )

    discovery2 = settings.get("discovery2")
    if discovery2 is None:
        discovery2 = {}
        settings["discovery2"] = discovery2
    elif not isinstance(discovery2, dict):
        raise SystemExit(
            f"cannot use config {CONFIG_PATH}: 'settings.discovery2' must be a JSON object; "
            "refusing to write"
        )

    for key, value in _DEFAULTS.items():
        discovery2.setdefault(key, value)
    if not isinstance(discovery2.get("manual_tickers"), list):
        discovery2["manual_tickers"] = []
    return cfg


def save_config(cfg: dict[str, Any]) -> None:
    """Atomically write the config (temp file in the same directory + os.replace)."""
    CONFIG_PATH.parent.mkdir(parents=True, exist_ok=True)
    fd, tmp_name = tempfile.mkstemp(
        prefix=".tickers-", suffix=".tmp", dir=CONFIG_PATH.parent
    )
    try:
        with os.fdopen(fd, "w", encoding="utf-8") as fh:
            json.dump(cfg, fh, indent=2, ensure_ascii=False)
            fh.write("\n")
            fh.flush()
            os.fsync(fh.fileno())
        os.replace(tmp_name, CONFIG_PATH)
    except BaseException:
        try:
            os.unlink(tmp_name)
        except OSError:
            pass
        raise


def _normalise_symbols(symbols: list[str]) -> list[str]:
    """Uppercase/strip/dedupe symbols, rejecting invalid ones before any write."""
    out: list[str] = []
    for raw in symbols:
        sym = str(raw).strip().upper()
        if not SYMBOL_RE.fullmatch(sym):
            raise SystemExit(
                f"invalid ticker symbol: {raw!r} "
                "(expected 1-16 chars: letters/digits then letters/digits/._-)"
            )
        if sym not in out:
            out.append(sym)
    return out


def _print_manual(manual: list[str]) -> None:
    print(f"Manual tickers ({len(manual)}):")
    if manual:
        for sym in manual:
            print(f"  {sym}")
    else:
        print("  (none)")


def automatic_sources() -> list[str]:
    """Return automatic universe tickers via the existing discovery fetch.

    Only ``list`` calls this. The fetch is the pre-existing Wikipedia lookup in
    ``build_universe``; no broker is contacted and no secrets are read. Tests
    inject an empty list by monkeypatching this function.
    """
    # Invoked by path (``py -3.12 scripts/tickers.py list``), sys.path[0] is
    # scripts/ rather than the project root, so the production package cannot
    # be imported. Add the root once before the lazy import; importing as a
    # module (``-m scripts.tickers``) already has it and needs no change.
    root = str(ROOT)
    if root not in sys.path:
        sys.path.insert(0, root)
    from investment_engine.discovery.universe import build_universe

    return build_universe()


def cmd_add(args: argparse.Namespace) -> int:
    """Add symbols to the manual ticker list."""
    incoming = _normalise_symbols(args.symbols)
    if not incoming:
        raise SystemExit("add requires at least one symbol")

    cfg = load_config()
    manual: list[str] = cfg["settings"]["discovery2"]["manual_tickers"]
    for sym in incoming:
        if sym not in manual:
            manual.append(sym)
    save_config(cfg)
    _print_manual(manual)
    return 0


def cmd_remove(args: argparse.Namespace) -> int:
    """Remove symbols from the manual ticker list (reporting any not found)."""
    targets = _normalise_symbols(args.symbols)
    if not targets:
        raise SystemExit("remove requires at least one symbol")

    cfg = load_config()
    manual: list[str] = cfg["settings"]["discovery2"]["manual_tickers"]
    missing = [sym for sym in targets if sym not in manual]
    cfg["settings"]["discovery2"]["manual_tickers"] = [
        sym for sym in manual if sym not in targets
    ]
    save_config(cfg)
    _print_manual(cfg["settings"]["discovery2"]["manual_tickers"])
    for sym in missing:
        print(f"not found: {sym}")
    return 0


def cmd_list(args: argparse.Namespace) -> int:
    """Print manual tickers, automatic source counts and the last shortlist."""
    cfg = load_config()
    _print_manual(cfg["settings"]["discovery2"]["manual_tickers"])

    try:
        auto = automatic_sources()
    except Exception as exc:  # keep the CLI usable when the fetch is unavailable
        print(f"Automatic tickers: unavailable ({type(exc).__name__})")
    else:
        print(f"Automatic tickers ({len(auto)}): {', '.join(auto) if auto else '(none)'}")

    if _SHORTLIST_PATH.is_file():
        try:
            shortlist = json.loads(_SHORTLIST_PATH.read_text(encoding="utf-8"))
            print(f"Last shortlist: {_SHORTLIST_PATH}")
            print(f"  generated_at: {shortlist.get('generated_at', 'unknown')}")
            print(f"  size: {shortlist.get('size', 'unknown')}")
        except (json.JSONDecodeError, OSError):
            print(f"Last shortlist: {_SHORTLIST_PATH} (unreadable)")
    return 0


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description="Manage manually tracked tickers (portfolio_config.json)."
    )
    sub = parser.add_subparsers(dest="command", required=True)
    p_add = sub.add_parser("add", help="add one or more ticker symbols")
    p_add.add_argument("symbols", nargs="+", help="ticker symbols, e.g. EXI2.DE pdd")
    p_remove = sub.add_parser("remove", help="remove one or more ticker symbols")
    p_remove.add_argument("symbols", nargs="+", help="ticker symbols to remove")
    sub.add_parser("list", help="show manual tickers and automatic source counts")

    args = parser.parse_args(argv)
    if args.command == "add":
        return cmd_add(args)
    if args.command == "remove":
        return cmd_remove(args)
    if args.command == "list":
        return cmd_list(args)
    return 2


if __name__ == "__main__":
    raise SystemExit(main())
