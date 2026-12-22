//! Custom investment rules (`custom_rules.json`): edit text in, valid JSON out.
//!
//! The editor keeps the user's own formatting: the text is validated first and
//! then written as-is (tmp + rename), so a typo can never replace a valid file.

use std::path::Path;

/// Parse and validate rules text. Rules must be a JSON object.
pub fn validate(text: &str) -> Result<serde_json::Value, String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err("rules are empty - expected a JSON object".to_string());
    }
    let value: serde_json::Value =
        serde_json::from_str(trimmed).map_err(|exc| format!("invalid JSON: {exc}"))?;
    if !value.is_object() {
        return Err("rules must be a JSON object".to_string());
    }
    Ok(value)
}

/// Text for the editor; a missing file gives an empty editor (no error).
pub fn load_text(path: &Path) -> Result<String, String> {
    if !path.is_file() {
        return Ok(String::new());
    }
    std::fs::read_to_string(path).map_err(|exc| format!("cannot read {}: {exc}", path.display()))
}

/// Validate, then atomically replace the file. Invalid text is never written.
pub fn save_text(path: &Path, text: &str) -> Result<(), String> {
    validate(text)?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|exc| format!("cannot create {}: {exc}", parent.display()))?;
    }
    let body = format!("{}\n", text.trim_end());
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, body).map_err(|exc| format!("cannot write {}: {exc}", tmp.display()))?;
    std::fs::rename(&tmp, path).map_err(|exc| format!("cannot replace {}: {exc}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn accepts_object_json() {
        let value = validate("{\"a\": 1}").unwrap();
        assert_eq!(value, json!({"a": 1}));
    }

    #[test]
    fn rejects_malformed_empty_and_non_object() {
        assert!(validate("{\"a\": }").unwrap_err().contains("invalid JSON"));
        assert!(validate("   ").unwrap_err().contains("empty"));
        assert!(validate("[1, 2]").unwrap_err().contains("JSON object"));
    }

    #[test]
    fn save_refuses_invalid_and_keeps_the_file() {
        let dir = std::env::temp_dir().join(format!("rules-save-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("custom_rules.json");
        save_text(&path, "{\"good\": true}").unwrap();
        assert!(save_text(&path, "{broken").is_err());
        let kept = std::fs::read_to_string(&path).unwrap();
        assert!(kept.contains("good"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn load_missing_is_empty_and_roundtrips() {
        let dir = std::env::temp_dir().join(format!("rules-load-{}", std::process::id()));
        let path = dir.join("custom_rules.json");
        assert_eq!(load_text(&path).unwrap(), "");
        save_text(&path, "{\n  \"b\": 2\n}").unwrap();
        assert!(load_text(&path).unwrap().contains("\"b\": 2"));
        std::fs::remove_dir_all(&dir).ok();
    }
}
