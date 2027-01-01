//! Shared helpers for the agent interface: paths, audit log, Python launcher,
//! secret redaction.

use std::io::Write;
use std::path::{Path, PathBuf};

use console_core::config::{self as core_config, RepoPaths};
use console_core::python::Launcher;
use serde_json::{json, Value};

/// Name used for the MCP server entry in harness configs.
pub const SERVER_NAME: &str = "portfolio-ai";

/// Env flag that must be `1` before any tool may talk to a broker.
pub const BROKER_FLAG: &str = "PORTFOLIO_AGENT_BROKER_ENABLED";

/// Env vars that could switch on live order placement in the Python side.
/// Every child process started by the agent gets them forced off.
pub const ORDER_ENV_OFF: &[(&str, &str)] = &[
    ("T212_LIVE_ORDER_ENABLED", "0"),
    ("T212_LIVE_ACK", ""),
    ("T212_LIVE_BUY_AUTO_APPROVE", "0"),
    ("T212_DEMO_ORDER_ENABLED", "0"),
    ("PORTFOLIO_AGENT_NO_ORDERS", "1"),
];

/// `<repo>/runtime`: agent.json, agent-audit.log, agent-jobs/.
pub fn data_dir(paths: &RepoPaths) -> PathBuf {
    paths.runtime_dir()
}

/// Home folder; `PORTFOLIO_AGENT_HOME` overrides it (tests use a fake home).
pub fn home_dir() -> Option<PathBuf> {
    if let Some(fake) = std::env::var_os("PORTFOLIO_AGENT_HOME") {
        return Some(PathBuf::from(fake));
    }
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
}

/// True when the key name looks like it holds a secret.
pub fn is_secret_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    [
        "key",
        "secret",
        "token",
        "password",
        "passwd",
        "credential",
        "auth",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
}

/// Copy of `value` with every secret-looking field replaced.
pub fn redact(value: &Value) -> Value {
    match value {
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(key, inner)| {
                    if is_secret_name(key) && !inner.is_object() && !inner.is_array() {
                        (key.clone(), json!("(redacted)"))
                    } else {
                        (key.clone(), redact(inner))
                    }
                })
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.iter().map(redact).collect()),
        other => other.clone(),
    }
}

/// Append one line to `<data>/agent-audit.log`. Arguments are redacted first.
pub fn audit(paths: &RepoPaths, tool: &str, args: &Value, result: &str) {
    let dir = data_dir(paths);
    let _ = std::fs::create_dir_all(&dir);
    let line = json!({
        "time": chrono::Local::now().to_rfc3339(),
        "tool": tool,
        "args": redact(args),
        "result": result,
    });
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join("agent-audit.log"))
    {
        let _ = writeln!(file, "{line}");
    }
}

/// Python used for the app's scripts: bundled runtime, then the console
/// setting, then the platform default.
pub fn python_launcher(paths: &RepoPaths) -> Launcher {
    if let Some(bundled) = Launcher::bundled(paths.root()) {
        return bundled;
    }
    if let Ok(settings) = core_config::load_json(&paths.console_settings()) {
        if let Some(text) = settings.get("python_launcher").and_then(Value::as_str) {
            if !text.trim().is_empty() {
                return Launcher::parse(text);
            }
        }
    }
    Launcher::default_for(console_core::python::Platform::current())
}

/// A `Command` for a script under `scripts/`, with order env forced off.
pub fn script_process(paths: &RepoPaths, script: &str, args: &[String]) -> std::process::Command {
    let launcher = python_launcher(paths);
    let argv = launcher.script_command(&paths.scripts_dir().join(script), args);
    let mut command = std::process::Command::new(&argv[0]);
    command.args(&argv[1..]).current_dir(paths.root());
    for (key, value) in ORDER_ENV_OFF {
        command.env(key, value);
    }
    command
}

/// Resolve `relative` inside `base`, refusing anything that escapes it.
pub fn inside(base: &Path, relative: &str) -> Result<PathBuf, String> {
    let rel = Path::new(relative);
    if rel.is_absolute()
        || rel.components().any(|part| {
            matches!(
                part,
                std::path::Component::ParentDir | std::path::Component::Prefix(_)
            )
        })
    {
        return Err(format!("path must stay inside {}", base.display()));
    }
    Ok(base.join(rel))
}

/// Pretty JSON text for CLI output.
pub fn pretty(value: &Value) -> String {
    serde_json::to_string_pretty(value).unwrap_or_else(|_| value.to_string())
}

/// The installed agent CLI in the app folder (`portfolio-ai[.exe]`), if any.
pub fn installed_cli(paths: &RepoPaths) -> Option<PathBuf> {
    let name = if cfg!(windows) {
        "portfolio-ai.exe"
    } else {
        "portfolio-ai"
    };
    let path = paths.root().join(name);
    path.is_file().then(|| path.canonicalize().unwrap_or(path))
}

/// Command line that starts the MCP server: the installed `portfolio-ai`
/// binary by absolute path when the app is installed, else this binary.
pub fn server_command(paths: &RepoPaths) -> (String, Vec<String>) {
    let exe = installed_cli(paths).unwrap_or_else(console_core::python::current_exe);
    let root = paths
        .root()
        .canonicalize()
        .unwrap_or_else(|_| paths.root().to_path_buf());
    let root = root.display().to_string();
    let root = root.strip_prefix(r"\\?\").unwrap_or(&root).to_string();
    let exe = exe.display().to_string();
    let exe = exe.strip_prefix(r"\\?\").unwrap_or(&exe).to_string();
    (
        exe,
        vec!["--repo".into(), root, "agent".into(), "mcp".into()],
    )
}
