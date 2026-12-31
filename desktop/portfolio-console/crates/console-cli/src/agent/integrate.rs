//! `agent integrate [target|all] [--write] [--remove]`: register the MCP
//! server in harness configs. Backs up before writing, merges, never drops
//! other entries.

use std::path::{Path, PathBuf};

use console_core::config::RepoPaths;
use serde_json::{json, Map, Value};

use super::common::{self, SERVER_NAME};

pub const TARGETS: &[&str] = &[
    "claude-desktop",
    "claude-code",
    "codex",
    "opencode",
    "cursor",
    "windsurf",
];

pub const SKILL: &str = include_str!("../../../../../../skills/portfolio-ai/SKILL.md");

const CODEX_BEGIN: &str = "# >>> portfolio-ai (managed by portfolio-ai agent integrate)";
const CODEX_END: &str = "# <<< portfolio-ai";

fn config_path(home: &Path, target: &str) -> Option<PathBuf> {
    Some(match target {
        "claude-desktop" => {
            if cfg!(windows) {
                let appdata = if std::env::var_os("PORTFOLIO_AGENT_HOME").is_some() {
                    home.join("AppData").join("Roaming")
                } else {
                    std::env::var_os("APPDATA")
                        .map(PathBuf::from)
                        .unwrap_or_else(|| home.join("AppData").join("Roaming"))
                };
                appdata.join("Claude").join("claude_desktop_config.json")
            } else if cfg!(target_os = "macos") {
                home.join("Library/Application Support/Claude/claude_desktop_config.json")
            } else {
                home.join(".config/Claude/claude_desktop_config.json")
            }
        }
        "claude-code" => home.join(".claude.json"),
        "codex" => home.join(".codex").join("config.toml"),
        "opencode" => home.join(".config").join("opencode").join("opencode.json"),
        "cursor" => home.join(".cursor").join("mcp.json"),
        "windsurf" => home
            .join(".codeium")
            .join("windsurf")
            .join("mcp_config.json"),
        _ => return None,
    })
}

fn skill_path(home: &Path, target: &str) -> Option<PathBuf> {
    match target {
        "claude-code" => Some(
            home.join(".claude")
                .join("skills")
                .join(SERVER_NAME)
                .join("SKILL.md"),
        ),
        "opencode" => Some(
            home.join(".config")
                .join("opencode")
                .join("skills")
                .join(SERVER_NAME)
                .join("SKILL.md"),
        ),
        _ => None,
    }
}

/// Is the harness installed? (its config folder exists)
fn installed(home: &Path, target: &str, path: &Path) -> bool {
    if path.is_file() {
        return true;
    }
    match target {
        // ~/.claude.json lives in the home folder itself; look for ~/.claude.
        "claude-code" => home.join(".claude").is_dir(),
        _ => path.parent().map(Path::is_dir).unwrap_or(false),
    }
}

fn entry(target: &str, exe: &str, args: &[String]) -> Value {
    match target {
        "opencode" => {
            let mut command = vec![json!(exe)];
            command.extend(args.iter().map(|a| json!(a)));
            json!({"type": "local", "command": command, "enabled": true})
        }
        "claude-code" => json!({"type": "stdio", "command": exe, "args": args, "env": {}}),
        _ => json!({"command": exe, "args": args}),
    }
}

fn toml_string(text: &str) -> String {
    format!("'{}'", text.replace('\'', ""))
}

fn codex_block(exe: &str, args: &[String]) -> String {
    let args: Vec<String> = args.iter().map(|a| toml_string(a)).collect();
    format!(
        "{CODEX_BEGIN}\n[mcp_servers.{name}]\ncommand = {exe}\nargs = [{args}]\n{CODEX_END}\n",
        name = SERVER_NAME,
        exe = toml_string(exe),
        args = args.join(", ")
    )
}

fn strip_codex_block(text: &str) -> String {
    let mut out = String::new();
    let mut skipping = false;
    for line in text.lines() {
        if line.trim() == CODEX_BEGIN {
            skipping = true;
            continue;
        }
        if skipping {
            if line.trim() == CODEX_END {
                skipping = false;
            }
            continue;
        }
        out.push_str(line);
        out.push('\n');
    }
    out
}

fn servers_key(target: &str) -> &'static str {
    if target == "opencode" {
        "mcp"
    } else {
        "mcpServers"
    }
}

fn read_json(path: &Path) -> Result<Value, String> {
    match std::fs::read_to_string(path) {
        Ok(text) if text.trim().is_empty() => Ok(json!({})),
        Ok(text) => serde_json::from_str(&text).map_err(|exc| {
            format!(
                "{} is not plain JSON ({exc}); add the snippet by hand",
                path.display()
            )
        }),
        Err(_) => Ok(json!({})),
    }
}

fn backup(path: &Path) -> Result<Option<PathBuf>, String> {
    if !path.is_file() {
        return Ok(None);
    }
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
    let name = format!(
        "{}.bak-portfolio-{stamp}",
        path.file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("config")
    );
    let dest = path.with_file_name(name);
    std::fs::copy(path, &dest).map_err(|exc| exc.to_string())?;
    Ok(Some(dest))
}

fn is_registered(path: &Path, target: &str) -> bool {
    if target == "codex" {
        return std::fs::read_to_string(path)
            .map(|t| t.contains(CODEX_BEGIN))
            .unwrap_or(false);
    }
    read_json(path)
        .ok()
        .and_then(|v| {
            v.get(servers_key(target))
                .and_then(|s| s.get(SERVER_NAME))
                .cloned()
        })
        .is_some()
}

/// Per-target: installed? registered?
pub fn status(_paths: &RepoPaths) -> Value {
    let Some(home) = common::home_dir() else {
        return json!({});
    };
    let mut out = Map::new();
    for target in TARGETS {
        if let Some(path) = config_path(&home, target) {
            out.insert(
                (*target).into(),
                json!({"installed": installed(&home, target, &path), "registered": is_registered(&path, target)}),
            );
        }
    }
    Value::Object(out)
}

fn apply(
    path: &Path,
    target: &str,
    exe: &str,
    args: &[String],
    remove: bool,
) -> Result<Value, String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|exc| exc.to_string())?;
    }
    if target == "codex" {
        let text = std::fs::read_to_string(path).unwrap_or_default();
        let mut next = strip_codex_block(&text);
        if !remove {
            if !next.is_empty() && !next.ends_with("\n\n") {
                next.push('\n');
            }
            next.push_str(&codex_block(exe, args));
        }
        if next == text {
            return Ok(json!({"changed": false}));
        }
        let saved = backup(path)?;
        std::fs::write(path, next).map_err(|exc| exc.to_string())?;
        return Ok(json!({"changed": true, "backup": saved.map(|p| p.display().to_string())}));
    }
    let mut value = read_json(path)?;
    if !value.is_object() {
        return Err(format!("{} does not hold a JSON object", path.display()));
    }
    let key = servers_key(target);
    let root = value.as_object_mut().unwrap();
    let servers = root.entry(key).or_insert_with(|| json!({}));
    let Some(servers) = servers.as_object_mut() else {
        return Err(format!("{key} in {} is not an object", path.display()));
    };
    let changed = if remove {
        servers.remove(SERVER_NAME).is_some()
    } else {
        let new = entry(target, exe, args);
        let changed = servers.get(SERVER_NAME) != Some(&new);
        servers.insert(SERVER_NAME.into(), new);
        changed
    };
    if !changed {
        return Ok(json!({"changed": false}));
    }
    let saved = backup(path)?;
    let text = serde_json::to_string_pretty(&value).map_err(|exc| exc.to_string())?;
    std::fs::write(path, text + "\n").map_err(|exc| exc.to_string())?;
    Ok(json!({"changed": true, "backup": saved.map(|p| p.display().to_string())}))
}

pub fn run(paths: &RepoPaths, args: &[String]) -> Result<Value, String> {
    let mut target = "all".to_string();
    let mut write = false;
    let mut remove = false;
    for arg in args {
        match arg.as_str() {
            "--write" => write = true,
            "--remove" => remove = true,
            "--json" => {}
            other if other.starts_with("--") => {
                return Err(format!("unknown integrate option {other}"))
            }
            other => target = other.to_string(),
        }
    }
    let home = common::home_dir().ok_or("home folder not found")?;
    let explicit = target != "all";
    let targets: Vec<&str> = if explicit {
        if !TARGETS.contains(&target.as_str()) {
            return Err(format!(
                "unknown target {target}; use one of {} or all",
                TARGETS.join(", ")
            ));
        }
        vec![TARGETS.iter().find(|t| **t == target).copied().unwrap()]
    } else {
        TARGETS.to_vec()
    };
    let (exe, server_args) = common::server_command(paths);
    let mut results = Vec::new();
    for target in targets {
        let path = config_path(&home, target).unwrap();
        let present = installed(&home, target, &path);
        let mut item =
            json!({"target": target, "file": path.display().to_string(), "installed": present});
        if !write {
            item["snippet"] = if target == "codex" {
                json!(codex_block(&exe, &server_args))
            } else {
                json!({servers_key(target): {SERVER_NAME: entry(target, &exe, &server_args)}})
            };
        } else if !explicit && !present {
            item["skipped"] = json!("harness not installed");
        } else {
            match apply(&path, target, &exe, &server_args, remove) {
                Ok(result) => item["result"] = result,
                Err(exc) => item["error"] = json!(exc),
            }
            if let Some(skill) = skill_path(&home, target) {
                if remove {
                    let _ = std::fs::remove_file(&skill);
                    if let Some(dir) = skill.parent() {
                        let _ = std::fs::remove_dir(dir);
                    }
                } else if let Some(dir) = skill.parent() {
                    if std::fs::create_dir_all(dir).is_ok() && std::fs::write(&skill, SKILL).is_ok()
                    {
                        item["skill"] = json!(skill.display().to_string());
                    }
                }
            }
            common::audit(
                paths,
                "integrate",
                &json!({"target": target, "remove": remove}),
                "done",
            );
        }
        results.push(item);
    }
    let ok = results.iter().all(|r| r.get("error").is_none());
    Ok(
        json!({"ok": ok, "write": write, "remove": remove, "results": results,
              "hint": if write { "Restart the harness to load the server." } else { "Add --write to merge these entries (a backup is made first)." }}),
    )
}
