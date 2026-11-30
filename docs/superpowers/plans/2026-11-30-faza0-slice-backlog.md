# Fáza 0 — Slice backlog (execution-ready)

Dátum: 2026-11-30
Stav: **návrh na schválenie** — žiadny kód sa nemení.
Rodičovský plán: `docs/superpowers/plans/2026-11-30-ai-invest-reference-plan.md`
Cieľ: dať pripravené, malé, overiteľné kroky, ktoré sa dajú vykonávať
jeden po druhom (worker model), bez zmien v produkcii.

---

## 0. Pravidlá pre každý slice

- **RED → GREEN → REFACTOR**: test napíš prvý, nech zlyhá, potom implementuj.
- **Žiadny network v testoch** (mock alebo fixture).
- **Žiadne secrets, žiadne broker objednávky** v testoch.
- **Žiadny nový dependency** vo Fáze 0.
- **Jeden slice = jeden commit** (po súhlase) + scoped review.
- **Modulové hranice:** `research/*` nesmie importovať broker/exekúciu/secrets.
- **DB cesty** sú vždy parametrizovateľné (default `data/market_data.db`).
- **Rollback** je vždy: zmazať nové súbory + DB (gitignored), žiadny vplyv
  na produkčnú pipeline.

---

## 1. Poradie slice-ov (závislosti)

```
S0.1  Price store schema + modul (pure DB, no network)
  │
  ├── S0.2  yfinance fetch adapter + backfill script
  │
  └── S0.3  Signal outcomes (pure funkcie, fixtures)
        │
        └── S0.4  Score signals CLI + idempotent DB write
              │
              └── S0.5  Data dictionary doc
                    │
                    └── S0.6  ADR: osud vectorbt engine
```

S0.1 a S0.3 sú nezávislé a môžu ísť paralelne.
S0.2 závisí od S0.1.
S0.4 závisí od S0.1 + S0.3.
S0.5 a S0.6 sú dokumentačné, nezávislé, môžu ísť kedykoľvek.

---

## 2. S0.1 — Price store schema + modul

**Cieľ:** lokálna SQLite `bars` tabuľka s inkrementálnym upsertom a
čítaním, bez networku.

**Súbory:**
- NOVÝ: `investment_engine/research/price_store.py`
- NOVÝ: `tests/test_price_store.py`

**Rozhranie (presné signatúry):**
```python
def _connect(db_path: str | Path = DEFAULT_DB_PATH) -> sqlite3.Connection
def _create_tables(conn: sqlite3.Connection) -> None
def upsert_bars(symbol: str, df: pd.DataFrame, source: str = "yfinance",
                adjusted: bool = True, db_path: str | Path = DEFAULT_DB_PATH) -> int
def get_bars(symbol: str, start: str | None = None, end: str | None = None,
             db_path: str | Path = DEFAULT_DB_PATH) -> pd.DataFrame
def missing_ranges(symbol: str, start: str, end: str,
                   db_path: str | Path = DEFAULT_DB_PATH) -> list[tuple[str, str]]
def freshness(symbol: str, db_path: str | Path = DEFAULT_DB_PATH) -> dict
```

**Schéma:**
```sql
CREATE TABLE IF NOT EXISTS bars (
  symbol TEXT NOT NULL,
  date TEXT NOT NULL,
  open REAL, high REAL, low REAL, close REAL, volume REAL,
  adjusted INTEGER NOT NULL DEFAULT 1,
  source TEXT NOT NULL,
  fetched_at TEXT NOT NULL,
  PRIMARY KEY (symbol, date)
);
CREATE INDEX IF NOT EXISTS idx_bars_date ON bars(date);
CREATE INDEX IF NOT EXISTS idx_bars_symbol ON bars(symbol);
```

**Implementačné pravidlá:**
- `DEFAULT_DB_PATH = ROOT / "data" / "market_data.db"` (ROOT = parents[2]).
- `upsert_bars` používa `INSERT ... ON CONFLICT(symbol,date) DO UPDATE`
  (SQLite 3.24+), ale nechá starší `fetched_at` pri konflikte (loguj).
- `get_bars` vracia DataFrame s indexom `date` (datetime), stĺpce
  `open,high,low,close,volume`, zoradené vzostupne.
- `missing_ranges` vráti zoznam `(start,end)` pre chýbajúce obchodné dni
  v rozsahu (použi `pd.bdate_range`).
- `freshness` vráti `{"symbol", "first_date", "last_date", "rows",
  "stale_days"}`.
- Nikdy nevymýšľaj chýbajúce bary.

**Testy (RED first):**
- `test_upsert_idempotent`: upsert 2× → rovnaký počet riadkov.
- `test_get_bars_order`: vráti správne poradie a stĺpce.
- `test_missing_ranges_gap`: po diere vráti rozsah.
- `test_missing_ranges_empty`: žiadna diera → `[]`.
- `test_freshness_empty`: neexistujúci symbol → `rows=0`.
- `test_adjusted_flag_preserved`.
- `test_no_network`: monkeypatch `yfinance` a `requests` → ImportError/AssertionError
  pri importe modulu (modul ich nesmie importovať).

**Akceptácia:** všetky testy zelené; `py -3.12 -m pytest tests/test_price_store.py -q`
prehodí < 2 s; žiadny network.

**Odhad:** 0,5 dňa.

---

## 3. S0.2 — yfinance fetch adapter + backfill

**Cieľ:** stiahnuť OHLCV cez yfinance a uložiť do price store; jednorazový
backfill skript.

**Súbory:**
- UPRAVIŤ: `investment_engine/research/price_store.py` (pridať `fetch_bars`)
- NOVÝ: `scripts/backfill_prices.py`
- UPRAVIŤ: `tests/test_price_store.py` (pridať fetch testy)

**Rozhranie:**
```python
def fetch_bars(symbol: str, start: str, end: str | None = None) -> pd.DataFrame
```
- použije `yf.Ticker(symbol).history(start=..., end=..., auto_adjust=False)`,
- mapuje `Adj Close` → `adjusted` stĺpec v DF (alebo flag),
- pri prázdnom výsledku vráti prázdny DataFrame (žiadna výnimka),
- pri výnimke loguje a vráti prázdny DataFrame.

`scripts/backfill_prices.py`:
```
py -3.12 scripts/backfill_prices.py --symbols AAPL MSFT --start 2024-01-01
py -3.12 scripts/backfill_prices.py --from-universe --start 2024-01-01
```
- `--from-universe` načíta tickery z `build_tracked_universe` (len ak config existuje).
- vypíše počet uložených riadkov a chyby.

**Testy (RED first):**
- `test_fetch_bars_mocked`: monkeypatch `yfinance.Ticker` → overí volanie a mapovanie.
- `test_fetch_bars_empty`: prázdna history → prázdny DF, žiadna výnimka.
- `test_fetch_bars_exception`: výnimka → prázdny DF + log.

**Akceptácia:** backfill 5 symbolov prejde na reálnej sieti (manuálne);
testy zelené a offline.

**Odhad:** 0,5 dňa.

---

## 4. S0.3 — Signal outcomes (pure funkcie)

**Cieľ:** vypočítať forward return a benchmark excess pre jeden signál.

**Súbory:**
- NOVÝ: `investment_engine/research/outcomes.py`
- NOVÝ: `tests/test_outcomes.py`

**Rozhranie:**
```python
def forward_return(bars: pd.DataFrame, as_of: str | pd.Timestamp,
                   horizon_days: int, entry: str = "next_open") -> float | None
def benchmark_return(bars: pd.DataFrame, as_of: str | pd.Timestamp,
                     horizon_days: int) -> float | None
def score_signal(signal: dict, bars: pd.DataFrame,
                 benchmark_bars: pd.DataFrame,
                 horizons: tuple[int, ...] = (1, 5, 20)) -> list[dict]
```

**Pravidlá:**
- `forward_return`: výnos od `next_open` (alebo `close` ak `next_open` nie je
  k dispozícii) po `close` za `horizon_days` obchodných dní.
- Ak chýba cena → `None`, nikdy nevymýšľaj.
- `score_signal` vráti zoznam dictov:
  `{"signal_id", "horizon_days", "actual_return", "benchmark_return",
  "excess", "status"}` kde `status` ∈ {`ok`, `missing_data`,
  `missing_benchmark`}.
- Žiadny import DB alebo broker.

**Testy (RED first):**
- `test_forward_return_basic`: jednoduché ceny → očakávaný výnos.
- `test_forward_return_missing`: chýbajúci deň → `None`.
- `test_benchmark_return_basic`.
- `test_score_signal_ok`: vráti 3 riadky pre (1,5,20).
- `test_score_signal_missing_data`: status `missing_data`.
- `test_no_network`: modul neimportuje yfinance/requests.

**Akceptácia:** čisté funkcie, 100 % pokrytie vetiev, žiadny network.

**Odhad:** 0,5 dňa.

---

## 5. S0.4 — Score signals CLI + idempotent DB write

**Cieľ:** skript, ktorý prejde neskórované signály a zapíše outcomes.

**Súbory:**
- NOVÝ: `scripts/score_signals.py`
- UPRAVIŤ: `investment_engine/storage.py` (pridať `store_signal_outcome`,
  migráciu `signal_outcomes` + `status` stĺpec)
- NOVÝ/UPRAVIŤ: `tests/test_score_signals.py`

**CLI:**
```
py -3.12 scripts/score_signals.py [--horizons 1,5,20] [--benchmark SPY]
                                    [--limit N] [--dry-run]
```

**Správanie:**
- načíta neskórované `trade_signals` z `data/portfolio_signals.db`,
- pre každý signal načíta bary z `market_data.db` (alebo fetchne cez
  price_store),
- zapíše `signal_outcomes(signal_id, horizon_days, actual_return,
  benchmark_return, excess, status, computed_at)`,
- idempotencia: `UNIQUE(signal_id, horizon_days)`; existujúce preskoč,
- `--dry-run` nezapisuje, len vypíše súhrn,
- chýbajúce ceny → `status='missing_data'`, `NULL` výnosy.

**Migrácia `signal_outcomes`:**
```sql
ALTER TABLE signal_outcomes ADD COLUMN status TEXT DEFAULT 'ok';
```
(ak stĺpec už existuje, preskočiť — SQLite vyhodí chybu, zachytiť).

**Testy (RED first):**
- `test_score_one_signal`: tmp DB s 1 signálom + bary → 3 outcomes.
- `test_idempotent`: druhý beh nepridá riadky.
- `test_missing_data`: status `missing_data`, `NULL` výnosy.
- `test_dry_run`: žiadny zápis.
- `test_limit`: spracuje len N.
- `test_offline`: žiadny network (mock price_store).

**Akceptácia:** 7 000 signálov sa oboduje na fixture; re-run idempotentný;
report ukáže počet `missing_data`.

**Odhad:** 0,5–1 deň.

---

## 6. S0.5 — Data dictionary doc

**Cieľ:** jeden dokument, ktorý opisuje všetky lokálne DB.

**Súbory:**
- NOVÝ: `docs/data_dictionary.md`

**Obsah:** schéma a účel pre:
- `data/market_data.db` (`bars`)
- `data/portfolio_signals.db` (`trade_signals`, `signal_outcomes`)
- `history/history.db` (`trades`, `decisions`)
- `data/research.db` (plánované: `runs`, `experiments`, ...)

Pre každú tabuľku: stĺpce, typy, PK/FK, kto zapisuje, kto číta, retention.

**Akceptácia:** dokument prejde review; žiadne secrets ani absolútne cesty.

**Odhad:** 0,5 dňa.

---

## 7. S0.6 — ADR: osud vectorbt engine

**Cieľ:** rozhodnúť a zdokumentovať, čo s mŕtvym `backtesting/backtest_engine.py`.

**Súbory:**
- NOVÝ: `docs/decisions/2026-11-30-vectorbt-engine-fate.md`

**Obsah:**
- Stav: mŕtvy kód, `vectorbt` nie je nainštalovaný, nikto ho neimportuje.
- Možnosti: (a) archivovať do `docs/archive/`, (b) zmazať, (c) označiť legacy.
- Odporúčanie: archivovať (bezpečnejšie), po schválení odstrániť z balíčka.
- Rollback: obnoviť zo gitu.

**Akceptácia:** rozhodnutie zapísané; žiadna zmena kódu v tomto slice.

**Odhad:** 0,25 dňa.

---

## 8. Interface contracts (medzi modulmi)

| Producent | Spotrebiteľ | Kontrakt |
|---|---|---|
| `price_store.get_bars` | `outcomes.score_signal` | DataFrame s indexom `date`, stĺpce OHLCV |
| `price_store.get_bars` | `scripts/score_signals` | rovnaký |
| `outcomes.score_signal` | `scripts/score_signals` | `list[dict]` s `status` |
| `storage.store_signal_outcome` | `scripts/score_signals` | idempotentný zápis |

Žiadny modul vo Fáze 0 neimportuje broker/exekúciu/secrets.

---

## 9. Fáza 1 — high-level (na neskôr)

Detailný slice backlog pre Fázu 1 sa spracuje až po dokončení Fázy 0.
Odhadované slices:

- P1.1 Povýšenie sandbox modulov do `investment_engine/backtesting`.
- P1.2 Tenký wrapper v `experimental/backtest`.
- P1.3 Aktualizácia importov a testov.
- P1.4 CLI `scripts/backtest.py` (run / walkforward / compare).
- P1.5 Experiment registry schéma + `scripts/experiments.py`.
- P1.6 Tear sheet generátor.
- P1.7 Rozhodnutie o umiestnení sandbox testov.

Každý s rovnakou štruktúrou (súbory, rozhranie, testy, akceptácia).

---

## 10. Čo NIE je vo Fáze 0

- Žiadne zmeny v `day_trader`, `discovery`, `execution`, `guard`, `ledger`.
- Žiadne nové config kľúče.
- Žiadny rebalance, žiadne objednávky.
- Žiadne nové dependency.
- Žiadna zmena v `vendor/`.

---

## 11. Otvorené otázky pred štartom

1. Súhlasíš s poradím slice-ov (S0.1 → S0.4, S0.3 paralelne)?
2. Je `data/market_data.db` správne miesto, alebo preferuješ
   `data/cache/prices.sqlite`?
3. Má backfill bežať manuálne, alebo ho napojíme do existujúceho
   `run_automated.bat` neskôr (Fáza 2+)?
4. Chceš task briefy (ako v Discovery 2) pre každý slice, alebo stačí
   tento backlog?
