//! Repo paths and dotted-path JSON access.
//!
//! The console never guesses where things live: every path is derived from the
//! repository root, and edits go through an atomic write (tmp + rename) so a
//! crash cannot leave a half-written config.

use serde_json::Value;
use std::path::{Path, PathBuf};

/// Files and directories the console works with, all under one repo root.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RepoPaths {
    root: PathBuf,
}

impl RepoPaths {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn config_file(&self) -> PathBuf {
        self.root.join("portfolio_config.json")
    }

    pub fn watchdog_file(&self) -> PathBuf {
        self.root.join("watchdog.json")
    }

    pub fn reports_dir(&self) -> PathBuf {
        self.root.join("reports")
    }

    pub fn logs_dir(&self) -> PathBuf {
        self.root.join("logs")
    }

    pub fn runtime_dir(&self) -> PathBuf {
        self.root.join("runtime")
    }

    pub fn watchdog_pid_file(&self) -> PathBuf {
        self.runtime_dir().join("watchdog.pid")
    }

    pub fn watchdog_log(&self) -> PathBuf {
        self.logs_dir().join("watchdog.log")
    }

    pub fn watchdog_script(&self) -> PathBuf {
        self.root.join("scripts").join("watchdog.py")
    }

    /// Machine-local settings for the console itself (gitignored).
    pub fn console_settings(&self) -> PathBuf {
        self.root
            .join("desktop")
            .join("portfolio-console")
            .join(".portfolio-console.json")
    }

    /// True when the root contains the expected repo markers.
    pub fn looks_like_repo(&self) -> bool {
        self.config_file().is_file() || self.watchdog_script().is_file()
    }
}

/// Read a JSON object from disk; a missing file is an empty object.
pub fn load_json(path: &Path) -> Result<Value, String> {
    if !path.is_file() {
        return Ok(Value::Object(Default::default()));
    }
    let text = std::fs::read_to_string(path)
        .map_err(|exc| format!("cannot read {}: {exc}", path.display()))?;
    let value: Value = serde_json::from_str(&text)
        .map_err(|exc| format!("invalid JSON in {}: {exc}", path.display()))?;
    if !value.is_object() {
        return Err(format!("{} must contain a JSON object", path.display()));
    }
    Ok(value)
}

/// Write pretty JSON atomically (temporary file in the same directory).
pub fn save_json(path: &Path, value: &Value) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|exc| format!("cannot create {}: {exc}", parent.display()))?;
    }
    let text = serde_json::to_string_pretty(value).map_err(|exc| exc.to_string())?;
    let tmp = path.with_extension(format!(
        "{}tmp",
        path.extension()
            .and_then(|ext| ext.to_str())
            .map(|ext| format!("{ext}."))
            .unwrap_or_default()
    ));
    std::fs::write(&tmp, format!("{text}\n"))
        .map_err(|exc| format!("cannot write {}: {exc}", tmp.display()))?;
    std::fs::rename(&tmp, path).map_err(|exc| format!("cannot replace {}: {exc}", path.display()))
}

fn parts(path: &str) -> Vec<&str> {
    path.split('.')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect()
}

/// Read a dotted path (`settings.day_trader.execution.live_enabled`).
pub fn get_path<'a>(value: &'a Value, path: &str) -> Option<&'a Value> {
    let mut current = value;
    for part in parts(path) {
        current = current.as_object()?.get(part)?;
    }
    Some(current)
}

/// Create missing objects along the path and set the leaf value.
pub fn set_path(value: &mut Value, path: &str, new_value: Value) {
    let mut current = value;
    for part in parts(path) {
        if !current.is_object() {
            *current = Value::Object(Default::default());
        }
        current = current
            .as_object_mut()
            .expect("object just ensured")
            .entry(part)
            .or_insert_with(|| Value::Object(Default::default()));
    }
    *current = new_value;
}

/// Remove the leaf; returns whether it existed. Empty parents are kept.
pub fn unset_path(value: &mut Value, path: &str) -> bool {
    let parts = parts(path);
    let Some((leaf, parents)) = parts.split_last() else {
        return false;
    };
    let mut current = value;
    for part in parents {
        match current.as_object_mut().and_then(|obj| obj.get_mut(*part)) {
            Some(next) => current = next,
            None => return false,
        }
    }
    current
        .as_object_mut()
        .map(|obj| obj.remove(*leaf).is_some())
        .unwrap_or(false)
}

/// Format a JSON value the way the CLI prints it.
pub fn display_value(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

/// The execution-relevant view of `portfolio_config.json`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrokerConfig {
    pub broker: String,
    pub environment: String,
    pub demo_enabled: Option<bool>,
    pub live_enabled: Option<bool>,
    pub max_order_eur: Option<f64>,
    pub max_sell_eur: Option<f64>,
}

impl BrokerConfig {
    pub fn from_value(config: &Value) -> Self {
        let string = |path: &str, default: &str| {
            get_path(config, path)
                .and_then(Value::as_str)
                .unwrap_or(default)
                .to_string()
        };
        BrokerConfig {
            broker: string("settings.broker", "alpaca"),
            environment: string("settings.broker_environment", "paper"),
            demo_enabled: get_path(config, "settings.day_trader.execution.demo_enabled")
                .and_then(Value::as_bool),
            live_enabled: get_path(config, "settings.day_trader.execution.live_enabled")
                .and_then(Value::as_bool),
            max_order_eur: get_path(config, "settings.day_trader.execution.max_order_eur")
                .and_then(Value::as_f64),
            max_sell_eur: get_path(config, "settings.day_trader.execution.max_sell_eur")
                .and_then(Value::as_f64),
        }
    }

    pub fn demo_label(&self) -> &'static str {
        match self.demo_enabled {
            Some(true) => "on",
            Some(false) => "off",
            None => "on (default)",
        }
    }

    pub fn live_label(&self) -> &'static str {
        match self.live_enabled {
            Some(true) => "on",
            Some(false) => "off",
            None => "on (default)",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn paths_derive_from_root() {
        let paths = RepoPaths::new("/repo");
        assert_eq!(
            paths.config_file(),
            PathBuf::from("/repo/portfolio_config.json")
        );
        assert_eq!(
            paths.watchdog_pid_file(),
            PathBuf::from("/repo/runtime/watchdog.pid")
        );
        assert_eq!(
            paths.watchdog_script(),
            PathBuf::from("/repo/scripts/watchdog.py")
        );
    }

    #[test]
    fn missing_file_is_empty_object() {
        let dir = std::env::temp_dir().join("console-core-missing");
        let value = load_json(&dir.join("nope.json")).unwrap();
        assert_eq!(value, json!({}));
    }

    #[test]
    fn save_and_load_roundtrip() {
        let dir = std::env::temp_dir().join(format!("console-core-{}", std::process::id()));
        let path = dir.join("config.json");
        let value = json!({"settings": {"broker": "alpaca"}});
        save_json(&path, &value).unwrap();
        assert_eq!(load_json(&path).unwrap(), value);
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.ends_with('\n'));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn reject_non_object_json() {
        let dir = std::env::temp_dir().join(format!("console-core-bad-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("list.json");
        std::fs::write(&path, "[1, 2]").unwrap();
        assert!(load_json(&path).is_err());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn get_set_unset() {
        let mut value = json!({"a": {"b": {"c": 1}}});
        assert_eq!(get_path(&value, "a.b.c"), Some(&json!(1)));
        assert_eq!(get_path(&value, "a.b.missing"), None);
        assert_eq!(get_path(&value, "a.missing.c"), None);

        set_path(&mut value, "a.b.d", json!(true));
        assert_eq!(get_path(&value, "a.b.d"), Some(&json!(true)));

        set_path(&mut value, "x.y.z", json!("deep"));
        assert_eq!(get_path(&value, "x.y.z"), Some(&json!("deep")));

        assert!(unset_path(&mut value, "a.b.c"));
        assert_eq!(get_path(&value, "a.b.c"), None);
        assert!(!unset_path(&mut value, "a.b.c"));
    }

    #[test]
    fn broker_config_maps_settings() {
        let value = json!({
            "settings": {
                "broker": "ibkr",
                "broker_environment": "live",
                "day_trader": {"execution": {
                    "demo_enabled": false,
                    "live_enabled": true,
                    "max_order_eur": 250.0,
                    "max_sell_eur": 100.0
                }}
            }
        });
        let cfg = BrokerConfig::from_value(&value);
        assert_eq!(cfg.broker, "ibkr");
        assert_eq!(cfg.environment, "live");
        assert_eq!(cfg.demo_enabled, Some(false));
        assert_eq!(cfg.live_enabled, Some(true));
        assert_eq!(cfg.max_order_eur, Some(250.0));
        assert_eq!(cfg.max_sell_eur, Some(100.0));
        assert_eq!(cfg.demo_label(), "off");
        assert_eq!(cfg.live_label(), "on");
    }

    #[test]
    fn broker_config_defaults() {
        let cfg = BrokerConfig::from_value(&json!({}));
        assert_eq!(cfg.broker, "alpaca");
        assert_eq!(cfg.environment, "paper");
        assert_eq!(cfg.demo_label(), "on (default)");
        assert_eq!(cfg.live_label(), "on (default)");
    }

    #[test]
    fn repo_marker_detection() {
        let dir = std::env::temp_dir().join(format!("console-repo-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("scripts")).unwrap();
        let paths = RepoPaths::new(&dir);
        assert!(!paths.looks_like_repo());
        std::fs::write(dir.join("scripts").join("watchdog.py"), "").unwrap();
        assert!(paths.looks_like_repo());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn display_value_unquotes_strings() {
        assert_eq!(display_value(&json!("alpaca")), "alpaca");
        assert_eq!(display_value(&json!(250)), "250");
    }
}
