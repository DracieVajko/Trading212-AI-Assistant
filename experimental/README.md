# Experimental backtest sandbox

The backtest engine has been promoted to `investment_engine/backtesting/`.
This directory keeps only research configs in `backtest/config/` and a
thin compatibility wrapper in `backtest/__init__.py`.

Tests live in `tests/backtest/` and run with the main suite:

```cmd
py -3.12 -m pytest tests/backtest -q
```
