# Fáza 3 — Slice backlog (execution-ready)

Dátum: 2026-11-30
Rodičovský plán: `docs/superpowers/plans/2026-11-30-ai-invest-reference-plan.md`
Nadväzuje na Fázu 2 (`ed53a2c`)
Stav: **návrh na schválenie** — žiadny kód sa zatiaľ nemení.

## 0. Pravidlá

- RED → GREEN; žiadny network v testoch; žiadne broker objednávky v testoch.
- Advisory režim **nikdy** neposiela objednávky.
- Demo rebalance len za flagom `T212_REBALANCE_DEMO=1`, vždy cez existujúci guard/ledger/caps.
- Live rebalance nie je súčasťou tejto fázy; vyžaduje samostatné schválenie.
- Žiadne nové dependency, `py -3.12`.

## 1. Poradie

```
P3.1 Design doc (advisory → demo → live) + review
  │
  ├── P3.2 Advisory rebalance report (no orders) + CLI
  │
  ├── P3.3 Demo rebalance behind flag (reuse guard/ledger)
  │
  └── P3.4 Dokumentácia + final review (live ostáva off)
```

## 2. P3.1 — Design doc

**Súbor:** `docs/superpowers/specs/2026-11-30-target-position-rebalance-design.md`

**Obsah:**
- Vstup: target weights (z backtestu alebo plánu) → shares → delta vs T212 pozície.
- Band ±1 % (netradovať kvôli šumu), min ticket, cash reserve, max position, sell cap (100 EUR).
- Chýbajúca cena / chýbajúca pozícia / chýbajúci symbol.
- Režimy: advisory (report only), demo (za flagom), live (samostatné schválenie).
- Reuse: `broker/guard`, `order_ledger`, one-order-per-symbol+side/day, GTC exits.
- Bez zmeny existujúcich guard/ledger/cap pravidiel.

**Akceptácia:** design doc napísaný a reviewovaný; žiadny kód.

## 3. P3.2 — Advisory rebalance report

**Súbory:** `investment_engine/portfolio/rebalance.py`, `scripts/rebalance.py`, `tests/test_rebalance.py`.

**API:**
- `compute_deltas(target_weights, positions, prices, cash, config) -> list[dict]`
- `render_markdown(deltas) -> str`

**Výstup:** tabuľka symbol, current shares, target shares, delta, reason, status (ok/skip).

**CLI:** `py -3.12 scripts/rebalance.py --target PATH --output PATH` → `reports/rebalance.md`. Žiadne objednávky.

**Testy:** delta math, band, min ticket, sell cap, no-op, missing price/position, offline.

**Commit:** `feat: advisory target-position rebalance report`

## 4. P3.3 — Demo rebalance (za flagom)

**Pravidlá:**
- Aktivuje sa len `T212_REBALANCE_DEMO=1` (default off).
- Každá objednávka cez existujúci guard/ledger; one-order-per-symbol+side/day; sells capped na 100 EUR.
- GTC exit pre každú novú pozíciu.
- Žiadna live exekúcia, žiadny auto-approve.

**Testy:** guard volania, ledger záznam, cap, no-op, offline.

**Commit:** `feat: demo rebalance behind explicit flag`

## 5. P3.4 — Dokumentácia a review

- README + runbook sekcia „Rebalance (advisory → demo)“.
- Checklist Fáza 3 v hlavnom pláne.
- Finálny whole-branch review + fix pass (live ostáva off).

## 6. Čo NIE je vo Fáze 3

- Žiadna live exekúcia (vyžaduje samostatné schválenie).
- Žiadne nové schedulery; žiadne nové dependency.
- Žiadne zmeny v guard/ledger/GTC/cap pravidiel (len reuse).

## 7. Akceptácia

- `pytest tests/` zelené, `verify_environment.py` exit 0.
- Advisory report exit 0 na fixture; žiadne objednávky v advisory režime.
- Demo rebalance testy zelené, default off.
- Scheduled run exit 0.
- Push na `origin/main`.
