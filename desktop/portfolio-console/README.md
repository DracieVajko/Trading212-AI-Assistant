# Portfolio Console (Rust desktop app)

A native Rust desktop app (egui, no webview) to configure, run and watch this
repository's portfolio assistant. It is a sibling of the Python CLI, not a
replacement for it.

The look follows the OpenDesign manuscript: a dark slate canvas, a narrow
navigation rail, emerald accents and rounded cards.

## What it does

| Tab | Purpose |
|---|---|
| Dashboard | Live/demo summary tiles, draggable widgets, equity charts with range picker and hover readout, watchdog controls, 14-day activity chart, latest digest, log tail |
| Portfolio | Large live/demo equity charts (1D / 1W / 1M / 6M / 1Y / YTD / MAX, hover P&L/min/max) and snapshot history |
| Runs | Browse every text artifact under `reports/` (newest first) and preview it |
| News | Newest news artifacts under `reports/ai_context` and `reports/current`, with preview |
| Schedule | Edit `watchdog.json` (times, days, command, timeout, catch-up), start/stop the watchdog |
| Tools | Key status (names only), rules editor, training-pack export/merge, price backfill, command output |
| Config | Broker & execution, strategy & assistant fields, watchlist editor, masked API keys, full `portfolio_config.json` tree |
| System | Startup mode, system tray, app launcher, autostart at login, console settings and paths |

API keys are typed only into masked fields (Config → **API keys**) and are
written straight to the owner-only secrets file; values are never read back or
shown. The Tools tab runs `scripts/secrets_cli.py status`, which prints key
names and set/missing only.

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
| `--normal` / `--minimized` / `--maximized` / `--tray` | Startup window mode for this launch (`--tray` starts hidden with only the tray icon visible) |

Starting a second instance while Portfolio Console is already running brings
the existing window to the front (even when it is hidden in the tray) and
exits the new process. Release Windows builds use the GUI subsystem, so no
console window opens behind the app.

On Windows the Rust toolchain may default to MSVC; if no Visual Studio linker
is installed, use the GNU toolchain:

```cmd
cargo +stable-x86_64-pc-windows-gnu build --release -p console-app
```

Linux additionally needs the usual GUI dev packages (`libxkbcommon-dev`,
`libwayland-dev`, `libx11-dev`). macOS builds with Xcode command line tools.

## Find the app in OS search

System → **Install launcher**, or `console-cli launcher install`, registers the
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

## System tray

Windows and macOS get a tray icon (`tray-icon` crate); Linux builds without the
GTK/AppIndicator dependency run without a tray and `--tray` falls back to a
minimized taskbar window.

| Action | What it does |
|---|---|
| Left-click tray icon | Toggle the main window |
| Open Portfolio Console | Show and focus the window |
| Hide window | Hide to the tray |
| Start watchdog / Stop watchdog | Same process control as the UI |
| Open reports folder | Open `reports/` in the file manager |
| Quit Portfolio Console | Allow the close and exit the process |

With **Minimize to tray when closing** enabled (default), the window's close
button hides the app instead of quitting. **Show tray icon** and both tray
settings live in `.portfolio-console.json`; System → *System* toggles them and
shows the live tray state (or the reason it is unavailable).

## Autostart at login

System → **Start with system** plus **Apply startup** writes one per-user
entry, no admin rights:

| OS | Entry | Format |
|---|---|---|
| Windows | `%APPDATA%\Microsoft\Windows\Start Menu\Programs\Startup\Portfolio Console.lnk` | Shortcut via WScript.Shell (Startup Apps shows it as **Portfolio Console**) |
| Linux | `~/.config/autostart/portfolio-console.desktop` | XDG autostart entry |
| macOS | `~/Library/LaunchAgents/com.portfolio-console.app.plist` | LaunchAgent plist |

Every entry starts `<exe> --repo "<repo>"` and adds the startup-mode flag:
`--minimized`, `--maximized` or `--tray` (nothing for normal). The System page
shows the actual command and an `installed` / `update needed` badge; changing
the startup mode or moving the app marks the entry outdated until you click
**Apply startup**. Older `portfolio-console.cmd` entries from previous builds
are recognised as outdated and removed when you apply the new shortcut.

Console-only settings are stored in the gitignored
`desktop/portfolio-console/.portfolio-console.json`:

| Key | Default | Meaning |
|---|---|---|
| `startup_mode` | `normal` | `normal`, `minimized`, `maximized` or `tray` |
| `close_to_tray` | `true` | Hide to tray on window close instead of quitting |
| `show_tray_icon` | `true` | Create the tray icon when the platform supports it |
| `python_launcher` | `py -3.12` (Windows), `python3` | Command used to run Python scripts |
| `widgets` | all six | Dashboard widget order / visibility |
| `equity_range` | `MAX` | Last selected chart range |

## Measured footprint (release build, Windows, 2026-12-25)

Idle app 7 s after launch (sidebar UI + system tray, OpenGL/glow renderer):
**~116 MB working set, ~132 MB private, 18 threads**, 0 % idle CPU, release
binary **8.4 MB**. The earlier 2026-12-09 build without the sidebar and tray
measured 74–93 MB working set; eframe's default wgpu renderer used 274–298 MB
on this machine, which is why the app pins `Renderer::Glow`.

The app does not embed an AI model: inference runs on the Python side, and the
console only spawns short-lived Python commands when you press Start/Stop.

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
crates/console-app    egui/eframe front end (single binary, no webview):
                      app.rs (screens/state), charts.rs (equity/activity
                      charts), theme.rs (tokens/widgets/icons), tray.rs
                      (system tray + folder opening)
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
console-cli autostart enable --mode tray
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

- `cargo test -p console-core`: 78 tests (config paths, atomic save, schedule
  math incl. weekends, run scanning/filtering, latest digest, runs-per-day
  bucketing, equity range filtering and stats, news filtering/order, rules
  JSON validation and safe save, training-pack listing/sorting and command
  shapes, launcher/autostart paths including the tray startup mode, entry
  rendering and state detection for all three OSes, plus a real Windows `.lnk`
  round-trip through the shell). `cargo test -p console-cli`: 10 tests.
- `cargo fmt --all -- --check` and
  `cargo clippy --workspace --all-targets -- -D warnings`: clean.
- Release build on Windows (MSVC toolchain) copied to
  `dist\portfolio-console.exe`.
- Live Windows smoke test of the release build: window opens with the new
  sidebar/charts, tray icon active, range picker and hover readout work,
  close hides to tray (process stays alive), a second launch restores the
  hidden window and exits 0, and `--tray` starts hidden and restores the same
  way.
- Linux/macOS GUI runs and tray interaction were not executed on those OSes;
  the tray backend is compiled only for Windows/macOS and Linux uses the
  documented fallback. The `rust-app` CI job still type-checks the app on
  Linux.
