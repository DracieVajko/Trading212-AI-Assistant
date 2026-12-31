//! Headless CLI for Portfolio Console.
//!
//! Mirrors the Python `scripts/configure.py` surface where it can, reusing the
//! same `console-core` logic as the desktop app:
//!
//! ```text
//! console-cli show
//! console-cli config get|set|unset <dotted.path> [value]
//! console-cli watchlist [list|add|remove] [SYMBOL...]
//! console-cli runs [--limit N] [--kind KIND] [--query TEXT]
//! console-cli schedule [list|add|remove] [HH:MM]
//! console-cli autostart [status|enable|disable] [--mode MODE] [--exe PATH]
//! console-cli launcher [status|install|remove] [--exe PATH]
//! console-cli agent doctor|setup|providers|integrate|mcp
//! ```

pub mod agent;

use std::path::{Path, PathBuf};

use console_core::autostart::{AutostartSpec, EntryState, StartupMode};
use console_core::config::{self as core_config, BrokerConfig, RepoPaths};
use console_core::runs::{self, RunKind};
use console_core::schedule::{self, WatchdogConfig};
use serde_json::Value;

/// Result of one CLI invocation (printed by `main`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outcome {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
}

impl Outcome {
    fn ok(stdout: impl Into<String>) -> Self {
        Self {
            code: 0,
            stdout: stdout.into(),
            stderr: String::new(),
        }
    }

    fn err(stderr: impl Into<String>) -> Self {
        Self {
            code: 1,
            stdout: String::new(),
            stderr: stderr.into(),
        }
    }
}

fn usage() -> String {
    [
        "console-cli show",
        "console-cli config get|set|unset <dotted.path> [value]",
        "console-cli watchlist [list|add|remove] [SYMBOL...]",
        "console-cli runs [--limit N] [--kind KIND] [--query TEXT]",
        "console-cli schedule [list|add|remove] [HH:MM]",
        "console-cli autostart [status|enable|disable] [--mode MODE] [--exe PATH]",
        "console-cli launcher [status|install|remove] [--exe PATH]",
        "console-cli agent doctor|setup|providers|integrate|mcp  (see: console-cli agent help)",
    ]
    .join("\n")
}

/// Parse `true`, `250`, `["A"]`, `{"a":1}`; everything else is a string.
pub fn parse_value(raw: &str) -> Value {
    serde_json::from_str(raw).unwrap_or_else(|_| Value::String(raw.to_string()))
}

fn load_config(paths: &RepoPaths) -> Result<Value, String> {
    core_config::load_json(&paths.config_file())
}

fn show(paths: &RepoPaths) -> Outcome {
    let config = match load_config(paths) {
        Ok(value) => value,
        Err(exc) => return Outcome::err(exc),
    };
    let broker = BrokerConfig::from_value(&config);
    let watchlist = core_config::watchlist(&config);
    let watchdog = WatchdogConfig::load(&paths.watchdog_file()).unwrap_or_default();
    let next = watchdog.next_run(chrono::Local::now().naive_local());
    Outcome::ok(format!(
        "config: {}\nbroker: {}\nenvironment: {}\ndemo account: {}\nlive account: {}\nmax order EUR: {}\nmax sell EUR: {}\nwatchlist: {}\nwatchdog runs: {}\nnext run: {}\nwatchdog command: {}",
        paths.config_file().display(),
        broker.broker,
        broker.environment,
        broker.demo_label(),
        broker.live_label(),
        broker.max_order_eur.map(|v| v.to_string()).unwrap_or_else(|| "(default 50)".into()),
        broker.max_sell_eur.map(|v| v.to_string()).unwrap_or_else(|| "(default 100)".into()),
        if watchlist.is_empty() { "(empty)".to_string() } else { watchlist.join(", ") },
        if watchdog.sorted_runs().is_empty() { "(not configured)".to_string() } else { watchdog.sorted_runs().join(", ") },
        schedule::describe_next(next, chrono::Local::now().naive_local()),
        watchdog.command,
    ))
}

fn config_command(paths: &RepoPaths, args: &[String]) -> Outcome {
    let Some(action) = args.first().map(String::as_str) else {
        return Outcome::err("config needs get|set|unset");
    };
    let Some(path) = args.get(1) else {
        return Outcome::err("config needs a dotted path");
    };
    let mut config = match load_config(paths) {
        Ok(value) => value,
        Err(exc) => return Outcome::err(exc),
    };
    match action {
        "get" => match core_config::get_path(&config, path) {
            Some(value) => Outcome::ok(format!("{path}: {}", core_config::display_value(value))),
            None => Outcome::err(format!("{path}: (not set)")),
        },
        "set" => {
            let Some(raw) = args.get(2) else {
                return Outcome::err("config set needs a value");
            };
            let value = parse_value(raw);
            core_config::set_path(&mut config, path, value.clone());
            match core_config::save_json(&paths.config_file(), &config) {
                Ok(()) => Outcome::ok(format!("{path} = {value}")),
                Err(exc) => Outcome::err(exc),
            }
        }
        "unset" => {
            if !core_config::unset_path(&mut config, path) {
                return Outcome::err(format!("{path}: (not set)"));
            }
            match core_config::save_json(&paths.config_file(), &config) {
                Ok(()) => Outcome::ok(format!("{path}: removed")),
                Err(exc) => Outcome::err(exc),
            }
        }
        other => Outcome::err(format!("unknown config action {other}")),
    }
}

fn watchlist_command(paths: &RepoPaths, args: &[String]) -> Outcome {
    let action = args.first().map(String::as_str).unwrap_or("list");
    let symbols: Vec<String> = args.iter().skip(1).cloned().collect();
    let mut config = match load_config(paths) {
        Ok(value) => value,
        Err(exc) => return Outcome::err(exc),
    };
    let tickers = match action {
        "list" => {
            let tickers = core_config::watchlist(&config);
            return Outcome::ok(if tickers.is_empty() {
                "(no watch tickers)".to_string()
            } else {
                tickers.join("\n")
            });
        }
        "add" => core_config::watchlist_add(&mut config, &symbols),
        "remove" => core_config::watchlist_remove(&mut config, &symbols),
        other => return Outcome::err(format!("unknown watchlist action {other}")),
    };
    match core_config::save_json(&paths.config_file(), &config) {
        Ok(()) => Outcome::ok(if tickers.is_empty() {
            "(no watch tickers)".to_string()
        } else {
            tickers.join("\n")
        }),
        Err(exc) => Outcome::err(exc),
    }
}

fn runs_command(paths: &RepoPaths, args: &[String]) -> Outcome {
    let mut limit = 10usize;
    let mut kind: Option<RunKind> = None;
    let mut query = String::new();
    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            "--limit" => {
                limit = args
                    .get(index + 1)
                    .and_then(|raw| raw.parse().ok())
                    .unwrap_or(limit);
                index += 2;
            }
            "--kind" => {
                let raw = args
                    .get(index + 1)
                    .map(|value| value.to_lowercase())
                    .unwrap_or_default();
                match RunKind::ALL.into_iter().find(|kind| kind.label() == raw) {
                    Some(found) => kind = Some(found),
                    None => return Outcome::err(format!("unknown run kind {raw}")),
                }
                index += 2;
            }
            "--query" => {
                query = args.get(index + 1).cloned().unwrap_or_default();
                index += 2;
            }
            other => return Outcome::err(format!("unknown runs option {other}")),
        }
    }
    let entries = runs::scan_reports(&paths.reports_dir(), limit.max(1) * 50);
    let filtered = runs::filter_entries(&entries, kind, &query);
    if filtered.is_empty() {
        return Outcome::ok(format!(
            "(no run outputs under {})",
            paths.reports_dir().display()
        ));
    }
    let lines: Vec<String> = filtered
        .iter()
        .take(limit.max(1))
        .map(|entry| {
            format!(
                "{}  {}  ({})",
                runs::format_epoch_s(entry.modified_epoch_s),
                entry.relative(&paths.reports_dir()),
                entry.size_label()
            )
        })
        .collect();
    Outcome::ok(lines.join("\n"))
}

fn schedule_command(paths: &RepoPaths, args: &[String]) -> Outcome {
    let action = args.first().map(String::as_str).unwrap_or("list");
    let mut watchdog = match WatchdogConfig::load(&paths.watchdog_file()) {
        Ok(value) => value,
        Err(exc) => return Outcome::err(exc),
    };
    if action == "list" {
        let next = watchdog.next_run(chrono::Local::now().naive_local());
        return Outcome::ok(format!(
            "runs: {}\ndays: {}\ncommand: {}\ntimeout: {}s\nnext: {}",
            if watchdog.sorted_runs().is_empty() {
                "(none)".to_string()
            } else {
                watchdog.sorted_runs().join(", ")
            },
            watchdog.active_days().join(", "),
            watchdog.command,
            watchdog.run_timeout_seconds,
            schedule::describe_next(next, chrono::Local::now().naive_local()),
        ));
    }
    let Some(raw) = args.get(1) else {
        return Outcome::err(format!("schedule {action} needs HH:MM"));
    };
    let result = match action {
        "add" => watchdog.add_run(raw).map(|time| format!("added {time}")),
        "remove" => {
            if watchdog.remove_run(raw) {
                Ok(format!("removed {}", raw.trim()))
            } else {
                Err(format!("{} not configured", raw.trim()))
            }
        }
        other => Err(format!("unknown schedule action {other}")),
    };
    match result {
        Ok(message) => match watchdog.save(&paths.watchdog_file()) {
            Ok(()) => Outcome::ok(format!(
                "{message}\nruns: {}",
                watchdog.sorted_runs().join(", ")
            )),
            Err(exc) => Outcome::err(exc),
        },
        Err(exc) => Outcome::err(exc),
    }
}

fn state_text(state: EntryState) -> &'static str {
    match state {
        EntryState::Missing => "not installed",
        EntryState::Current => "up to date",
        EntryState::Outdated => "outdated",
    }
}

/// Locate the GUI app binary: a sibling of this CLI in `dist/` or
/// `target/release/`, then the repo's build output. `console-cli` itself is
/// never the right target for a launcher or autostart entry.
fn gui_executable(paths: &RepoPaths) -> Option<PathBuf> {
    let suffix = if cfg!(windows) { ".exe" } else { "" };
    let current = console_core::python::current_exe();
    let sibling = current.parent().map(Path::to_path_buf);
    let root = paths.root();
    let mut candidates: Vec<PathBuf> = Vec::new();
    for name in ["portfolio-console", "console-app"] {
        if let Some(dir) = &sibling {
            candidates.push(dir.join(format!("{name}{suffix}")));
        }
        candidates.push(
            root.join("desktop")
                .join("portfolio-console")
                .join("dist")
                .join(format!("{name}{suffix}")),
        );
        if let Some(dir) = &sibling {
            candidates.push(dir.join(format!("{name}{suffix}")));
        }
        candidates.push(
            root.join("desktop")
                .join("portfolio-console")
                .join("target")
                .join("release")
                .join(format!("{name}{suffix}")),
        );
    }
    candidates
        .into_iter()
        .filter(|candidate| candidate.is_file() && candidate != &current)
        .map(|candidate| candidate.canonicalize().unwrap_or(candidate))
        .next()
}

fn app_spec(
    paths: &RepoPaths,
    executable: Option<PathBuf>,
    mode: StartupMode,
    allow_cli_fallback: bool,
) -> Result<AutostartSpec, String> {
    let exe = match executable.or_else(|| gui_executable(paths)) {
        Some(exe) => exe,
        None if allow_cli_fallback => console_core::python::current_exe(),
        None => {
            return Err(
                "Portfolio Console executable not found (looked for portfolio-console / \
                 console-app next to this CLI and in desktop/portfolio-console); pass --exe <path>"
                    .to_string(),
            )
        }
    };
    let repo = paths
        .root()
        .canonicalize()
        .unwrap_or_else(|_| paths.root().to_path_buf());
    Ok(AutostartSpec::new("Portfolio Console", exe, repo, mode))
}

fn autostart_command(paths: &RepoPaths, args: &[String]) -> Outcome {
    let action = args.first().map(String::as_str).unwrap_or("status");
    let mut mode = StartupMode::Normal;
    let mut mode_explicit = false;
    let mut executable: Option<PathBuf> = None;
    let mut index = 1;
    while index < args.len() {
        match args[index].as_str() {
            "--mode" => {
                if let Some(parsed) = args
                    .get(index + 1)
                    .and_then(|raw| StartupMode::from_label(raw))
                {
                    mode = parsed;
                    mode_explicit = true;
                }
                index += 2;
            }
            "--exe" => {
                executable = args.get(index + 1).map(PathBuf::from);
                index += 2;
            }
            other => return Outcome::err(format!("unknown autostart option {other}")),
        }
    }
    let allow_fallback = action != "enable";
    let mut spec = match app_spec(paths, executable, mode, allow_fallback) {
        Ok(spec) => spec,
        Err(exc) => return Outcome::err(exc),
    };
    if action == "status" && !mode_explicit {
        if let Some(installed) = spec.installed_mode() {
            spec.mode = installed;
        }
    }
    match action {
        "status" => {
            let state = spec.state();
            Outcome::ok(format!(
                "autostart: {}\nstate: {}\nfile: {}\nmode: {}\nexecutable: {}\ncommand: {}",
                if spec.is_enabled() {
                    "installed"
                } else {
                    "not installed"
                },
                state_text(state),
                spec.location().display(),
                spec.mode.label(),
                spec.executable.display(),
                spec.command_preview()
            ))
        }
        "enable" => match spec.enable() {
            Ok(path) => Outcome::ok(format!(
                "enabled: {}\nstate: {}\nmode: {}\nexecutable: {}",
                path.display(),
                state_text(spec.state()),
                spec.mode.label(),
                spec.executable.display()
            )),
            Err(exc) => Outcome::err(exc),
        },
        "disable" => match spec.disable() {
            Ok(true) => Outcome::ok("disabled"),
            Ok(false) => Outcome::ok("already disabled"),
            Err(exc) => Outcome::err(exc),
        },
        other => Outcome::err(format!("unknown autostart action {other}")),
    }
}

fn launcher_command(paths: &RepoPaths, args: &[String]) -> Outcome {
    let action = args.first().map(String::as_str).unwrap_or("status");
    let mut executable: Option<PathBuf> = None;
    let mut index = 1;
    while index < args.len() {
        match args[index].as_str() {
            "--exe" => {
                executable = args.get(index + 1).map(PathBuf::from);
                index += 2;
            }
            other => return Outcome::err(format!("unknown launcher option {other}")),
        }
    }
    let allow_fallback = action != "install";
    let spec = match app_spec(paths, executable, StartupMode::Normal, allow_fallback) {
        Ok(spec) => spec,
        Err(exc) => return Outcome::err(exc),
    };
    match action {
        "status" => {
            let state = spec.launcher_state();
            Outcome::ok(format!(
                "launcher: {}\nstate: {}\nfile: {}\nexecutable: {}",
                if state != EntryState::Missing {
                    "installed"
                } else {
                    "not installed"
                },
                state_text(state),
                spec.launcher_location().display(),
                spec.executable.display()
            ))
        }
        "install" => match spec.install_launcher() {
            Ok(path) => Outcome::ok(format!(
                "installed: {}\nstate: {}\nexecutable: {}\nSearch for \"{}\" to open it.",
                path.display(),
                state_text(spec.launcher_state()),
                spec.executable.display(),
                spec.app_name
            )),
            Err(exc) => Outcome::err(exc),
        },
        "remove" => match spec.remove_launcher() {
            Ok(true) => Outcome::ok("removed"),
            Ok(false) => Outcome::ok("not installed"),
            Err(exc) => Outcome::err(exc),
        },
        other => Outcome::err(format!("unknown launcher action {other}")),
    }
}

/// Dispatch one CLI invocation. Pure enough to unit test: the repository
/// location is injected and no process is spawned.
pub fn run(args: &[String], paths: &RepoPaths) -> Outcome {
    let Some(command) = args.first().map(String::as_str) else {
        return Outcome::ok(usage());
    };
    let rest = &args[1..];
    match command {
        "help" | "--help" | "-h" => Outcome::ok(usage()),
        "show" => show(paths),
        "config" => config_command(paths, rest),
        "watchlist" | "watch" => watchlist_command(paths, rest),
        "runs" => runs_command(paths, rest),
        "schedule" => schedule_command(paths, rest),
        "autostart" => autostart_command(paths, rest),
        "launcher" => launcher_command(paths, rest),
        "agent" => agent::run(paths, rest),
        other => Outcome::err(format!("unknown command {other}\n{}", usage())),
    }
}

/// Walk up from `start` to the repository root (markers in `RepoPaths`).
pub fn find_repo_root(start: &Path) -> Option<PathBuf> {
    core_config::find_repo_root(start)
}
