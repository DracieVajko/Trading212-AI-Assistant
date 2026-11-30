# Target-position rebalance — design (Fáza 3)

Dátum: 2026-11-30
Stav: návrh (advisory + demo; live nie je súčasťou)
Rodičovský plán: `docs/superpowers/plans/2026-11-30-ai-invest-reference-plan.md`

## 1. Cieľ

Z cieľových váh (z backtestu alebo plánu) vypočítať presné delty voči
aktuálnym T212 pozíciám a pripraviť objednávky tak, aby sa dosiahli cieľové
pozície, ale len v rámci existujúcich bezpečnostných pravidiel.

## 2. Režimy

- **advisory** (default): report s deltami, žiadne objednávky.
- **demo**: za flagom `T212_REBALANCE_DEMO=1`; objednávky cez existujúci guard/ledger.
- **live**: nie je implementované; vyžaduje samostatné schválenie.

## 3. Výpočet delty

Vstup:
- `target_weights`: dict symbol → target weight (0..1)
- `positions`: dict symbol → {quantity, price_eur, market_value_eur}
- `prices`: dict symbol → price_eur
- `cash_eur`, `total_equity_eur`
- `config`: band_pct, min_ticket_eur, cash_reserve_pct, max_position_pct, sell_cap_eur

Kroky:
1. Vypočítať target shares = round(target_weight * total_equity / price).
2. Current shares = positions.get(symbol, 0).
3. Delta = target - current.
4. Ak `abs(delta) * price < min_ticket_eur` → skip (too small).
5. Ak `abs(target_weight - current_weight) < band_pct` → skip (within band).
6. Ak sell: `delta * price <= sell_cap_eur` (100 EUR cap) inak skip.
7. Ak buy: zabezpečiť cash reserve.
8. Status: `ok`, `skip_band`, `skip_min_ticket`, `skip_sell_cap`, `skip_no_price`, `skip_no_cash`.

## 4. Bezpečnosť

- Reuse `broker/guard`, `order_ledger` (one order per symbol + side per NY trading day).
- Reuse 100 EUR sell cap, GTC exits.
- Žiadne zmeny v guard/ledger/GTC/cap pravidiel.
- Demo mode len za flagom; live default off.
- Každá objednávka má `human_confirmation_required` metadata.

## 5. Výstup

Advisory report: tabuľka symbol, current shares, target shares, delta, reason, status.
Demo mode: navyše záznamy v ledgeri a potvrdenie guardu.

## 6. Testy

- Delta math, band, min ticket, sell cap, no-op, missing price/position, offline.
- Guard volania v demo mode, ledger záznam, cap, no-op, offline.
- Žiadne broker objednávky v testoch (mock guard/ledger).

## 7. Riziká

- Rebalance rozbije exekúciu → advisory first, demo, guard, caps, live až po schválení.
- Stale ceny → freshness check, skip.
- Čiastočná exekúcia → ledger dedupe.
- FX nekonzistencia → EUR normalizácia.

## 8. Akceptácia

- Advisory report exit 0, žiadne objednávky.
- Demo rebalance testy zelené, default off.
- Live zostáva vypnuté.
