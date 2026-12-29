# Manual (quick guide)

This is a practical overview. Read `DISCLAIMER.md` first.

## What the app does
- **Dashboard** - status, latest summary, watchdog/runs.
- **Portfolio** - holdings and value charts.
- **Reports** - generated analysis files (open a report to read it).
- **News** - news items used by the analysis.
- **Schedule** - when automatic runs happen (watchdog). Market-hour recommendations are local-time suggestions.
- **Tools** - API key presence check (never shows values), rules editor, training data export/merge, price backfill.
- **Settings** - broker/environment, demo/live toggles, order caps, watchlist, providers/models.

## Safe setup (recommended)
1. Keep **demo enabled** and **live disabled** until you have reviewed several runs.
2. Add broker/AI keys via the secrets menu (`settings.bat` -> secrets) or the documented secrets file; keys are never shown in the UI.
3. Set conservative caps: max order, max sell, max daily orders/loss, and keep a sell profit/fees buffer.
4. Run manually first (`run.bat full` / console Run) and read the report before enabling automation.
5. Enable the watchdog only after you trust the schedule and caps.

## Live trading (hazardous)
- Live orders move real money. Confirm the environment, caps and kill switches before turning live on.
- The app enforces guardrails (caps, reconciliation checks, order ledger, sell % of position), but guardrails cannot prevent all losses or bad fills.
- You can stop automation from the Schedule tab or by disabling execution in Settings.

## Per-symbol strategy controls
Configured in settings.day_trader.symbol_profiles (and editable in Settings -> Symbol strategies):
`json
{"symbol":"NVDA","horizon":"short_term","aggressiveness":95,"news_reactive":true,"allow_short":false,"manual_override":true,"min_sell_net_profit_eur":1.0}
`
- ggressiveness 0-100: higher = react to smaller moves (higher risk/more trades).
- horizon: short_term or long_term.
- 
ews_reactive: react more to fresh news for that symbol.
- llow_short: manual flag (default false). Real short opening requires broker support; spot sells remain protected.
- manual_override: this profile takes precedence over normal bot rules for the symbol.
- min_sell_net_profit_eur: do not sell that symbol below this estimated net profit buffer (fees/FX).

## Data & privacy
- Secrets stay in the local secrets file (gitignored). Reports/logs may contain portfolio data; treat them as private.
- "API keys" in the console shows presence only, never values.

## Troubleshooting
- No runs: check Schedule/Watchdog status and `logs/watchdog.log`.
- No orders: see the run log, order ledger/audit DB, and guard reasons (reconciliation, caps, no trigger).
- Wrong numbers: verify broker connection and `data/portfolio_performance.toml`.
