//! `agent providers list|set|test`: API keys by name only. A key value is
//! never a CLI argument, never printed and never returned.

use std::path::{Path, PathBuf};

use console_core::config::RepoPaths;
use console_core::secrets;
use serde_json::{json, Value};

use super::common;

/// Friendly provider names -> env keys in the secrets file.
pub const PROVIDERS: &[(&str, &[&str], &str)] = &[
    ("openrouter", &["OPENROUTER_API_KEY"], "ai"),
    ("gemini", &["GEMINI_API_KEY"], "ai"),
    ("groq", &["GROQ_API_KEY"], "ai"),
    ("opencode-zen", &["OPENCODE_ZEN_API_KEY"], "ai"),
    ("omniroute", &["OMNIROUTE_API_KEY"], "ai"),
    ("unsloth", &["UNSLOTH_API_KEY"], "ai"),
    ("custom-openai", &["CUSTOM_OPENAI_API_KEY"], "ai"),
    ("openfigi", &["OPENFIGI_API_KEY"], "data"),
    (
        "trading212",
        &["TRADING212_API_KEY", "TRADING212_API_SECRET"],
        "broker",
    ),
    (
        "trading212-demo",
        &["T212_DEMO_API_KEY", "T212_DEMO_API_SECRET"],
        "broker",
    ),
    (
        "alpaca",
        &["ALPACA_API_KEY_ID", "ALPACA_API_SECRET_KEY"],
        "broker",
    ),
    ("ibkr", &["IBKR_GATEWAY_TOKEN"], "broker"),
    ("saxo", &["SAXO_ACCESS_TOKEN"], "broker"),
];

pub fn secrets_file(paths: &RepoPaths) -> PathBuf {
    secrets::secrets_path(paths.root())
}

/// Presence of every provider's keys (names only).
pub fn list(paths: &RepoPaths) -> Value {
    let file = secrets_file(paths);
    let status = secrets::status(&file);
    let is_set = |key: &str| status.iter().any(|entry| entry.key == key && entry.is_set);
    let providers: Vec<Value> = PROVIDERS
        .iter()
        .map(|(name, keys, kind)| {
            let keys: Vec<Value> = keys
                .iter()
                .map(|key| json!({"key": key, "set": is_set(key)}))
                .collect();
            let configured = keys.iter().all(|k| k["set"] == json!(true));
            json!({"name": name, "kind": kind, "configured": configured, "keys": keys})
        })
        .collect();
    json!({
        "ok": true,
        "secrets_file_exists": file.is_file(),
        "providers": providers,
        "note": "Key values are never shown. Set one with: agent providers set <name|KEY> --key-env VAR | --key-file PATH | --ask"
    })
}

/// Map `openrouter` or `OPENROUTER_API_KEY` to the env key to write.
fn resolve_key(name: &str) -> Result<String, String> {
    if let Some((_, keys, _)) = PROVIDERS.iter().find(|(n, _, _)| *n == name) {
        if keys.len() == 1 {
            return Ok(keys[0].to_string());
        }
        return Err(format!(
            "{name} has several keys ({}); set each one by its KEY name",
            keys.join(", ")
        ));
    }
    if secrets::KNOWN_KEYS.iter().any(|(key, _)| *key == name) {
        return Ok(name.to_string());
    }
    Err(format!(
        "unknown provider or key {name}; see agent providers list"
    ))
}

fn read_key_file(path: &Path) -> Result<String, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|exc| format!("cannot read key file {}: {}", path.display(), exc.kind()))?;
    Ok(text.lines().next().unwrap_or("").trim().to_string())
}

/// Ask for the key in a small window of the OS (never via the terminal the
/// agent controls). Returns the typed value.
fn ask_window(key: &str) -> Result<String, String> {
    let output = if cfg!(windows) {
        let script = format!(
            "Add-Type -AssemblyName Microsoft.VisualBasic; \
             [Microsoft.VisualBasic.Interaction]::InputBox('Paste the value for {key}. It is saved to the Portfolio AI secrets file and never shown to the agent.', 'Portfolio AI')"
        );
        std::process::Command::new("powershell")
            .args(["-NoProfile", "-STA", "-Command", &script])
            .output()
    } else if cfg!(target_os = "macos") {
        let script = format!(
            "text returned of (display dialog \"Paste the value for {key}\" default answer \"\" with hidden answer with title \"Portfolio AI\")"
        );
        std::process::Command::new("osascript").args(["-e", &script]).output()
    } else {
        std::process::Command::new("zenity")
            .args(["--password", "--title", &format!("Portfolio AI: {key}")])
            .output()
    }
    .map_err(|exc| format!("could not open a prompt window: {}", exc.kind()))?;
    if !output.status.success() {
        return Err("prompt cancelled".into());
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

pub fn set(paths: &RepoPaths, args: &[String]) -> Result<Value, String> {
    let name = args
        .first()
        .ok_or("providers set needs <name|KEY> and --key-env VAR, --key-file PATH or --ask")?;
    let key = resolve_key(name)?;
    let mut value: Option<String> = None;
    let mut source = "";
    let mut index = 1;
    while index < args.len() {
        match args[index].as_str() {
            "--key-env" => {
                let var = args
                    .get(index + 1)
                    .ok_or("--key-env needs a variable name")?;
                value = Some(
                    std::env::var(var)
                        .map_err(|_| format!("environment variable {var} is not set"))?,
                );
                source = "env";
                index += 2;
            }
            "--key-file" => {
                let path = args.get(index + 1).ok_or("--key-file needs a path")?;
                value = Some(read_key_file(Path::new(path))?);
                source = "file";
                index += 2;
            }
            "--ask" => {
                value = Some(ask_window(&key)?);
                source = "prompt";
                index += 1;
            }
            "--key" | "--value" => return Err(
                "a key value is never accepted as an argument; use --key-env, --key-file or --ask"
                    .into(),
            ),
            other => return Err(format!("unknown providers set option {other}")),
        }
    }
    let value = value.ok_or("give --key-env VAR, --key-file PATH or --ask")?;
    if value.trim().is_empty() {
        return Err("the key is empty".into());
    }
    let file = secrets_file(paths);
    if let Some(parent) = file.parent() {
        std::fs::create_dir_all(parent).map_err(|exc| exc.to_string())?;
    }
    secrets::update(&file, &[(key.clone(), value)])?;
    common::audit(
        paths,
        "providers.set",
        &json!({"key": key, "source": source}),
        "ok",
    );
    Ok(json!({"ok": true, "key": key, "set": true, "source": source}))
}

/// Offline check: are the keys present and plausible? No network call.
pub fn test(paths: &RepoPaths, name: Option<&str>) -> Value {
    let listed = list(paths);
    let providers = listed["providers"].as_array().cloned().unwrap_or_default();
    let selected: Vec<Value> = providers
        .into_iter()
        .filter(|p| name.map_or(p["configured"] == json!(true), |n| p["name"] == json!(n)))
        .map(|p| {
            json!({
                "name": p["name"],
                "configured": p["configured"],
                "check": "offline (key present); no request is sent to the provider",
            })
        })
        .collect();
    let ok = !selected.is_empty() && selected.iter().all(|p| p["configured"] == json!(true));
    json!({"ok": ok, "results": selected})
}
