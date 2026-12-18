# Invest Standalone

Standalone portfolio assistant for **Windows, Linux and macOS** - one Rust binary (CLI + engine), no plugin host needed.

Part of the Invest family:

- [Trading212-AI-Assistant](https://github.com/DracieVajko/Trading212-AI-Assistant) - the PC app (Python assistant + this Rust standalone under `standalone/`)
- [invest-harness-plugins](https://github.com/DracieVajko/invest-harness-plugins) - Cindy plugin + MCP server for other harnesses

Same engine, different harness.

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

It creates `config.yaml` and `internal_keys.json` (engine/MCP/webhook keys, owner-only permissions). Broker API keys are entered in `config.yaml` (or with the Cindy settings page of the plugin) - they are not stored in an OS keyring.

## Commands

| Command | What it does |
|---|---|
| `invest analyze [--format markdown\|json\|html]` | Full analysis cycle: signals, risk, decisions, report |
| `invest health` | Quick portfolio + connectivity check |
| `invest portfolio [--detail]` | Positions and P&L |
| `invest market` | Indices, VIX, breadth, sector performance |
| `invest signals [--symbol X]` | RSI / EMA crossover signals |
| `invest risk` | VaR, concentration, correlation, liquidity |
| `invest earnings [--days N]` | Upcoming earnings for holdings |
| `invest trade SYMBOL buy\|sell N [--limit P]` | Evaluate a trade with pre-trade risk checks (paper by default) |
| `invest pie --risk moderate --max-stocks 10 [--save]` | Build a 100% pie allocation from scored candidates |
| `invest alerts set AAPL --tp 500 --sl -100 [--trailing 5]` | Boundary alerts (take profit / stop loss / trailing) |
| `invest alerts list\|check\|remove` | Manage alert rules |
| `invest news [--hours 28] [--symbols AAPL,MSFT]` | Recent news |
| `invest daemon [--interval-minutes 360] [--once]` | Scheduled runs with day-to-day continuity |
| `invest reports` | Stored run history |
| `invest config [--effective]` | Show configuration |
| `invest init [--brokers trading212] [--force]` | Create config + keys in the user profile |

Global options: `--config <path>`, `--data-dir <dir>`, `--log-level <level>`.

## Configuration

`config.example.yaml` documents every setting; a copy is written to the user profile by `invest init`.
Environment overrides use the `INVEST__` prefix (double underscore for nesting), e.g. `INVEST__TRADING__PAPER_TRADING=false`.

Defaults are safe: paper trading on, broker keys empty, 10% max position, 25% max sector.

## Brokers

- **Trading212** - account, positions, orders (demo and live; API key + secret, demo host for demo keys)
- Alpaca / Interactive Brokers are not implemented in this build; only the configured Trading212 broker is registered.

## Tests

```bash
cargo test --workspace   # 28 tests
cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings
```

## License

MIT
