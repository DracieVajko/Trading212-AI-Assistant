# Portfolio Console (Rust desktop app)

A small native app for managing this repo's configuration and watching what
runs produce. It is a sibling of the Python CLI, not a replacement for it.

## What it does

| Tab | Purpose |
|---|---|
| Dashboard | Broker/environment, demo/live toggles, watchdog PID, next run, watchdog log tail, 14-day activity chart |
| Config | Edit broker, environment, demo/live accounts, order caps; raw JSON view |
| Runs | Browse every text artifact under `reports/` (newest first) and preview it |
| News | Newest news artifacts under `reports/ai_context` and `reports/current`, with preview |
| Tools | Key status (names only), rules editor, training-pack export/merge, price backfill |
| Schedule | Edit `watchdog.json` (times, days, command, timeout), start/stop the watchdog |
| Settings | Python launcher, startup window (normal/minimized/maximized), app launcher, autostart at login |

It never touches secrets: keys stay in the secrets file managed by the Python
side. The Tools tab may run `scripts/secrets_cli.py status`, which prints key
names and set/missing only - values are never read or shown.

## Build and run

Windows (release build copied to `dist\portfolio-console.exe`):

```cmd
cd desktop\portfolio-console
.\build.ps1
dist\portfolio-console.exe --repo C:\path\to\PortfolioAI_Assistant
```

Linux/macOS:

```sh
cd desktop/portfolio-console
./build.sh
dist/portfolio-console --repo /path/to/PortfolioAI_Assistant
```

Or with plain cargo:

```cmd
cargo build --release -p console-app
target\release\console-app.exe --repo C:\path\to\PortfolioAI_Assistant
```

Arguments:

| Flag | Meaning |
|---|---|
| `--repo <path>` | Repository root (default: walk up from the working dir looking for `portfolio_config.json`) |
| `--normal` / `--minimized` / `--maximized` | Startup window mode for this launch |

On Windows the Rust toolchain may default to MSVC; if no Visual Studio linker
is installed, use the GNU toolchain:

```cmd
cargo +stable-x86_64-pc-windows-gnu build --release -p console-app
```

Linux additionally needs the usual GUI dev packages (`libxkbcommon-dev`,
`libwayland-dev`, `libx11-dev`). macOS builds with Xcode command line tools.

## Find the app in OS search

Settings → "Install launcher", or `console-cli launcher install`, registers the
app with the operating system (per user, no admin rights). Every entry embeds
the absolute executable and repository path, so it opens the right project from
any working directory.

| OS | Launcher | How to open |
|---|---|---|
| Windows | `%APPDATA%\Microsoft\Windows\Start Menu\Programs\Portfolio Console.lnk` | Type `Portfolio Console` in Start / Search |
| Linux | `~/.local/share/applications/portfolio-console.desktop` + icon in `~/.local/share/icons/hicolor/256x256/apps/` | App menu / search for `Portfolio Console` |
| macOS | `~/Applications/Portfolio Console.app` | Spotlight / Launchpad |

`console-cli launcher status` reports whether it is `up to date`, `outdated`
(moved binary or different repo) or `not installed`; `remove` deletes it.

## Autostart at login

Settings → "Autostart at login" writes one per-user entry, no admin rights:

| OS | Entry | Format |
|---|---|---|
| Windows | `%APPDATA%\Microsoft\Windows\Start Menu\Programs\Startup\Portfolio Console.lnk` | Shortcut via WScript.Shell (Startup Apps shows it as **Portfolio Console**) |
| Linux | `~/.config/autostart/portfolio-console.desktop` | XDG autostart entry |
| macOS | `~/Library/LaunchAgents/com.portfolio-console.app.plist` | LaunchAgent plist |

Every entry starts `<exe> --repo "<repo>"` and adds `--minimized` or
`--maximized` according to the startup window setting. The settings page shows
the actual command and an `installed` / `update needed` badge; changing the
window mode or moving the app marks the entry outdated until you click **Apply
autostart**. Older `portfolio-console.cmd` entries from previous builds are
recognised as outdated and removed when you apply the new shortcut.

## Measured footprint (release build, Windows, 2026-12-09)

Idle app started with `--minimized`, 4 s after launch, three samples:

| Renderer | Working set | Private | Threads | CPU at startup |
|---|---|---|---|---|
| wgpu (eframe default) | 274–298 MB | 454–473 MB | 28 | 1.2–1.7 s |
| **glow / OpenGL** | **74–93 MB** | **102–115 MB** | 10–13 | 0.6 s |

Idle CPU with the glow build: **0 s over 10 s** (no continuous repaint).
The release binary is 11.5 MB.

The app uses `Renderer::Glow` for this reason. It does not embed an AI model:
inference runs on the Python side, and the console only spawns short-lived
Python commands when you press Start/Stop.

Further options (not done, needs a reason): disabling `accesskit` and unused
eframe features, or shrinking the default font set. The wins there are small
next to the renderer change, and the feature juggling risks the Linux build,
which cannot be compiled on this Windows machine.

## Architecture

```
crates/console-core   UI-free logic (config JSON, schedule math, run scanning,
                      news/rules/training-pack helpers, autostart rendering,
                      launcher commands) + unit tests
crates/console-cli    headless CLI reusing the core (config, watchlist, runs,
                      schedule, autostart)
crates/console-app    egui/eframe front end (single binary, no webview)
```

`console-core` has no GUI dependencies, so `cargo test -p console-core` runs
headless (and in CI). The app crate is built and smoke-tested on a desktop.

## CLI (`console-cli`)

```cmd
console-cli show
console-cli config get settings.day_trader.execution.live_enabled
console-cli config set settings.day_trader.execution.max_order_eur 250
console-cli config unset settings.day_trader.execution.live_max_order_eur
console-cli watchlist add AAPL MSFT
console-cli watchlist remove MSFT
console-cli runs --limit 5 --kind digest --query 2026-12
console-cli schedule add 08:00
console-cli schedule remove 08:00
console-cli schedule list
console-cli autostart status
console-cli autostart enable --mode minimized
console-cli autostart disable
console-cli launcher status
console-cli launcher install
console-cli launcher remove
```

`--repo <path>` works before or after the command. Paths are dotted paths from
the root of `portfolio_config.json`; values are parsed as JSON when possible
(`true`, `250`, `["A"]`) and as strings otherwise (`08:30`). The CLI never
reads or prints secrets.

Why egui: this is a technical dashboard with a handful of screens, not a
content product. Immediate-mode egui gives one binary, no webview, no Node
toolchain, low idle memory and fast iteration. Tauri would add a webview
process for little benefit here.

## Verified

- `cargo test -p console-core`: 75 tests (config paths, atomic save, schedule
  math incl. weekends, run scanning/filtering, latest digest, runs-per-day
  bucketing, news filtering/order, rules JSON validation and safe save,
  training-pack listing/sorting and command shapes, launcher/autostart paths,
  entry rendering and state detection for all three OSes, plus a real Windows
  `.lnk` round-trip through the shell). `cargo test -p console-cli`: 10 tests.
- `cargo build --release -p console-app` on Windows (GNU toolchain) and a
  5-second startup smoke test with `--minimized` (process stayed alive, no
  errors).
- `cargo check --target x86_64-unknown-linux-gnu` for both crates: type-checks
  for Linux from this machine (no window is opened).
- CI: `rust-core` (fmt + core tests) and `rust-app` (`cargo check`) jobs.
- Not verified: actually running the GUI on Linux/macOS, and interacting with
  a running watchdog from the app on those systems.
