# Invest Standalone

Standalone portfolio assistant for **Windows, Linux and macOS** - one Rust binary, no plugin host needed.

Part of the Invest family:

- **invest-standalone** (this repo) - the standalone CLI app
- [invest-harness-plugins](../invest-harness-plugins) - Cindy plugin + MCP server for other harnesses

## Install

```bash
# Build (Windows: .\build.ps1, Linux/macOS: ./build.sh)
cargo build --release

# Initialize config + API keys in your user profile (never the project dir)
./target/release/invest init

# Check it works
./target/release/invest health
```

`invest init` writes to your user profile:
- Linux/macOS: `~/.config/invest-connector/` (config), `~/.local/share/invest-connector/` (data)
- Windows: `%APPDATA%\invest-connector\`

Broker API keys belong in the OS keyring (macOS Keychain, Windows Credential Manager, Linux Secret Service).

## Commands

| Command | What it does |
|---|---|
| `invest analyze [--format markdown\|json]` | Full analysis cycle: signals, risk, decisions, report |
| `invest health` | Quick portfolio + connectivity check |
| `invest portfolio [--detail]` | Positions and P&L |
| `invest market` | Indices, VIX, breadth |
| `invest signals [--symbol X]` | RSI / MA crossover signals |
| `invest risk` | VaR, concentration, correlation, liquidity |
| `invest earnings [--days N]` | Upcoming earnings for holdings |
| `invest trade SYMBOL buy N [--limit P]` | Evaluate a trade with pre-trade risk checks (paper by default) |
| `invest pie --risk moderate --max-stocks 10 [--save]` | Build a 100% pie allocation from scored candidates |
| `invest alerts set AAPL --tp 500 --sl -100 [--trailing 5]` | Boundary alerts (take profit / stop loss / trailing) |
| `invest alerts list\|check\|remove` | Manage alert rules |
| `invest news [--hours 28] [--symbols AAPL,MSFT]` | Recent news |
| `invest daemon [--interval-minutes 360] [--once]` | Scheduled runs with day-to-day continuity |
| `invest reports` | Stored run history |
| `invest config [--effective]` | Show configuration |
| `invest init [--brokers trading212,alpaca] [--force]` | Create config + keys in the user profile |

## Configuration

`config.example.yaml` documents every setting; a copy is written to the user profile by `invest init`.
Environment overrides use the `INVEST__` prefix (double underscore for nesting), e.g. `INVEST__TRADING__PAPER_TRADING=false`.

Defaults are safe: paper trading on, broker keys empty, 10% max position, 25% max sector.

## Brokers

- Trading212 (account + positions)
- Alpaca (interface)
- Interactive Brokers (interface)

## Tests

```bash
cargo test --workspace   # 19 tests
```

## License

MIT
