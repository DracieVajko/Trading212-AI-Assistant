# Broker integrations

Status: research + first adapter, 2026-12-05.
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
- `t212` — not wrapped here; it keeps its full pipeline in
  `portfolio_ai_assistant.py` (reconciliation, live gates, audit DB).

## Broker matrix

| Broker | Public API | Paper / sandbox | Notes | Verdict |
|---|---|---|---|---|
| Trading 212 | Yes, beta | Demo account | Only Invest and Stocks ISA; live accounts accept market orders only | already integrated |
| Alpaca | Yes, REST v2 + streaming | Full paper account, free | US equities/ETFs/options/crypto; global paper signup | **implemented** |
| Interactive Brokers | Yes: TWS API, Web API (REST + WebSocket), FIX | Paper account with separate credentials | Broadest market access; Web API needs a local gateway process | next candidate |
| Saxo Bank | Yes, OpenAPI REST | Simulation environment (`gateway.saxobank.com/sim`) | EU/UK retail, OAuth2, rich order model | strong EU candidate |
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
- Saxo OpenAPI orders: <https://www.developer.saxo/openapi/referencedocs/trade/v2/orders>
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

## Recommended order of work

1. **Alpaca** — done: simplest REST surface, free paper account, good for
   testing the shared contract.
2. **Interactive Brokers Web API** — biggest coverage; needs a local gateway
   process, so the adapter should own its lifecycle and health check.
3. **Saxo OpenAPI** — best EU alternative; OAuth2 token refresh and the
   `Uic`/`AssetType` instrument model need a small mapping layer.
4. **File import** for DEGIRO/XTB/Revolut/Trade Republic — they have no
   official API, so the manual adapter is the honest integration. Their CSV
   exports differ, so each needs a column map, not a network client.

## Security rules for any new adapter

- Credentials only from the environment/secrets file; never in `broker_config`.
- Never log headers, tokens or full request bodies.
- Orders behind an explicit switch, default off for live.
- Paper/simulation first; a live smoke test is a human decision.
- No order placement in tests: mock the transport.
