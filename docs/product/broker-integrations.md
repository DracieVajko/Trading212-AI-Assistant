# Broker integrations

Status: research + four adapters (manual, Alpaca, IBKR, Saxo), 2026-12-05.

**Verification honesty:** only `manual` and `t212` run in production. Alpaca,
IBKR and Saxo are built from vendor documentation plus mocked unit tests — no
live or paper account was available, so treat their output as unconfirmed
until someone with an account runs the shape probe below.
Scope: which brokers expose a usable trading API, what it takes to support
them here, and how the adapter layer is wired.

Everything below was checked against the vendor's own documentation on
2026-12-05 unless a different date is stated. Prices, rate limits and
onboarding rules change; re-check before relying on them.

## Adapter contract

`investment_engine/brokers/base.py` defines the minimal surface:

| Member | Purpose |
|---|---|
| `name`, `supports_orders` | identity and capability flag |
| `verification` | `in-use`, `paper-verified` or `unverified` |
| `account_summary()` | `BrokerSummary` (equity, cash, positions, notes) |
| `positions()` | list of `Holding` |
| `order_history()` | normalized order rows |
| `place_market_order()` | market buy/sell |
| `place_bracket()` | entry + stop + target |
| `cancel()` | cancel one order |

Adapters that cannot trade raise `BrokerOrderError`; missing configuration
raises `BrokerConfigError`. Both messages are safe to print: they name the
missing variable, never its value.

`investment_engine/brokers/registry.py` maps a name to an adapter:

- `manual` — CSV/JSON/XLSX holdings export, read-only, no order path.
- `alpaca` — Alpaca Trading API v2, paper by default, live orders gated.
- `ibkr` — IBKR Client Portal Web API through the local gateway.
- `saxo` — Saxo OpenAPI, simulation by default, live orders gated.
- `t212` — not wrapped here; it keeps its full pipeline in
  `portfolio_ai_assistant.py` (reconciliation, live gates, audit DB).

## Broker matrix

| Broker | Public API | Paper / sandbox | Notes | Verdict |
|---|---|---|---|---|
| Trading 212 | Yes, beta | Demo account | Only Invest and Stocks ISA; live accounts accept market orders only | already integrated |
| Alpaca | Yes, REST v2 + streaming | Full paper account, free | US equities/ETFs/options/crypto; global paper signup | **implemented, unverified** |
| Interactive Brokers | Yes: TWS API, Web API (REST + WebSocket), FIX | Paper account with separate credentials | Broadest market access; Web API needs a local gateway process | **implemented, unverified** |
| Saxo Bank | Yes, OpenAPI REST | Simulation environment (`gateway.saxobank.com/sim`) | EU/UK retail, OAuth2, rich order model | **implemented, unverified** (no bracket) |
| TradeStation | Yes, WebAPI v3 | Simulator/sandbox | US-centric, OAuth2, API key requires onboarding | later |
| Tiger Brokers | Yes, official Python/Java SDK | Paper account | US/HK/SG/AU/CN; API free after funding | later |
| Scalable Capital | MCP server + CLI | none documented | Every order needs a fresh confirmation in the Scalable app; EU retail | watch |
| DEGIRO | No official API | — | CSV exports only; community clients use private endpoints and breach terms | file import only |
| XTB | No | — | API discontinued 2025-03-14 | file import only |
| Revolut | No stock API | — | Brokerage is UI-only; only Revolut X crypto has REST | file import only |
| Trade Republic | No public API | — | Community servers reverse-engineer private endpoints | file import only |

Sources:

- Alpaca authentication and paper host: <https://docs.alpaca.markets/us/docs/authentication>
- Alpaca orders: <https://docs.alpaca.markets/us/reference/getallorders-1>
- IBKR Web API paper account: <https://www.interactivebrokers.com/docs/web-api/authentication/paper>
- IBKR positions: <https://www.interactivebrokers.com/docs/web-api/v1/endpoints/portfolio/positions>
- IBKR place order: <https://www.interactivebrokers.com/docs/web-api/v1/endpoints/orders/place-order>
- IBKR brackets (`cOID` / `parentId`): <https://www.interactivebrokers.com/docs/web-api/v1/endpoints/orders/bracket-orders-oca-groups>
- Saxo OpenAPI orders: <https://www.developer.saxo/openapi/referencedocs/trade/v2/orders>
- Saxo positions: <https://www.developer.saxo/openapi/referencedocs/port/v1/positions>
- Saxo balances: <https://www.developer.saxo/openapi/referencedocs/port/v1/balances>
- Saxo instrument search: <https://www.developer.saxo/openapi/referencedocs/ref/v1/instruments>
- TradeStation API: <https://api.tradestation.com/docs/>
- Tiger OpenAPI SDK: <https://github.com/tigerfintech/openapi-python-sdk>
- Scalable agentic investing: <https://help.scalable.capital/en/agentic-investing-aac939f8/how-are-orders-approved-and-protected-when-using-scalabl-d16595b5>
- XTB API retirement: <https://www.xtb.com/en/help-center/our-platforms-5/does-xtb-offer-investment-automation-tools>
- DEGIRO no API: DEGIRO helpdesk statement, repeated by <https://fortunest.ai/guides/degiro-mcp-claude-chatgpt.html>
- Trading 212 API scope (Invest/Stocks ISA, market orders on live accounts):
  third-party comparison checked 2026-12-01,
  <https://sophronepsis.com/en/comparador.html> — confirm in the T212 API docs
  before relying on it

## Alpaca adapter

File: `investment_engine/brokers/alpaca.py`. Plain `requests`, no vendor SDK.

Configuration (names only; values live in the secrets file outside the repo):

| Variable | Meaning |
|---|---|
| `ALPACA_API_KEY_ID` | key id |
| `ALPACA_API_SECRET_KEY` | secret |
| `ALPACA_PAPER` | `0` switches to the live host; default `1` (paper) |
| `ALPACA_LIVE_ORDER_ENABLED` | `1` enables live order submission |
| `ALPACA_LIVE_ACK` | must equal `I_UNDERSTAND_LIVE_TRADING` |

Behaviour:

- Paper orders are allowed because Alpaca simulates them; no real money moves.
- Live orders require **both** switches, matching the T212 live gate.
- `place_bracket` sends `order_class=bracket` with `take_profit.limit_price`
  and `stop_loss.stop_price`, `time_in_force=gtc`.
- Currency conversion uses static anchors by default; inject `fx_to_eur` to
  override. Unknown currencies are reported as `unresolved-native` and the
  summary says the values were not converted.
- HTTP errors surface as `BrokerOrderError("alpaca HTTP <code>: <message>")`
  with the broker's own message only. Headers are never echoed.

## CLI

```cmd
py -3.12 scripts/broker.py list
py -3.12 scripts/broker.py status   --broker alpaca
py -3.12 scripts/broker.py positions --broker alpaca
py -3.12 scripts/broker.py orders   --broker alpaca --limit 20
py -3.12 scripts/broker.py clock    --broker alpaca
py -3.12 scripts/broker.py order    --broker alpaca --symbol AAPL --qty 1 --side buy
py -3.12 scripts/broker.py order    --broker alpaca --symbol AAPL --qty 1 --side buy --confirm
```

`order` without `--confirm` prints the ticket and places nothing. With
`--confirm` the adapter's own gates still apply, so a live order also needs
`ALPACA_LIVE_ORDER_ENABLED=1` and `ALPACA_LIVE_ACK`.

Manual holdings work through the same CLI:

```cmd
py -3.12 scripts/broker.py positions --broker manual --holdings data/manual_holdings.json
```

## IBKR adapter

File: `investment_engine/brokers/ibkr.py`. Requires the local **Client Portal
Gateway** (a Java process from IBKR) to be running and logged in.

| Variable | Meaning |
|---|---|
| `IBKR_BASE_URL` | gateway base, default `https://localhost:5000/v1/api` |
| `IBKR_ACCOUNT_ID` | trading account; default = first from `/portfolio/accounts` |
| `IBKR_GATEWAY_TOKEN` | optional SSO bearer token; the gateway cookie is the usual auth |
| `IBKR_PAPER` | `1`/`0`; default detects paper from the account id (`DU…` is paper) |
| `IBKR_LIVE_ORDER_ENABLED` / `IBKR_LIVE_ACK` | live order gates |

Notes:

- TLS is not verified by default because the local gateway uses a self-signed
  certificate; pass `verify_tls=True` if yours is trusted.
- Orders are resolved from a symbol to a `conid` with
  `/iserver/secdef/search`, preferring `STK`/`ETF`.
- Brackets use one POST with a parent `cOID` and `parentId` on the stop and
  target legs, which is IBKR's documented attached-order form.
- IBKR may answer a valid order with a **reply message** that has to be
  confirmed. The adapter returns that payload unchanged; it does not
  auto-confirm warnings. Confirm it deliberately in the gateway UI or add a
  reply step when you decide the policy.

## Saxo adapter

File: `investment_engine/brokers/saxo.py`. Simulation host by default.

| Variable | Meaning |
|---|---|
| `SAXO_ACCESS_TOKEN` | bearer token from the developer portal or an OAuth2 flow |
| `SAXO_ACCOUNT_KEY` | account key; default = first from `/port/v1/accounts/me` |
| `SAXO_PAPER` | `0` switches to the live gateway |
| `SAXO_LIVE_ORDER_ENABLED` / `SAXO_LIVE_ACK` | live order gates |

Notes:

- Tokens expire (24 h tokens, 1 h refresh cycles). This adapter does not
  refresh them; a long-running watchdog needs an external refresh step.
- Instruments are found with `/ref/v1/instruments`; the order uses the
  returned `Identifier` as `Uic`.
- Market orders only. **Bracket orders are refused** on purpose: Saxo models
  them as related orders and that flow needs a paper-verified design.
- Trading requires the token's `Personal: Write` permission.

## Recommended order of work

1. **Alpaca** — done: simplest REST surface, free paper account, good for
   testing the shared contract.
2. **Interactive Brokers Web API** — done (gateway-based). Next step is a
   reply-confirmation policy and gateway lifecycle handling in the watchdog.
3. **Saxo OpenAPI** — done for reads and market orders. Next step is the
   related-order bracket flow, verified in the simulation environment.
4. **File import** for DEGIRO/XTB/Revolut/Trade Republic — they have no
   official API, so the manual adapter is the honest integration. Their CSV
   exports differ, so each needs a column map, not a network client.

## Ledger import (DEGIRO, XTB)

`investment_engine/brokers/ledger.py` rebuilds positions from transaction
exports for brokers that have no API.

```cmd
py -3.12 scripts/import_holdings.py --file Transactions.csv --format auto
py -3.12 scripts/import_holdings.py --file cash_operations.xlsx --format xtb
py -3.12 scripts/import_holdings.py --file Transactions.csv --symbol-map isin_map.json
```

| Source | File | How positions are rebuilt |
|---|---|---|
| DEGIRO | `Transactions.csv` (English 2023+ header) | signed `Quantity` (buy +, sell −), average cost from `Price`, valuation from `Value EUR` |
| XTB | `Cash operations` CSV or XLSX | buy/sell rows only; quantity from `Shares` or the `OPEN BUY 6 @ 301.50` comment |

Rules and limits:

- Cash rows (deposits, dividends, fees, FX legs) are skipped.
- Average cost is the weighted buy price of the **remaining** shares: a sale
  reduces the cost basis proportionally instead of re-averaging.
- DEGIRO exports no ticker, so the symbol is the **ISIN**. Use `--symbol-map`
  (JSON `{"US0378331005": "AAPL"}`) to map it to a ticker.
- Value is the **last traded price × net quantity**, not a live quote. The JSON
  records `"valuation": "last_trade_price"` and the CLI prints a note.
- The import reports `rows_used / rows_read`; a wrong parse is visible.
- Revolut and Trade Republic statements carry no share quantity, so they
  cannot rebuild positions. Export a holdings table with symbol + quantity and
  the generic loader will map the common column names.

## Verification status and reporting a bug

No maintainer account exists for Alpaca, IBKR or Saxo. The adapters are
therefore **unverified**: they encode what the vendor docs said on 2026-12-05
and are covered by mocked tests. `scripts/broker.py list` prints the status,
and every command on an unverified adapter writes a warning to stderr.

When a mapping is wrong, run the read-only shape probe against a **paper or
simulation** account:

```cmd
py -3.12 scripts/broker_smoke.py --broker alpaca --out smoke_alpaca.json
```

The report contains counts, field names, currencies and error types — never
balances, quantities or account ids (digit runs are replaced with `<n>`).

Include in the PR or issue:

1. the probe JSON,
2. the exact CLI command,
3. the vendor doc page you checked,
4. the smallest anonymized response that reproduces the wrong mapping
   (replace every number and id).

A PR that adds a fixture to `tests/test_brokers_*.py` plus fixes the mapping is
the fastest path: the tests run offline, so a real account is only needed once.

## Security rules for any new adapter

- Credentials only from the environment/secrets file; never in `broker_config`.
- Never log headers, tokens or full request bodies.
- Orders behind an explicit switch, default off for live.
- Paper/simulation first; a live smoke test is a human decision.
- No order placement in tests: mock the transport.
