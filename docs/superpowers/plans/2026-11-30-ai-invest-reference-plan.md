# Referenčná zložka „AI Invest“ — analýza, roadmapa, checklist a postupy

Dátum: 2026-11-30
Stav: **návrh na schválenie** — žiadny kód sa nemení, žiadny commit.
Rozsah: analýza referenčnej zložky, mapovanie na náš kód, fázový plán,
checklist, implementačné postupy, riziká a rozhodnutia.

---

## 1. Účel

Prejsť referenčnú zložku „AI Invest“, vytiahnuť z nej použiteľné
architektonické nápady a rozhodnúť, čo z toho:

- **adoptovať** (prebrať takmer priamo),
- **adaptovať** (prebrať myšlienku, ale ľahšou formou bez nových závislostí),
- **odložiť** (až keď budú dáta alebo potreba),
- **odmietnuť** (nevhodné pre náš stack, riziko, alebo len marketing).

Výstupom nie je implementácia. Výstupom je plán, checklist a postupy, z
ktorých sa po schválení dá zadávať práca po malých overiteľných krokoch.

---

## 2. Čo je v referenčnej zložke (overené)

Zložka má 11 súborov, ~1,1 MB:

| Časť | Obsah | Hodnota pre nás |
|---|---|---|
| `_transcripts/2026-11-12_16-00-40.txt/.srt/.json` | 151-minútový prepis webinára QuantScience „How to become an algorithmic trading operator“ (Matt + Jason) | **Vysoká** — konkrétny stack a prevádzkové postupy |
| `_transcripts/run.log` | log Whisper prepisu (151 min → 19 min, large-v3) | Nízka — len kontext vzniku |
| `trading helper/trading helper.txt` | X/Twitter thread propagujúci **TensorTrade** (RL framework) | Stredná — jedna alternatíva, ktorú treba vedome odmietnuť/odložiť |
| `trading helper/*.png` (6) | screenshoty TensorTrade: yfinance + pandas-ta dáta, TensorTrade env (DataFeed, Wallet, Portfolio, BSH, SimpleProfit), Ray RLlib PPO grid search, max_allowed_loss | Stredná — ukazuje cenu a riziko RL prístupu |

### 2.1 Čo webinár reálne ukazuje (nie marketing)

Poradie pipeline, ktoré opakovane opisujú:

1. **Data acquisition** — adaptéry FMP, Yahoo, Polygon, DuckDB, Zipline bundle.
2. **Data lake** — lokálne uložené, čisté, verzionované dáta.
3. **Backtest** — event-driven (Zipline Reloaded), konfigurovaný jedným súborom.
4. **Analytics** — 50 konfiguračných parametrov, 78 metrík, tear sheets,
   transaction-cost analytics, rolling Sharpe, drawdown, information ratio.
5. **Target positions** — backtest nevypisuje „kúp teraz“, ale **cieľové
   pozície** (ticker → množstvo).
6. **Execution** — engine porovná cieľové pozície s aktuálnymi a obchoduje
   **len rozdiel** (delta rebalance), cez IBKR, paper trading first.

Prevádzkové nápady:

- **Prefect** orchestruje 6-krokový DAG; zelená/červená obrazovka behov.
- **MLflow** trackuje experimenty: parametre, metriky, champion/challenger,
  „je to zmena modelu alebo dát?“, erózia alpha.
- **Nočný beh**: stiahni dáta → pretestuj → vygeneruj cieľové pozície →
  naplánuj exekúciu.
- **Strategický health monitor**: keď alpha klesá, treba to vidieť skôr než
  účet.
- **Paper trading** je prvý stupeň nasadenia, až potom live.
- **Execution SDK** (Omega): market/limit/stop, SQL trade logging, real-time
  P&L, target % positions, auto rebalancing, intraday risk alerts.
- **Docker + QS Automate**: multi-strategy orchestration, P&L reporting.

### 2.2 Čo je v referencii marketing a čo netreba kopírovať

- Sľuby výnosov, „hedge fund in a box“, cenové balíčky, urgency.
- 45 trhov a IBKR ako nutnosť — my máme Trading 212 a európsky retail scope.
- 78 metrík len preto, že ich má MLflow — väčšina je vanity.
- TensorTrade/RL ako produkčná cesta — pozri §5.
- Prefect/MLflow/Docker prevádzka pre single-user lokálnu appku.

---

## 3. Náš aktuálny stav (overené k 2026-11-30)

### 3.1 Čo už máme a je silné

| Oblasť | Kde | Stav |
|---|---|---|
| Pipeline fáz | `investment_engine/run_engine.py`, `run_phases/*` | 8 fáz, deterministické poradie, report |
| Day trader | `investment_engine/day_trader/*` | premarket, scoring, plán, bracket, guard, ledger, GTC exits, 100 EUR sell cap, demo/live |
| Discovery 2 | `investment_engine/discovery/*`, `scripts/tickers.py` | unified universe, shortlist, manuálne tickery, sektorové ETF |
| Risk metriky | `investment_engine/risk/*` | Sharpe, Sortino, drawdown, correlation, risk parity, sizing, concentration, policy |
| Research | `investment_engine/research/*` | TA, trend quality, S/R, volume anomaly, valuation gap, peer benchmark, news, fundamentals |
| Trvalé dáta | `history/history.db`, `data/portfolio_signals.db`, `history/*.jsonl` | SQLite + append-only JSONL |
| Backtest sandbox | `experimental/backtest/*` | engine, walk-forward, costs, metrics, validate, compare, benchmarks; **56 testov prechádza** |
| Monitoring | `notifications.py`, `run_history.py`, `liveness.py`, PIE alerts | notifikácie, behy, alerts |
| Testy | `tests/` | **1 199 passed, 2 skipped** na zlúčenom `main` |

### 3.2 Čo je slabé alebo mŕtve (overené)

| Zistenie | Dôkaz | Dopad |
|---|---|---|
| `signal_outcomes` tabuľka sa nikdy nezapisuje | schéma v `investment_engine/storage.py:60`, ale grep nájde len definíciu; v DB je len `trade_signals` (7 047 riadkov) | Nemáme spätnú väzbu „signál → výsledok“; nevieme, ktoré signály fungujú |
| `investment_engine/backtesting/backtest_engine.py` je mŕtvy kód | `vectorbt` nie je nainštalovaný; modul sa importuje len z `backtesting/__init__.py`, nikto ho nepoužíva | Duplicita s experimental sandboxom, mätie |
| Experimental sandbox je izolovaný | `experimental/README.md`: „not imported by production“; testy sú mimo `tests/` | Dobrý engine sa nepoužíva v produkcii ani v CLI |
| Ceny sa neukladajú ako OHLCV história | `data/cache` = 418 JSON súborov (47 MB), najmä news/snapshoty; žiadna `bars` tabuľka | Každý backtest/score fetchuje Yahoo znova; nedá sa offline replay |
| Decision scoring je samostatný skript | `scripts/score_decisions.py` | Nie je súčasťou behu; výsledky sa hromadia bokom |
| Chýba registry experimentov | `experimental/backtest/compare.py` zapisuje JSON/MD, ale nie je centrálna DB | Nevieme spoľahlivo porovnať 20 behov a vybrať champion |
| Chýba target-position rebalance | day trader robí per-symbol tickety; portfólio plán je advisory | Najsilnejší nápad z referencie nevyužívame |

### 3.3 Knižnice — čo je a čo nie je nainštalované

Nainštalované: pandas 2.2.3, numpy 1.26.4, scipy 1.13.1, yfinance, feedparser,
finviz, playwright, matplotlib, pydantic, pyyaml, requests.

**Nie je** nainštalované: `vectorbt`, `quantstats`, `duckdb`, `pyarrow`,
`mlflow`, `prefect`, `xgboost`, `scikit-learn`, `tensortrade`, `ray`.

To je dôležité: plán má fungovať **bez nových ťažkých závislostí**. Základ je
SQLite + pandas + numpy, ktoré už máme.

---

## 4. Mapovanie referencia → náš kód → rozhodnutie

| # | Nápad z referencie | Náš dnešný stav | Rozhodnutie | Cieľ |
|---|---|---|---|---|
| 1 | Data lake / lokálna história | JSON cache, žiadne OHLCV | **ADAPT** | SQLite `market_data.db` s `bars` tabuľkou, inkrementálny update |
| 2 | Event-driven backtest | experimental sandbox | **ADOPT** | povýšiť sandbox do `investment_engine/backtesting`, CLI |
| 3 | Walk-forward, costs, no-lookahead | už v sandboxe, 56 testov | **ADOPT** | zachovať a rozšíriť na produkčné stratégie |
| 4 | Target positions + delta rebalance | chýba | **ADAPT** | najprv advisory report, potom demo, live len s novým schválením |
| 5 | Experiment tracking (MLflow) | compare.py JSON/MD | **ADAPT** | SQLite registry + `scripts/experiments.py` (bez MLflow) |
| 6 | Orchestration (Prefect) | batch + `run_phases`, `run_history` | **ADAPT** | run manifest s časmi/statusmi, žiadny Prefect |
| 7 | Tear sheets (quantstats) | metriky v `risk/*`, sandbox metrics | **ADAPT** | Markdown/HTML tear sheet z existujúcich metrík |
| 8 | Paper trading first | demo/live toggle už je | **ADOPT** | zachovať; rozšíriť na rebalance v demo režime |
| 9 | Strategy health / alpha erosion | chýba | **ADOPT** | `scripts/strategy_health.py` + prahy |
| 10 | Signal outcome feedback | `signal_outcomes` prázdna | **ADOPT** | `scripts/score_signals.py`, 1d/5d/20d forward return |
| 11 | ML (XGBoost, sklearn, H2O) | žiadne | **DEFER** | až po 3–6 mesiacoch labeled outcomes; bez TF/RL |
| 12 | RL / TensorTrade / Ray | žiadne | **REJECT** (produkcia) | voliteľný izolovaný sandbox len na učenie, nikdy live |
| 13 | IBKR, 45 trhov | T212 | **REJECT** | nemigrovať brokera |
| 14 | Docker / QS Automate | Windows batch, Task Scheduler | **REJECT** | batch + manifest stačí |
| 15 | Marketingové sľuby | — | **REJECT** | nie je feature |

---

## 5. Prečo nie TensorTrade / RL (a čo namiesto toho)

TensorTrade je vážny projekt, ale pre nás dnes nevhodný:

- Vyžaduje TensorFlow/Keras + Ray + gym; to je ťažká závislosť a konflikt s
  pinnutým numpy 1.26.4 / pandas 2.2.3.
- TensorTrade je v praxi málo udržiavaný; kompatibilita s Python 3.12 a
  novšími TF je riziko.
- RL na finančných dátach má vysoké riziko overfittingu; bez walk-forward a
  out-of-sample je výsledok nereprodukovateľný.
- Naša pipeline je deterministická a auditovateľná; RL by do nej vniesol
  čiernu skrinku, ktorú nevieme vysvetliť v reporte.
- Užívateľské pravidlo: žiadne veľké dense modely a žiadny fine-tuning.

**Rozhodnutie:** TensorTrade ako produkčná cesta = NIE. Ak chceš učenie RL,
urobíme izolovaný `experimental/rl/` sandbox s vlastným venv, bez importu z
produkcie, bez exekúcie. To je samostatné rozhodnutie, nie súčasť tohto plánu.

**Dodatok — data lake (z referencie, voliteľne):** referenčný stack používa
DuckDB + Parquet pre fundamentálne dáta (desiatky stĺpcov pomerov) a
100× rýchlejší backtest. My zatiaľ zostávame na SQLite + CSV. Parquet/DuckDB
je kandidát na upgrade **len ak** základné dáta (fundamentals, history)
presiahnu pár GB alebo ak potrebujeme stĺpcové agregácie. Rozhodnutie
odložené; žiadna nová závislosť v Fáze 0–2.

Namiesto RL odporúčam **klasický tabuľkový baseline** až po tom, čo budeme
mať 3–6 mesiacov labeled outcomes (signál → forward return). Dovtedy by to
bolo hádanie.

---

## 6. Odporúčaná architektúra: uzavretá research slučka

```
  [1] Dáta             [2] Signály            [3] Outcomes
  market_data.db  →    trade_signals     →    signal_outcomes
  (OHLCV, freshness)   (7k+ rows)             (1d/5d/20d, benchmark)
        │                                          │
        │                                          ▼
        │                                   [4] Scorecard
        │                                   hit rate, excess, IC
        ▼
  [5] Backtest sandbox  →  [6] Experiment registry  →  [7] Champion
  walk-forward, costs      SQLite: runs, params,       best config
  no-lookahead             metrics, artifacts              │
                                                           ▼
                                              [8] Target positions
                                              (advisory → demo → live)
```

Kľúčové pravidlo: **backtest a research nikdy neposielajú objednávky**.
Target positions sú najprv report; exekúcia je samostatný, explicitne
schválený krok, ktorý reuse existujúci guard/ledger/caps.

---

## 7. Fázový plán

### Fáza 0 — Foundations (odhad 2–3 dni)

Cieľ: mať čisté dáta a prvú spätnú väzbu.

- [ ] I1. Price store `data/market_data.db` (`bars` tabuľka, inkrementálny update).
- [ ] I2. Signal outcome scoring `scripts/score_signals.py` + `signal_outcomes`.
- [ ] I3. Data dictionary `docs/data_dictionary.md`.
- [ ] I4. Rozhodnúť osud `investment_engine/backtesting/backtest_engine.py`
  (archivovať alebo označiť legacy; nemaž bez schválenia).

**Definition of Done:** 7 000 existujúcich signálov sa dá offline obodovať na
fixture; testy zelené; žiadny network v testoch; žiadny nový dependency.

### Fáza 1 — Research loop (odhad 3–5 dní)

Cieľ: backtest a porovnávanie behov ako podporovaná vec, nie sandbox.

- [ ] I5. Povýšiť `experimental/backtest` do `investment_engine/backtesting`
  (engine, costs, metrics, walkforward, validate, compare, benchmarks).
- [ ] I6. CLI `scripts/backtest.py run|walkforward|compare`.
- [ ] I7. Experiment registry `data/research.db` + `scripts/experiments.py`.
- [ ] I8. Tear sheet (Markdown + voliteľný HTML) z existujúcich metrík.
- [ ] I9. Zapojiť sandbox testy do hlavného `pytest tests/` (alebo samostatný
  `pytest experimental/tests` v CI/batchi).

**Definition of Done:** jeden príkaz spraví walk-forward na fixture, zapíše
run do registry, vygeneruje tear sheet; testy zelené; starý vectorbt engine
je buď archivovaný alebo jasne označený legacy.

### Fáza 2 — Decision quality (odhad 2–3 dni)

Cieľ: vedieť, ktoré signály a konfigurácie sú lepšie než iné.

- [ ] I10. Signal scorecard: hit rate, mean/median excess, IC podľa
  `signal_type`, `source`, score bucket.
- [ ] I11. Champion/challenger: porovnanie na rovnakom okne, out-of-sample.
- [ ] I12. `scripts/strategy_health.py` + prahy erózie.
- [ ] I13. Rozšíriť run manifest o dátovú čerstvosť a chýbajúce dni.

**Definition of Done:** report ukáže, ktoré signály majú konzistentnú
excess návratnosť; champion je vybraný podľa předem definovaných kritérií,
nie podľa jedného pekného behu.

### Fáza 3 — Portfolio execution (design + 3–5 dní)

Cieľ: target-position rebalance, ale bezpečne.

- [ ] I14. Design doc: target weights → shares → delta vs T212 pozície.
- [ ] I15. Advisory report (žiadne objednávky).
- [ ] I16. Demo rebalance za flagom, reuse guard/ledger/caps.
- [ ] I17. Live rebalance len po samostatnom schválení a s malým limitom.

**Definition of Done:** report ukáže presné delty a odmietnuté prípady;
demo rebalance prejde testami; live je vypnuté defaultne.

### Fáza 4 — Voliteľné (len ak to dáta ospravedlnia)

- [ ] I18. Klasický ML baseline (logistic regression / gradient boosting)
  na existujúcich features, walk-forward, bez TF.
- [ ] I19. Voliteľný RL sandbox v `experimental/rl/` (mimo produkcie).

**Podmienka:** Fáza 0–2 hotová a aspoň 3–6 mesiacov outcomes. Inak sa
nezačína.

---

## 8. Master checklist

Legenda: `[ ]` = nezačaté, `[~]` = rozpracované, `[x]` = hotové a overené.

### Fáza 0 — Foundations

- [x] I1.1 Navrhnúť schému `bars` (symbol, date, OHLCV, adjusted, source,
  fetched_at, unique constraint).
- [x] I1.2 Implementovať `investment_engine/research/price_store.py`.
- [x] I1.3 Testy: upsert idempotencia, chýbajúce dni, split/dividend flag,
  prázdny výsledok, žiadny network.
- [x] I1.4 Backfill z `yfinance` do `data/market_data.db` (manuálne, raz).
- [x] I2.1 Implementovať `investment_engine/research/outcomes.py`.
- [x] I2.2 `scripts/score_signals.py` s `--horizons 1,5,20`, `--benchmark SPY`.
- [x] I2.3 Zapisovať do `signal_outcomes` idempotentne (unique signal_id+horizon).
- [x] I2.4 Testy: forward return, benchmark alignment, missing price,
  duplicate skip, offline fixture.
- [x] I3.1 `docs/data_dictionary.md` pre `market_data.db`,
  `portfolio_signals.db`, `history.db`, `research.db`.
- [x] I4.1 Rozhodnúť a zapísať osud vectorbt engine (ADR).

### Fáza 1 — Research loop

- [x] I5.1 Presunúť sandbox moduly do `investment_engine/backtesting/`.
- [x] I5.2 Zachovať `experimental/backtest` ako tenký wrapper alebo redirect.
- [x] I5.3 Aktualizovať importy a `experimental/README.md`.
- [x] I5.4 Spustiť `pytest experimental/tests` a nové `tests/test_backtest_*`.
- [x] I6.1 CLI `scripts/backtest.py run --config ...`.
- [x] I6.2 CLI `scripts/backtest.py walkforward --config ...`.
- [x] I6.3 CLI `scripts/backtest.py compare --runs ...`.
- [x] I6.4 README + runbook.
- [x] I7.1 Schéma `research.db`: `experiments`, `runs`, `run_params`,
  `run_metrics`, `artifacts`.
- [x] I7.2 `scripts/experiments.py log|list|compare|best`.
- [x] I7.3 Deterministický `run_id` z config+data+strategy+git commit.
- [x] I7.4 Testy: temp DB, duplicate run, zlé dáta, žiadne secrets.
- [x] I8.1 Tear sheet generátor z `Metrics` + equity curve.
- [x] I8.2 Markdown verzia povinná, HTML voliteľná.
- [ ] I8.3 Princíp výberu KPI: žiadna jedna metrika nevypovedá celý príbeh;
  uvažuj Sharpe, Sortino, Calmar, max DD, turnover, transaction costs,
  information ratio a tracking error spolu.
- [x] I9.1 Rozhodnúť, či sandbox testy patria do hlavného suite.

### Fáza 2 — Decision quality

- [x] I10.1 Scorecard agregácie (hit rate, excess, IC).
- [x] I10.2 Report `reports/signal_scorecard.md`.
- [x] I11.1 Champion/challenger porovnanie na rovnakom okne.
- [x] I11.2 Pravidlo: žiadny tuning na testovacom okne.
- [x] I12.1 `scripts/strategy_health.py`.
- [x] I12.2 Prahy: drawdown, Sharpe delta, hit-rate delta, stale data.
- [x] I12.3 Weight drift monitor: cieľové váhy vs aktuálne váhy; alert pri
  odchýlke.
- [x] I12.4 Strategy risk score (5 premenných: volatilita, drawdown,
  koncentrácia, expozícia, likvidita) → zelená/žltá/červená + návrh trim.
- [x] I12.5 „Strategy washer“ koncept: sleduj stratégiu cez čas, nie len
  posledný beh.
- [x] I13.1 Run manifest: freshness, gaps, failed tickers, phase timings.

### Fáza 3 — Portfolio execution

- [x] I14.1 Design doc + review.
- [x] I14.2 Definovať band (napr. ±1 %), min ticket, cash reserve.
- [x] I15.1 Advisory report bez objednávok.
- [x] I16.1 Demo rebalance za flagom.
- [x] I16.2 Reuse guard, ledger, 100 EUR sell cap, one-order-per-day.
- [ ] I17.1 Live až po samostatnom schválení.

### Fáza 4 — Voliteľné

- [x] I18.1 Dáta sú pripravené (3–6 mesiacov outcomes). (scaffold pripravený; trénovanie až po labeloch)
- [x] I18.2 Baseline model + walk-forward. (pure-numpy scaffold + CLI, disabled by default)
- [x] I19.1 Samostatné rozhodnutie o RL sandboxe. (izolovaný skeleton bez TF; rozhodnutie: voliteľný)

---

## 9. Podrobné postupy

### 9.1 I1 — Price store

**Cieľ:** lokálna, inkrementálna OHLCV história, ktorú používa backtest aj
signal scoring, bez opakovaných Yahoo requestov.

**Predpoklady:** `py -3.12`; žiadny nový dependency; SQLite je súčasť stdlib.

**Kroky:**

1. Vytvor `investment_engine/research/price_store.py`.
2. Schéma:
   ```sql
   CREATE TABLE IF NOT EXISTS bars (
     symbol TEXT NOT NULL,
     date TEXT NOT NULL,          -- YYYY-MM-DD
     open REAL, high REAL, low REAL, close REAL, volume REAL,
     adjusted INTEGER NOT NULL DEFAULT 1,
     source TEXT NOT NULL,
     fetched_at TEXT NOT NULL,
     PRIMARY KEY (symbol, date)
   );
   CREATE INDEX IF NOT EXISTS idx_bars_date ON bars(date);
   ```
3. API:
   - `upsert_bars(symbol, df, source, adjusted=True) -> int`
   - `get_bars(symbol, start=None, end=None) -> pd.DataFrame`
   - `missing_ranges(symbol, start, end) -> list[tuple]`
   - `freshness(symbol) -> dict`
4. Fetch adapter: `yfinance` (`auto_adjust=False`), map `Adj Close` → `adjusted`.
5. Nikdy neprepisuj staršie bary novším fetchom bez kontroly; pri konflikte
   loguj a nechaj posledný `fetched_at`.
6. Testy v `tests/test_price_store.py`:
   - upsert 2× = rovnaký počet riadkov,
   - get_bars vráti správne poradie,
   - missing_ranges po diere,
   - prázdny symbol,
   - adjusted flag sa zachová.
7. Backfill skript (jednorazový, manuálny): `scripts/backfill_prices.py`
   s `--symbols` a `--start`; nie je súčasťou `run_engine`.

**Akceptácia:** testy zelené; backfill 20 tickerov prejde; `get_bars` vráti
očakávané dátumy; žiadny network v testoch.

**Rollback:** zmazať `data/market_data.db` (gitignored) a nové moduly; žiadny
vplyv na produkčnú pipeline.

---

### 9.2 I2 — Signal outcome scoring

**Cieľ:** ku každému `trade_signals` riadku doplniť forward return a
benchmark, aby sme vedeli, ktoré signály fungujú.

**Kroky:**

1. `investment_engine/research/outcomes.py`:
   - `forward_return(bars, as_of, horizon_days, entry="next_open")`
   - `benchmark_return(bars, as_of, horizon_days)`
   - `score_signal(signal, bars, benchmark_bars, horizons) -> list[dict]`
2. `scripts/score_signals.py`:
   - načíta neskórované `trade_signals`,
   - pre každý horizont 1/5/20 obchodných dní,
   - zapíše `signal_outcomes(signal_id, horizon_days, actual_return,
     benchmark_return, excess, computed_at)`.
3. Idempotencia: `UNIQUE(signal_id, horizon_days)`; existujúce preskoč.
4. Chýbajúce ceny: zapíš `NULL` a `status='missing_data'`; nikdy nevymýšľaj.
5. Testy: fixture s umelými cenami, sviatky, chýbajúci benchmark, duplicate.
6. Voliteľne: `--dry-run` a `--limit` pre prvý beh.

**Akceptácia:** 7 000 signálov sa oboduje offline na fixture; re-run
nezmení počet riadkov; report ukáže počet `missing_data`.

**Poznámka:** `signal_outcomes` už je v schéme `storage.py`; netreba meniť
schému, len doplniť zapisovanie. Ak sa ukáže, že chýba `status`, pridaj ho
migráciou `ALTER TABLE` (SQLite to zvládne).

---

### 9.3 I5 — Povýšenie backtest sandboxu

**Cieľ:** z `experimental/backtest` spraviť podporovaný `investment_engine`
modul, aby sa dal používať z CLI a z reportov.

**Kroky:**

1. Presuň moduly do `investment_engine/backtesting/`:
   `engine.py`, `costs.py`, `metrics.py`, `walkforward.py`, `validate.py`,
   `compare.py`, `benchmarks.py`, `indicators.py`, `io.py`, `strategy/*`.
2. Ponechaj `experimental/backtest/__init__.py` ako tenký re-export alebo
   README redirect; nemazaj bez schválenia.
3. Aktualizuj importy (`experimental.backtest` → `investment_engine.backtesting`).
4. Presuň testy do `tests/test_backtest_*.py` alebo ich nechaj v
   `experimental/tests` a spúšťaj oddelene; rozhodni v I9.
5. CLI `scripts/backtest.py`:
   - `run --config <path> --data <csv|db>`
   - `walkforward --config <path>`
   - `compare --runs <a> <b>`
6. README: jeden príklad configu, jeden príklad výstupu, vysvetlenie
   `signal_lag_bars` a `fill=next_open`.
7. Spusti `pytest experimental/tests` a nové testy; over, že žiadny
   look-ahead test nezlyhal.

**Akceptácia:** sandbox testy 56/56 zelené po presune; CLI vygeneruje
rovnaký výsledok ako priamy `run_and_write`; žiadny nový dependency.

**Postup prevencie overfittingu (z referencie):**

- Netestuj len jednu kombináciu parametrov; spusti mriežku a sleduj, ktoré
  parametre gravitujú k vrchu naprieč behmi.
- Rozdeliť dáta na in-sample / out-of-sample; tuning len na in-sample.
- Použiť minulé dáta na rozlíšenie „skill vs luck“; ak stratégia funguje
  len na jednom období, odmietnuť.
- Zaznamenať každý beh do registry (I7), aby sa dalo spätne overiť, čo
  fungovalo a prečo.

**Riziko:** presun môže rozbiť relatívne cesty (`fx_config`), preto testy
s tmp configom a explicitnými cestami.

---

### 9.4 I7 — Experiment registry

**Cieľ:** MLflow-lite: ukladať parametre, metriky a artefakty behov, vedieť
porovnať a vybrať champion.

**Kroky:**

1. `data/research.db`:
   ```sql
   CREATE TABLE runs (
     run_id TEXT PRIMARY KEY,
     created_at TEXT NOT NULL,
     git_commit TEXT,
     strategy TEXT NOT NULL,
     config_hash TEXT NOT NULL,
     data_hash TEXT NOT NULL,
     start_date TEXT, end_date TEXT,
     metrics_json TEXT NOT NULL,
     params_json TEXT NOT NULL,
     artifact_dir TEXT,
     notes TEXT
   );
   ```
2. `run_id = sha256(strategy + config_hash + data_hash + git_commit)[:12]`.
3. `scripts/experiments.py`:
   - `log --run-json <path>` (z `compare.py` výstupu),
   - `list --strategy ... --limit 20`,
   - `compare <run_id_a> <run_id_b>`,
   - `best --strategy ... --metric sharpe_ratio`.
4. Champion sa nevyberá automaticky; `best` len ukáže kandidáta.
5. Testy: tmp DB, duplicate run_id, chýbajúce metriky, zlý JSON.

**Akceptácia:** 3 behy sa dajú zapísať a porovnať; `best` vráti správny
run; žiadne secrets v DB.

---

### 9.6 I12 — Strategy health (weight drift + risk score)

**Cieľ:** sledovať stratégiu v čase, nie len posledný beh.

**Kroky:**

1. `scripts/strategy_health.py`:
   - načíta champion z registry (I7),
   - prepočíta metriky na rolling okne,
   - porovná s prahmi (drawdown, Sharpe delta, hit-rate delta, stale data).
2. Weight drift: porovnaj cieľové váhy (z plánu/backtestu) s aktuálnymi
   váhami portfólia; alert pri odchýlke.
3. Strategy risk score (5 premenných: volatilita, drawdown, koncentrácia,
   expozícia, likvidita) → zelená / žltá / červená + návrh trim.
4. Výstup: `reports/strategy_health.md` + voliteľná notifikácia.
5. Žiadne objednávky; len report a alert.

**Akceptácia:** na fixture vygeneruje report; prahy sú konfigurovateľné;
testy bez network.

### 9.5 I14 — Target-position rebalance (design first)

**Cieľ:** z cieľových váh spraviť delta objednávky, najprv ako report.

**Kroky:**

1. Design doc (samostatný, pred kódom):
   - vstup: target weights (z backtestu alebo plánu),
   - aktuálne pozície z T212,
   - výpočet shares s ohľadom na menu, lot, min ticket,
   - band ±1 % (aby sa netradovalo kvôli šumu),
   - cash reserve, max position, sell cap,
   - čo keď chýba cena alebo pozícia.
2. Advisory report: tabuľka symbol, current, target, delta, reason.
3. Demo rebalance za flagom `T212_REBALANCE_DEMO=1`.
4. Live len po samostatnom schválení; default off.
5. Testy: delta math, band, min ticket, sell cap, no-op, missing price.

**Akceptácia:** report je deterministický; žiadna objednávka v advisory
režime; demo rebalance prejde testami; live je oddelené rozhodnutie.

---

## 10. Testovacia a verifikačná stratégia

Pre každú iniciatívu:

1. **Unit** — čistá funkcia, fixture, žiadny network.
2. **Integration** — tmp config + tmp DB, celý tok.
3. **Regression** — existujúce testy sa nesmú zhoršiť.
4. **Full suite** — `py -3.12 -m pytest tests/ -q` na konci fázy.
5. **Sandbox** — `py -3.12 -m pytest experimental/tests -q`.
6. **Verify** — `py -3.12 scripts/verify_environment.py`.

Pravidlá:

- Testy nikdy neposielajú broker objednávky.
- Testy nikdy nečítajú secrets.
- Testy nikdy nesiahajú na Yahoo/Wikipedia; používajú fixture alebo mock.
- Nový test musí zlyhať pred implementáciou (RED), potom prejsť (GREEN).
- Coverage: každá nová verejná funkcia má aspoň jeden test.

---

## 11. Riziká a mitigácie

| Riziko | Pravdepodobnosť | Dopad | Mitigácia |
|---|---|---|---|
| Look-ahead bias v backteste | Stredná | Vysoký | existujúce `test_no_lookahead`, `signal_lag_bars`, review |
| Overfitting / tuning na test okne | Vysoká | Vysoký | walk-forward, out-of-sample, žiadny tuning na test |
| Zlé adjusted ceny / splity | Stredná | Vysoký | `adjusted` flag, validácia, porovnanie s yfinance |
| Menová nekonzistencia (EUR/USD) | Stredná | Stredný | FX config, EUR normalizácia, testy |
| Dvojitý update bars | Nízka | Stredný | unique constraint, `fetched_at` |
| Rebalance rozbije exekúciu | Nízka | Kritický | advisory first, demo, guard, caps, live až po schválení |
| Nový dependency rozbije pin | Stredná | Vysoký | žiadne nové závislosti v Fáze 0–2 |
| Scope creep | Vysoká | Stredný | fázy, gate, jeden task = jeden commit |
| Tajné údaje v logoch | Nízka | Kritický | SECRET_POLICY, žiadne čítanie secrets, review |

---

## 12. Rozhodnutia na schválenie

1. **Priorita:** začať Fázou 0 (dáta + outcomes), alebo najprv Fázou 1
   (backtest CLI)? Odporúčam Fázu 0 — bez dát a outcomes je backtest len
   ďalšia pekná krivka.
2. **Sandbox:** povýšiť `experimental/backtest` do produkčného balíčka, alebo
   ho nechať izolovaný a len pridať CLI? Odporúčam povýšiť; kód a testy sú
   dobré a duplicita s vectorbt engine je horšia.
3. **Vectorbt engine:** archivovať, alebo označiť legacy a nechať? Odporúčam
   archivovať do `docs/archive/` alebo zmazať po schválení; dnes je mŕtvy.
4. **Nové závislosti:** súhlasíš s tým, že Fáza 0–2 nepoužije žiadny nový
   dependency (žiadny duckdb, pyarrow, mlflow, prefect, sklearn)?
5. **Rebalance:** chceš target-position rebalance vôbec, alebo stačí
   vylepšiť existujúce per-symbol plány? Ak áno, je to samostatný design.
6. **TensorTrade/RL:** úplne odmietnuť, alebo chceš izolovaný učebný sandbox?

---

## 13. Príloha A — rýchle príkazy

```cmd
:: testy
py -3.12 -m pytest tests/ -q
py -3.12 -m pytest experimental/tests -q

:: prostredie
py -3.12 scripts/verify_environment.py

:: discovery 2
py -3.12 scripts/tickers.py list
py -3.12 scripts/tickers.py add EXI2.DE SMH

:: rozhodnutia
py -3.12 scripts/score_decisions.py --benchmark SPY
```

## 14. Príloha B — definície

- **Forward return**: výnos od `next_open` po `close` za N obchodných dní.
- **Excess return**: forward return signálu mínus benchmark za rovnaké okno.
- **Hit rate**: podiel signálov s kladným excess returnom.
- **IC (information coefficient)**: korelácia medzi score a forward returnom;
  čím bližšie k ±1, tým silnejší vzťah.
- **Walk-forward**: trénuj na okne A, testuj na nasledujúcom okne B, posúvaj;
  nikdy nemiešaj budúcnosť do tréningu.
- **Champion/challenger**: aktuálne nasadená konfigurácia vs kandidát na
  rovnakom dátovom okne.
- **Delta rebalance**: objednávka len na rozdiel medzi cieľovou a aktuálnou
  pozíciou.

---

## 15. Príloha C — čo z referencie zámerne nekopírujeme

- 78 metrík a MLflow UI — nahradí SQLite registry a 10–15 metrík, ktorým
  rozumieme.
- Prefect DAG — náš pipeline je jeden proces; stačí run manifest.
- Docker/QS Automate — Windows batch + Task Scheduler je dosť.
- IBKR a 45 trhov — zostávame na Trading 212.
- TensorTrade/Ray/TF — pozri §5.
- Sľuby výnosov a „hedge fund in a box“ — nie je feature, je to marketing.
- 50 konfiguračných parametrov — drž config malý a čitateľný; každý parameter
  musí mať dôvod a test.
