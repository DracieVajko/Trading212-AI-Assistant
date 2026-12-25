//! Secret-file handling for the console.
//!
//! The console only ever *reports which keys are set*. Values typed by the
//! user go straight into the dotenv file (never logged, never shown back) and
//! are written atomically with owner-only permissions.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Keys offered in the console, with a human label. Values are never read
/// back into the UI.
pub const KNOWN_KEYS: &[(&str, &str)] = &[
    ("TRADING212_API_KEY", "Trading 212 live API key"),
    ("TRADING212_API_SECRET", "Trading 212 live API secret"),
    ("TRADING212_ACCOUNT_ID", "Trading 212 account id"),
    ("T212_DEMO_API_KEY", "Trading 212 demo API key"),
    ("T212_DEMO_API_SECRET", "Trading 212 demo API secret"),
    ("ALPACA_API_KEY_ID", "Alpaca API key"),
    ("ALPACA_API_SECRET_KEY", "Alpaca API secret"),
    ("IBKR_ACCOUNT_ID", "IBKR account id"),
    ("IBKR_GATEWAY_TOKEN", "IBKR gateway token"),
    ("SAXO_ACCESS_TOKEN", "Saxo access token"),
    ("UNSLOTH_API_KEY", "Unsloth Desktop API key"),
    ("OPENROUTER_API_KEY", "OpenRouter API key"),
    ("OPENROUTER_API_KEY_ALT", "OpenRouter second key"),
    ("GEMINI_API_KEY", "Gemini API key"),
    ("GEMINI_API_KEY_ALT", "Gemini second key"),
    ("GROQ_API_KEY", "Groq API key"),
    ("OPENCODE_ZEN_API_KEY", "OpenCode Zen API key"),
    ("OMNIROUTE_API_KEY", "OmniRoute API key"),
    ("OPENFIGI_API_KEY", "OpenFIGI API key"),
    ("CUSTOM_OPENAI_API_KEY", "Custom OpenAI-compatible key"),
];

/// One key's presence, never its value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyStatus {
    pub key: String,
    pub label: String,
    pub is_set: bool,
}

/// Same resolution order as `investment_engine.secrets.secrets_path()`:
/// explicit override, project `api.env`, then the legacy user location.
pub fn secrets_path(root: &Path) -> PathBuf {
    if let Ok(override_path) = std::env::var("PORTFOLIO_SECRETS_FILE") {
        if !override_path.trim().is_empty() {
            return PathBuf::from(override_path);
        }
    }
    let project = root.join("api.env");
    if project.is_file() {
        return project;
    }
    if let Some(home) = home_dir() {
        let user = home.join(".portfolio-secrets").join("api.env");
        if user.is_file() {
            return user;
        }
    }
    project
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
}

/// Parse a dotenv file into key -> value (comments and blanks skipped).
fn read_pairs(path: &Path) -> BTreeMap<String, String> {
    let Ok(text) = std::fs::read_to_string(path) else {
        return BTreeMap::new();
    };
    let mut pairs = BTreeMap::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if let Some((key, value)) = trimmed.split_once('=') {
            let key = key.trim().trim_start_matches("export ").trim().to_string();
            let value = value
                .trim()
                .trim_matches('"')
                .trim_matches('\'')
                .to_string();
            if !key.is_empty() {
                pairs.insert(key, value);
            }
        }
    }
    pairs
}

/// Presence of every known key (values are dropped immediately).
pub fn status(path: &Path) -> Vec<KeyStatus> {
    let pairs = read_pairs(path);
    KNOWN_KEYS
        .iter()
        .map(|(key, label)| KeyStatus {
            key: (*key).to_string(),
            label: (*label).to_string(),
            is_set: pairs
                .get(*key)
                .map(|value| !value.trim().is_empty())
                .unwrap_or(false),
        })
        .collect()
}

/// Number of known keys that are set.
pub fn configured_count(path: &Path) -> usize {
    status(path).iter().filter(|entry| entry.is_set).count()
}

/// Write the given keys into the dotenv file, keeping every other line.
/// Empty values are ignored. Returns how many lines changed.
pub fn update(path: &Path, pairs: &[(String, String)]) -> Result<usize, String> {
    let existing = std::fs::read_to_string(path).unwrap_or_default();
    let mut lines: Vec<String> = existing.lines().map(str::to_string).collect();
    let mut changed = 0usize;

    for (key, value) in pairs {
        if value.trim().is_empty() {
            continue;
        }
        // One key=value per line: a newline or '=' in a key would let a pasted
        // value forge extra entries in the dotenv file.
        if key.is_empty() || key.contains(['=', '\n', '\r']) {
            return Err(format!("invalid key name: {key:?}"));
        }
        if value.contains(['\n', '\r']) {
            return Err(format!("value for {key} must be a single line"));
        }
        let prefix = format!("{key}=");
        if let Some(line) = lines
            .iter_mut()
            .find(|line| line.trim_start().starts_with(&prefix))
        {
            let updated = format!("{key}={value}");
            if *line != updated {
                *line = updated;
                changed += 1;
            }
        } else {
            lines.push(format!("{key}={value}"));
            changed += 1;
        }
    }
    if changed == 0 {
        return Ok(0);
    }

    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|exc| exc.to_string())?;
    }
    let text = lines.join("\n") + "\n";
    let tmp = path.with_extension("env.tmp");
    std::fs::write(&tmp, text).map_err(|exc| exc.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
    }
    std::fs::rename(&tmp, path).map_err(|exc| exc.to_string())?;
    Ok(changed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("console-secrets-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn status_reports_presence_only_and_never_values() {
        let dir = temp_dir("status");
        let file = dir.join("api.env");
        std::fs::write(
            &file,
            "# comment\nTRADING212_API_KEY=super-secret\nT212_DEMO_API_KEY=\nOTHER=x\n",
        )
        .unwrap();
        let status = status(&file);
        let by_key: BTreeMap<_, _> = status
            .iter()
            .map(|entry| (entry.key.as_str(), entry.is_set))
            .collect();
        assert!(by_key["TRADING212_API_KEY"]);
        assert!(!by_key["T212_DEMO_API_KEY"], "empty value is not set");
        assert!(!by_key["GEMINI_API_KEY"], "missing key is not set");
        let text = format!("{:?}", status);
        assert!(
            !text.contains("super-secret"),
            "values must not leave the file reader"
        );
        assert_eq!(configured_count(&file), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn update_replaces_existing_keys_and_appends_new_ones() {
        let dir = temp_dir("update");
        let file = dir.join("api.env");
        std::fs::write(
            &file,
            "# keep me\nTRADING212_API_KEY=old\nOTHER=untouched\n",
        )
        .unwrap();
        let changed = update(
            &file,
            &[
                ("TRADING212_API_KEY".to_string(), "new-value".to_string()),
                ("GEMINI_API_KEY".to_string(), "gem".to_string()),
                ("EMPTY_ONE".to_string(), "  ".to_string()),
            ],
        )
        .unwrap();
        assert_eq!(changed, 2, "empty values are ignored");
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(text.contains("# keep me"));
        assert!(text.contains("TRADING212_API_KEY=new-value"));
        assert!(text.contains("OTHER=untouched"));
        assert!(text.contains("GEMINI_API_KEY=gem"));
        assert!(!text.contains("EMPTY_ONE"));
        assert!(!text.contains("old"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn update_creates_the_file_and_parent_directory() {
        let dir = temp_dir("create");
        let file = dir.join("nested").join("api.env");
        let changed = update(&file, &[("GROQ_API_KEY".into(), "g".into())]).unwrap();
        assert_eq!(changed, 1);
        assert!(file.is_file());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn update_rejects_multiline_values_and_bad_keys() {
        let dir = temp_dir("inject");
        let file = dir.join("api.env");
        let err = update(
            &file,
            &[(
                "GEMINI_API_KEY".to_string(),
                "ok\nINJECTED_KEY=evil".to_string(),
            )],
        )
        .unwrap_err();
        assert!(err.contains("single line"));
        let err = update(&file, &[("BAD=KEY".to_string(), "x".to_string())]).unwrap_err();
        assert!(err.contains("invalid key name"));
        assert!(!file.exists(), "nothing may be written on rejection");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn update_with_no_changes_reports_zero() {
        let dir = temp_dir("noop");
        let file = dir.join("api.env");
        std::fs::write(&file, "TRADING212_API_KEY=same\n").unwrap();
        let changed = update(&file, &[("TRADING212_API_KEY".into(), "same".into())]).unwrap();
        assert_eq!(changed, 0);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
