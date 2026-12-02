# Training Pack — product proposal

Dátum: 2026-12-02
Stav: **návrh na schválenie** — žiadny kód sa zatiaľ nemení.

## 1. Cieľ

Z repozitára spraviť produkt:

- **Engine + prázdne tréningové dáta** (gitignored) — používateľ si ich buduje sám.
- **Platený „training pack“** — kópia natrénovaných dát autora, ktorá sa priebežne
  aktualizuje. Po zakúpení ju používateľ importuje a jeho vlastné behy ju ďalej
  rozširujú.
- **Každý beh = tréning** — výsledky signálov, rozhodnutí a demo obchodov sa
  ukladajú a zlepšujú scoring/context. LLM váhy sa **netrénujú** (žiadny
  fine-tuning); „tréning“ je feedback dataset.

## 2. Čo je „tréningový dataset“ v tomto projekte

| Zdroj | Obsah | Predajné? |
|---|---|---|
| `data/portfolio_signals.db` → `signal_outcomes` | signál → forward return, benchmark, excess, status | **Áno** (anonymizované) |
| `history/scores.jsonl` | skóre uzavretých demo/live obchodov | **Áno** (bez account ID) |
| `history/decision_outcomes.jsonl` | rozhodnutie → neskorší vývoj | **Áno** (bez pozícií) |
| `data/research.db` → `runs` | strategy config, metrics, parametre | **Áno** |
| `history/history.db` → `trades`, `decisions` | reálne obchody, množstvá, ceny | **Nie** (obsahuje portfólio/PII) |
| `data/market_data.db` | verejné OHLCV z Yahoo | **Nie** (dá sa stiahnuť zdarma) |
| `portfolio_config.json`, `api.env` | konfigurácia, secrets | **Nie** |

**Zásada:** pack nikdy neobsahuje account ID, pozície, hotovosť, absolútne cesty,
API kľúče ani nič, čo identifikuje človeka. Iba anonymizované riadky
`(symbol, signal_type, score, horizon, actual_return, benchmark_return, excess, status)`,
stratégie a agregované metriky.

## 3. Tri technické varianty

### A. Raw DB dump (najjednoduchšie)
- ZIP s `signals.db` + `research.db`.
- **Nevýhoda:** riziko PII, veľká veľkosť, žiadna verzia/migrácia, zlé pre update.

### B. Sanitized JSONL pack (odporúčané)
- ZIP/JSONL so schémou:
  ```
  manifest.json: {pack_version, schema_version, engine_min, created_at, rows, checksum, license}
  signal_outcomes.jsonl
  trade_scores.jsonl
  decision_outcomes.jsonl
  strategy_runs.jsonl
  scorecard.json
  ```
- Import je idempotentný (unique keys), merge do lokálnych DB.
- Malý, čitateľný, verzionovateľný, bez PII.
- **Nevýhoda:** treba export/import a sanitizačný test.

### C. Encrypted signed archive
- Ako B, ale AES-256 + licenčný kľúč, signed manifest.
- **Nevýhoda:** viac kódu, slabšia UX; DRM aj tak obíde.
- **Odporúčanie:** B + signed download URL; encryption len ak sa ukáže piracy.

**Odporúčanie: B.**

## 4. Odporúčaná architektúra

```
                 (autor)                          (zákazník)
  run_automated.bat                         git clone (engine, empty data)
        │                                          │
        ▼                                          ▼
  scripts/export_training_pack.py          scripts/bootstrap_data.py
        │  (sanitize + manifest)                  │  (prázdne DB, backfill)
        ▼                                          ▼
  training_pack/v2026-12-02.zip  ──►  scripts/import_training_pack.py
        │  (privátny download)                   │  (merge, idempotent)
        ▼                                          ▼
  license portal / private repo            každý beh → nové outcomes
                                                   │
                                                   ▼
                                          scripts/score_signals.py
                                          scripts/signal_scorecard.py
                                          (dataset sa rozširuje)
```

### Komponenty

1. **`investment_engine/product/training_pack.py`**
   - `export_pack(db_paths, out_path) -> manifest`
   - `import_pack(pack_path, db_paths) -> stats`
   - `manifest()` / `verify_checksum()`
   - sanitizácia: whitelist stĺpcov, žiadne PII.

2. **`scripts/export_training_pack.py`** (autor)
   - vytvorí ZIP + manifest + checksum;
   - nikdy neexportuje `history.db` ani `portfolio_config.json`.

3. **`scripts/import_training_pack.py`** (zákazník)
   - overí manifest/checksum/schema;
   - idempotentný merge (INSERT OR IGNORE);
   - zapíše `training_pack_version` do `data/research.db`.

4. **`scripts/bootstrap_data.py`**
   - vytvorí prázdne DB, spustí backfill cien, vysvetlí, že scorecard bude
     prázdny až do prvých outcomes.

5. **Schéma verzií**
   - `pack_version` (dátum), `schema_version` (int), `engine_min` (semver).
   - Import odmietne pack s vyšším `schema_version`, než engine pozná.

6. **Aktualizácie**
   - Pack sa generuje po každom behu (alebo 1× denne) a publikuje sa.
   - Zákazník má 12 mesiacov update endpoint; stiahne `latest` a merge.

## 5. „Každý beh = tréning“ — čo to reálne znamená

- Po každom behu sa zapíšu nové `signal_outcomes` a `decision_outcomes`.
- `scripts/score_signals.py` doplní forward returns.
- `scripts/signal_scorecard.py` prepočíta hit rate/IC.
- Demo feedback (`history/scores.jsonl`) sa používa v prompte pre LLM.
- **LLM sa nedotrénuje.** Zlepšuje sa deterministický scoring a kontext, nie váhy.
  Toto musí byť v marketingu jasne napísané, inak je to klamstvo.

## 6. Cenový a licenčný model (návrh)

| Tier | Cena | Obsah |
|---|---|---|
| Free | 0 € | Engine, prázdne dáta, bootstrap, dokumentácia |
| Pro | **50 € jednorazovo** | Aktuálny training pack + 12 mesiacov aktualizácií |
| Renewal | 19 €/rok | Pokračujúce aktualizácie po prvom roku |

- **Merchant of record:** Paddle alebo LemonSqueezy (rieši EU VAT a faktúry).
- **Doručenie:** privátny GitHub repo (najjednoduchšie) alebo signed S3/R2 URL
  s licenčným kľúčom.
- **Licencia:** osobné, nekomerčné použitie; zákaz redistribúcie packu.
- **GDPR:** pack neobsahuje osobné údaje; napriek tomu terms + privacy policy.
- **Refund:** digitálne tovary — 14-dňová lehota sa vzdáva pri stiahnutí (EÚ).
- **Disclaimer:** nie je investičné poradenstvo; žiadna garancia výnosov.

## 7. Riziká

| Riziko | Mitigácia |
|---|---|
| PII v packu | whitelist stĺpcov + test, ktorý skenuje pack na account ID/cesty |
| Nekvalitné dáta poškodia zákazníka | manifest + checksum + schema verzia + `--dry-run` |
| Piracy | signed URL + licenčný kľúč; bez agresívneho DRM |
| Právne (VAT, GDPR, disclaimer) | merchant of record + terms + privacy |
| „Tréning“ preháňanie | jasná dokumentácia, že LLM sa netrénuje |
| Pack sa rozíde s enginom | `engine_min` + migračný skript |

## 8. Fázový plán implementácie

### Fáza P1 — formát a export/import (2–3 dni)
- `training_pack.py` + CLI export/import + testy.
- Sanitizačný test (žiadne PII).
- `docs/product/training-pack.md`.

### Fáza P2 — bootstrap a prázdny štart (1 deň)
- `scripts/bootstrap_data.py`.
- README „Free vs Pro“.
- Test: fresh clone → bootstrap → run funguje s prázdnymi dátami.

### Fáza P3 — distribúcia a licencia (1–2 dni)
- privátny repo / signed URL;
- licenčný kľúč + `training_pack_version`;
- update skript.

### Fáza P4 — produktová stránka a právne (1 deň)
- pricing, terms, privacy, refund, disclaimer;
- merchant of record integrácia.

## 9. Rozhodnutia na schválenie

1. Súhlasíš s variantom **B (sanitized JSONL pack)**?
2. Je cena **50 € + 19 €/rok** OK, alebo chceš inú?
3. Privátny GitHub repo, alebo signed download URL?
4. Má sa pack predávať už teraz (P1–P2), alebo najprv len pripraviť formát a
   distribúciu nechať na neskôr?
