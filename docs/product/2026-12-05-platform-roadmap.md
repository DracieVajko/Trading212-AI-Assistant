# Platform roadmap — general assistant, brokers, watchdog, outputs

Dátum: 2026-12-05
Stav: **návrh na schválenie** — žiadny kód sa zatiaľ nemení.

## 1. Cieľ

Z jedného brokero-centrického nástroja spraviť platformu:

- **T212 mode** (dnešný): broker API, demo/live exekúcia.
- **General mode** („bratranec“): bez broker API; holdings z Excel/CSV alebo
  manuálne vybrané tickery v CLI; permanentný watchlist.
- **Broker adapters**: T212 dnes, neskôr ďalší brokeri s API.
- **Jeden výstup**: denný digest, notifikácie na PC/email, zoznam vykonaných
  obchodov v broker režime.
- **Watchdog**: štart pri zapnutí PC, sleduje časy z configu, spúšťa runy bez
  Task Scheduleru, nízka RAM.

## 2. Architektúra: jeden repo, dva entry pointy

Namiesto dvoch repo (duplicita, drift) odporúčam **jeden repo**:

```
investment_engine/            # spoločné jadro (research, scoring, reports)
investment_engine/brokers/    # adaptéry
  base.py                     # BrokerAdapter interface
  t212.py                     # existujúci T212
  manual.py                   # Excel/CSV/JSON holdings, žiadne objednávky
  ibkr.py / alpaca.py / ...   # neskôr
portfolio_ai_assistant.py     # T212 entry point (dnešný)
general_assistant.py          # general entry point (bez brokera)
scripts/watchdog.py           # plánovač pri štarte PC
```

Výhody: jedno jadro, jeden test suite, jeden report formát. „Bratranec“ je
**režim**, nie druhý projekt.

## 3. BrokerAdapter interface

```python
class BrokerAdapter(Protocol):
    name: str
    supports_orders: bool
    def account_summary(self) -> dict
    def positions(self) -> list[dict]
    def order_history(self) -> list[dict]
    def place_market_order(self, symbol, qty, **kw) -> dict   # ak supports_orders
    def place_bracket(self, symbol, qty, stop, target) -> dict
    def cancel(self, order_id) -> bool
```

- `manual` adapter: `supports_orders=False`, číta Excel/CSV/JSON, nikdy
  neposiela objednávku.
- CLI: `--broker t212|manual|ibkr|alpaca`.
- Config: `settings.broker` s `type`, `environment`, `statement_path`.
- Secrets zostávajú v externom `api.env`; adaptér dostane iba názvy premenných.

## 4. General mode — vstupy

1. **Excel/CSV holdings**: `scripts/import_holdings.py --file holdings.xlsx`
   (podpora `.csv` povinná; `.xlsx` cez `openpyxl`, ak je nainštalovaný).
2. **Manuálne vybrané tickery**: `scripts/watch.py add/remove/list`, ukladané
   do `settings.watchlist.manual_tickers` (gitignored).
3. **Manuálna hotovosť/pozície** (voliteľné): JSON alebo CLI.
4. General mode vyrába rovnaké research/report sekcie, len bez broker
   reconciliation a bez objednávok.

## 5. Výstup a notifikácie

Jeden „digest“ na jedno miesto:

```
reports/digest/digest_<date>.md      # všetko podstatné + odkazy na detaily
reports/digest/digest_<date>.json    # machine-readable index
```

Sekcie digestu:
- stance/regime, top holdings, shortlist,
- nové signály a zmeny,
- earnings/news udalosti,
- **executed orders** (len broker mode; demo/live, symbol, side, qty, status),
- odkazy na `portfolio_decision_brief.md`, `day_trader_brief.md`,
  `filing_analysis_*.md`.

Notifikácie:
- **PC**: Windows toast (PowerShell/BurntToast) alebo otvorenie digestu v
  prehliadači; fallback `msg.exe`.
- **Email**: existujúci SMTP (`notifications.py`).
- **ntfy.sh**: existujúci.
- Voliteľne **Telegram/webhook** cez `requests` (bez novej knižnice).

Každá notifikácia obsahuje len zhrnutie + cestu/odkaz, nikdy secrets.

## 6. Watchdog

`scripts/watchdog.py`:

- Štart pri prihlásení (Startup folder alebo Task Scheduler „At log on“).
- Config `watchdog.json` (gitignored):
  ```json
  {
    "timezone": "Europe/Bratislava",
    "runs": ["08:00", "14:30", "21:00"],
    "days": ["mon","tue","wed","thu","fri"],
    "command": "run_automated.bat",
    "catch_up": false
  }
  ```
- CLI: `watchdog.py add 08:00`, `remove`, `list`, `start`, `stop`, `status`.
- Beh: single-instance lock, spí do najbližšieho času (`time.sleep`), potom
  spustí príkaz; log do `logs/watchdog.log`.
- Manuálne zatvorenie = stop; pri ďalšom štarte PC sa naštartuje znova.
- **Nízka RAM**: žiadny polling, žiadny event loop; ~20–40 MB.
- Nesmie kolidovať s existujúcimi Task Scheduler úlohami — dokumentovať
  vypnutie starých úloh.

## 7. Research iných brokerov

Kandidáti na adaptér (overiť aktuálnu API dostupnosť a podmienky):

| Broker | API | Poznámka |
|---|---|---|
| Interactive Brokers | TWS API / Client Portal | široké pokrytie, zložitejšia integrácia |
| Alpaca | REST/WebSocket | US akcie, paper trading, jednoduché |
| Tradier | REST | US, broker API |
| Saxo Bank | OpenAPI | EU, OAuth |
| XTB | bez verejného API | skôr manuálny import |
| Degiro | bez oficiálneho API | manuálny import |
| Revolut | bez verejného API | manuálny import |

Research fáza: overiť auth model, orders endpointy, paper režim, rate limity a
licenčné podmienky; výsledok zapísať do `docs/product/broker-matrix.md`.

## 8. Fázy

### Fáza A — BrokerAdapter + manual mode (3–4 dni)
- `brokers/base.py`, `brokers/manual.py`, `general_assistant.py`.
- Excel/CSV import + `scripts/watch.py`.
- Testy bez siete; žiadne objednávky v manual mode.

### Fáza B — Output digest + notifikácie (2 dni)
- `reports/digest/digest_<date>.md` + JSON.
- Executed orders sekcia.
- PC toast + email/ntfy reuse.

### Fáza C — Watchdog (2 dni)
- `scripts/watchdog.py`, `watchdog.json`, `install_watchdog.bat`.
- Single instance, low RAM, log, catch-up policy.

### Fáza D — Broker research + prví ďalší adaptér (3–5 dní)
- `docs/product/broker-matrix.md`.
- Jeden adaptér (Alpaca alebo IBKR) za flagom, paper first.

### Fáza E — RAM optimalizácia (1–2 dni)
- Merania, lazy imports, cap na cache, `--low-memory`.

## 9. Rozhodnutia na schválenie

1. **Jeden repo s dvoma entry pointmi** (odporúčam), alebo dva repo?
2. Má general mode vedieť aj **Excel** (vyžaduje `openpyxl`), alebo stačí CSV?
3. Watchdog: **Startup folder** (jednoduché) alebo **Task Scheduler at logon**?
4. Ktorý ďalší broker skúsiť prvý — **Alpaca** (najjednoduchšie) alebo **IBKR**
   (najširšie pokrytie)?
5. Notifikácie: stačí **PC toast + email + ntfy**, alebo chceš aj Telegram?
