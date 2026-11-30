"""Local SQLite store for daily OHLCV bars.

Research-only module: it never imports a broker, the execution engine or
secrets, and it performs no network I/O. Fetching lives in ``fetch_bars``
(added separately) and is injected by the caller.
"""

from __future__ import annotations

import logging
import sqlite3
from datetime import datetime, timezone
from pathlib import Path

import numpy as np
import pandas as pd

logger = logging.getLogger(__name__)

ROOT = Path(__file__).resolve().parents[2]
DEFAULT_DB_PATH = ROOT / "data" / "market_data.db"

_COLUMNS = ["open", "high", "low", "close", "volume"]


def _connect(db_path: str | Path = DEFAULT_DB_PATH) -> sqlite3.Connection:
    path = Path(db_path)
    path.parent.mkdir(parents=True, exist_ok=True)
    conn = sqlite3.connect(str(path))
    conn.row_factory = sqlite3.Row
    _create_tables(conn)
    return conn


def _create_tables(conn: sqlite3.Connection) -> None:
    conn.executescript(
        """
        CREATE TABLE IF NOT EXISTS bars (
          symbol TEXT NOT NULL,
          date TEXT NOT NULL,
          open REAL,
          high REAL,
          low REAL,
          close REAL,
          volume REAL,
          adjusted INTEGER NOT NULL DEFAULT 1,
          source TEXT NOT NULL,
          fetched_at TEXT NOT NULL,
          PRIMARY KEY (symbol, date)
        );
        CREATE INDEX IF NOT EXISTS idx_bars_date ON bars(date);
        CREATE INDEX IF NOT EXISTS idx_bars_symbol ON bars(symbol);
        """
    )
    conn.commit()


def upsert_bars(
    symbol: str,
    df: pd.DataFrame,
    source: str = "yfinance",
    adjusted: bool = True,
    db_path: str | Path = DEFAULT_DB_PATH,
) -> int:
    """Insert or refresh bars for ``symbol``. Returns the number of rows seen."""
    if df is None or df.empty:
        return 0

    frame = df.copy()
    if not isinstance(frame.index, pd.DatetimeIndex):
        frame.index = pd.to_datetime(frame.index)
    dates = [d.strftime("%Y-%m-%d") for d in frame.index]

    fetched_at = datetime.now(timezone.utc).isoformat()
    rows = []
    for date, (_, row) in zip(dates, frame.iterrows()):
        def _value(name: str) -> float | None:
            value = row.get(name)
            if value is None or (isinstance(value, float) and np.isnan(value)):
                return None
            return float(value)

        rows.append(
            (
                str(symbol).upper(),
                date,
                _value("open"),
                _value("high"),
                _value("low"),
                _value("close"),
                _value("volume"),
                int(bool(adjusted)),
                str(source),
                fetched_at,
            )
        )

    with _connect(db_path) as conn:
        placeholders = ",".join(["?"] * 10)
        conn.executemany(
            f"INSERT INTO bars (symbol,date,open,high,low,close,volume,"
            f"adjusted,source,fetched_at) VALUES ({placeholders}) "
            "ON CONFLICT(symbol,date) DO UPDATE SET "
            "open=excluded.open, high=excluded.high, low=excluded.low, "
            "close=excluded.close, volume=excluded.volume, "
            "adjusted=excluded.adjusted, source=excluded.source",
            rows,
        )
    logger.debug("price_store: %s — %d rows (%s)", symbol, len(rows), source)
    return len(rows)


def get_bars(
    symbol: str,
    start: str | None = None,
    end: str | None = None,
    db_path: str | Path = DEFAULT_DB_PATH,
) -> pd.DataFrame:
    """Read bars for ``symbol``; empty DataFrame (with schema) when missing."""
    clauses = ["symbol = ?"]
    params: list[object] = [str(symbol).upper()]
    if start:
        clauses.append("date >= ?")
        params.append(str(start))
    if end:
        clauses.append("date <= ?")
        params.append(str(end))
    sql = (
        "SELECT date, open, high, low, close, volume FROM bars WHERE "
        + " AND ".join(clauses)
        + " ORDER BY date"
    )
    with _connect(db_path) as conn:
        records = conn.execute(sql, params).fetchall()

    if not records:
        return pd.DataFrame(columns=_COLUMNS, index=pd.DatetimeIndex([], name="date"))

    data = {name: [r[name] for r in records] for name in _COLUMNS}
    index = pd.DatetimeIndex([r["date"] for r in records], name="date")
    return pd.DataFrame(data, index=index)


def missing_ranges(
    symbol: str,
    start: str,
    end: str,
    db_path: str | Path = DEFAULT_DB_PATH,
) -> list[tuple[str, str]]:
    """Return contiguous business-day gaps for ``symbol`` in ``[start, end]``."""
    expected = [d.strftime("%Y-%m-%d") for d in pd.bdate_range(start, end)]
    if not expected:
        return []
    with _connect(db_path) as conn:
        found = {
            r[0]
            for r in conn.execute(
                "SELECT date FROM bars WHERE symbol = ? AND date >= ? AND date <= ?",
                (str(symbol).upper(), str(start), str(end)),
            ).fetchall()
        }
    missing = [d for d in expected if d not in found]
    if not missing:
        return []

    ranges: list[tuple[str, str]] = []
    first = previous = missing[0]
    positions = {date: i for i, date in enumerate(expected)}
    for date in missing[1:]:
        if positions[date] == positions[previous] + 1:
            previous = date
            continue
        ranges.append((first, previous))
        first = previous = date
    ranges.append((first, previous))
    return ranges


def fetch_bars(symbol: str, start: str, end: str | None = None) -> pd.DataFrame:
    """Fetch raw daily OHLCV from yfinance.

    The import is lazy so this module stays network-free at import time.
    Failures degrade to an empty frame; callers decide whether to log or skip.
    ``Adj Close`` is intentionally ignored: raw OHLCV is stored with
    ``adjusted=False`` to avoid mixing adjusted close with unadjusted OHLC.
    """
    import yfinance as yf

    empty = pd.DataFrame(columns=_COLUMNS, index=pd.DatetimeIndex([], name="date"))
    try:
        raw = yf.Ticker(symbol).history(start=start, end=end, auto_adjust=False)
    except Exception as exc:  # network/format failure: degrade, never invent data
        logger.warning("price_store: fetch %s failed: %s", symbol, exc)
        return empty
    if raw is None or raw.empty:
        return empty

    frame = pd.DataFrame(index=pd.to_datetime(raw.index))
    for target, source in (("open", "Open"), ("high", "High"), ("low", "Low")):
        frame[target] = raw[source] if source in raw.columns else np.nan
    frame["close"] = raw["Close"] if "Close" in raw.columns else np.nan
    frame["volume"] = raw["Volume"] if "Volume" in raw.columns else np.nan
    frame.index.name = "date"
    frame.attrs["adjusted"] = False
    return frame


def freshness(
    symbol: str,
    db_path: str | Path = DEFAULT_DB_PATH,
) -> dict:
    """Summarise availability for ``symbol``."""
    with _connect(db_path) as conn:
        row = conn.execute(
            "SELECT COUNT(*) AS rows, MIN(date) AS first_date, "
            "MAX(date) AS last_date FROM bars WHERE symbol = ?",
            (str(symbol).upper(),),
        ).fetchone()
    count = int(row["rows"] or 0)
    first_date = row["first_date"]
    last_date = row["last_date"]
    stale_days: int | None = None
    if last_date:
        stale_days = (
            datetime.now(timezone.utc).date()
            - datetime.strptime(last_date, "%Y-%m-%d").date()
        ).days
    return {
        "symbol": str(symbol).upper(),
        "first_date": first_date,
        "last_date": last_date,
        "rows": count,
        "stale_days": stale_days,
    }
