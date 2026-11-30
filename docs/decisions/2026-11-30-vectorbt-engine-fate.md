# ADR: osud `investment_engine/backtesting/backtest_engine.py`

Dátum: 2026-11-30
Stav: prijaté

## Kontext

- `investment_engine/backtesting/backtest_engine.py` je postavený na `vectorbt`.
- `vectorbt` nie je v `requirements.txt` a nie je nainštalovaný
  (overené: `importlib.util.find_spec("vectorbt") is None`).
- Modul sa importuje iba z `investment_engine/backtesting/__init__.py`;
  žiadny produkčný alebo testovací kód ho nepoužíva.
- Parallelne existuje `experimental/backtest/` s vlastným engine,
  walk-forward, costs, metrics a 56 testami (všetky zelené).

## Možnosti

1. **Archivovať** do `docs/archive/` a odstrániť z balíčka (odporúčané).
2. Zmazať úplne.
3. Označiť ako legacy a ponechať v balíčku.

## Rozhodnutie

Možnosť 1 — archivovať. Kód je mŕtvy, ale archivácia je bezpečnejšia než
mazanie; odstránenie z importov balíčka sa urobí v Fáze 1, keď sa do
`investment_engine/backtesting` povýši funkčný sandbox.

## Následky

- Žiadna zmena kódu v tomto ADR (Fáza 0).
- Fáza 1: presunúť súbor do `docs/archive/`, upraviť `__init__.py`.
- Rollback: obnoviť súbor zo gitu.

## Overenie

- `grep` → jediný import je v `backtesting/__init__.py`.
- `py -3.12 -c "import importlib.util as u; print(bool(u.find_spec('vectorbt')))"` → `False`.
