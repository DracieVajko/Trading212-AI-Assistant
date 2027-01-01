# Portfolio Console

The desktop app of Portfolio AI Assistant (Rust, egui, no browser inside). It
configures, runs and watches the analysis; the analysis itself runs in Python.
Ready-made downloads and the install steps are in the
[main README](../../README.md#install-no-building).

## Pages

| Page | What it is for |
|---|---|
| Dashboard | Live and demo value, next automatic run, order mode, and panels you can add, hide and drag |
| Portfolio | Value over time (1 day to everything), open positions, history table |
| Reports | Every report as formatted text, with search and type filter |
| News | Headlines used by the latest analysis, with links |
| Schedule | Times and days of automatic runs, start and stop |
| Tools | Price history download, training data, own rules, command output |
| Settings | Orders and limits, analysis, watchlist, keys, every other setting |
| App | Theme, accent colour, text size, language, updates, startup, files |

**Run analysis** reads the account and writes a report. The app switches the live
order flags of every command it starts to `0`, so a button never places a real
order. Only automatic runs (Schedule) can, and only within the limits in
Settings. Turning on the live account asks for a confirmation.

Settings change only after **Save**; an unreadable settings file is never
overwritten. Values you did not touch, and their order in the file, stay.

Keys are typed into masked fields and go straight to the owner-only secrets
file. Saved values are never shown again.

The result of a period leaves out the deposits and withdrawals the broker
reports. A percentage is left out when the value still jumped by more than 15 %
between two reports, for example after a demo reset.

## Build from source

Needs Rust (stable). Linux also needs `libxkbcommon-dev libwayland-dev
libx11-dev`, macOS the Xcode command line tools.

| System | Command | Result |
|---|---|---|
| Windows | `.\build.ps1` | `dist\portfolio-console.exe` |
| macOS, Linux | `./build.sh` | `dist/portfolio-console` |

If Windows has no Visual Studio linker, `build.ps1` tries the GNU toolchain.

### Windows installer (same steps as `release.yml`)

Needs Rust, Git Bash (for `bash`, `curl`, `tar`) and
[Inno Setup 6](https://jrsoftware.org/isdl.php) (`ISCC.exe`, in
`C:\Program Files (x86)\Inno Setup 6` or `%LOCALAPPDATA%\Programs\Inno Setup 6`).
From the repository root, in Git Bash:

```sh
cargo build --locked --release -p console-app -p console-cli --manifest-path desktop/portfolio-console/Cargo.toml
rm -rf dist && mkdir dist
git archive --prefix=PortfolioAI/ HEAD -- . ':!tests' ':!desktop' ':!.github' ':!docs/superpowers' ':!docs/archive' | tar -x -C dist
sed -n 's/^version = "\(.*\)"/\1/p' desktop/portfolio-console/Cargo.toml | head -1 > dist/PortfolioAI/RELEASE_VERSION
r=desktop/portfolio-console/target/release
cp $r/console-app.exe "dist/PortfolioAI/Portfolio Console.exe"
cp $r/console-cli.exe dist/PortfolioAI/portfolio-ai.exe
desktop/portfolio-console/packaging/bundle-python.sh x86_64-pc-windows-msvc dist/PortfolioAI
"<path to>/ISCC.exe" //Q "//DAppVersion=$(cat dist/PortfolioAI/RELEASE_VERSION)" \
  "//DAppDir=$(cygpath -w "$PWD/dist/PortfolioAI")" "//DOutDir=$(cygpath -w "$PWD/dist")" \
  desktop/portfolio-console/packaging/windows/portfolio-console.iss
```

Result: `dist\portfolio-console-<version>-windows-x86_64-setup.exe` (about
110 MB; roughly 8 min build, 2 min Python bundle, 2.5 min Inno on a desktop PC).
Run the Python tests as CI does, `python -m pytest tests/` (the repository root
also collects `vendor/` tests, which need their own setup).

Arguments:

| Flag | Meaning |
|---|---|
| `--repo <path>` | Repository root (default: found from the working folder, then from the folder of the app) |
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

App → **Add to search**, or `console-cli launcher install`, registers the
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

With **Keep running when the window is closed** enabled (default), the window's close
button hides the app instead of quitting. **Icon next to the clock** turns the
icon on or off; both live in `.portfolio-console.json`.

## Autostart at login

App → **Start when I sign in** writes one per-user entry, no admin rights:

| OS | Entry | Format |
|---|---|---|
| Windows | `%APPDATA%\Microsoft\Windows\Start Menu\Programs\Startup\Portfolio Console.lnk` | Shortcut via WScript.Shell (Startup Apps shows it as **Portfolio Console**) |
| Linux | `~/.config/autostart/portfolio-console.desktop` | XDG autostart entry |
| macOS | `~/Library/LaunchAgents/com.portfolio-console.app.plist` | LaunchAgent plist |

Every entry starts `<exe> --repo "<repo>"` and adds the startup-mode flag:
`--minimized`, `--maximized` or `--tray` (nothing for normal). If the app was
moved, the App page offers **Repair**. Old `portfolio-console.cmd` entries are
replaced by the new one.

Console-only settings are stored in the gitignored
`desktop/portfolio-console/.portfolio-console.json`:

| Key | Default | Meaning |
|---|---|---|
| `startup_mode` | `normal` | `normal`, `minimized`, `maximized` or `tray` |
| `close_to_tray` | `true` | Hide to tray on window close instead of quitting |
| `show_tray_icon` | `true` | Create the tray icon when the platform supports it |
| `python_launcher` | `py -3.12` (Windows), `python3` | Command used to run Python scripts |
| `widgets` | value, positions, summary, automatic runs | Dashboard panels in order |
| `equity_range` | `MAX` | Last selected chart range |
| `theme` / `accent` / `scale` | `system` / `emerald` / `100` | Appearance |
| `language` | `system` | `system`, `en` or `sk` |
| `reduce_motion` | `false` | No animations |
| `auto_update_check` | `false` | Ask GitHub for the newest version once a day |

## Updates

`App → Updates` asks the GitHub API for the newest release. A copy unpacked from
a release downloads the archive for its system, compares the SHA-256 checksum,
refuses unsafe paths and links, and then replaces the program files. A `git`
copy runs `git pull --ff-only` and refuses when tracked files were changed.
The checksum comes from the same release, so it detects a damaged download, not
a stolen GitHub account; releases are not signed yet.

## Architecture

```
crates/console-core   UI-free logic (config JSON, schedule math, run scanning,
                      holdings, news, rules, training packs, updates, autostart rendering,
                      launcher commands) + unit tests
crates/console-cli    headless CLI reusing the core (config, watchlist, runs,
                      schedule, autostart)
crates/console-app    egui/eframe front end (single binary, no webview):
                      app.rs (state), app/ (pages and their tests),
                      charts.rs, markdown.rs, theme.rs (colours, controls,
                      icons), i18n.rs (Slovak), tray.rs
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

## Tests

- `cargo test --workspace` checks the core, the CLI and the pages. Page tests
  render the real app without a window: settings survive and are saved, live
  trading needs a confirmation, a damaged settings file stays untouched, every
  text has a Slovak translation, and text contrast is at least 4.5 : 1 in all
  ten colour themes. CI runs them on Windows, macOS and Linux.
- Set `CONSOLE_SHOTS=<folder>` to also save a picture of every page.
- Not tested by a person on macOS and Linux: the icon next to the clock, sign-in
  entries and the search entry.
