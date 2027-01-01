//! `agent doctor` and `agent setup`.

use console_core::config::RepoPaths;
use console_core::python;
use serde_json::{json, Value};

use super::{common, integrate, providers};

/// Example files copied to their real name when missing (never overwritten).
pub const EXAMPLES: &[(&str, &str)] = &[
    ("portfolio_config.example.json", "portfolio_config.json"),
    ("investment_policy.example.json", "investment_policy.json"),
    ("custom_rules.example.json", "custom_rules.json"),
];

fn python_version(paths: &RepoPaths) -> Option<String> {
    let launcher = common::python_launcher(paths);
    let mut command = std::process::Command::new(&launcher.program);
    command.args(&launcher.args).arg("--version");
    let output = command.output().ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout).to_string()
        + &String::from_utf8_lossy(&output.stderr);
    Some(text.trim().to_string())
}

pub fn doctor(paths: &RepoPaths, check_python: bool) -> Value {
    let mut problems: Vec<Value> = Vec::new();
    let mut problem = |id: &str, message: &str, fix: &str| {
        problems.push(json!({"id": id, "message": message, "fix": fix}));
    };

    if !paths.looks_like_repo() {
        problem(
            "repo",
            "This folder is not a Portfolio AI installation",
            "portfolio-ai --repo <path-to-app> agent doctor",
        );
    }
    let launcher = common::python_launcher(paths);
    let python_info = if check_python {
        let version = python_version(paths);
        if version.is_none() {
            problem(
                "python",
                "Python 3.12 was not found",
                "Install the app package (it ships Python) or set the Python launcher in Settings",
            );
        }
        json!({"launcher": launcher.display(), "version": version,
               "bundled": python::Launcher::bundled(paths.root()).is_some()})
    } else {
        json!({"launcher": launcher.display(), "version": "not checked"})
    };

    let mut files = serde_json::Map::new();
    for (example, real) in EXAMPLES {
        let present = paths.root().join(real).is_file();
        files.insert((*real).into(), json!(present));
        if !present && paths.root().join(example).is_file() {
            problem(
                &format!("file:{real}"),
                &format!("{real} is missing"),
                "portfolio-ai agent setup --profile minimal --yes",
            );
        }
    }

    let providers = providers::list(paths);
    let configured: Vec<Value> = providers["providers"]
        .as_array()
        .map(|list| {
            list.iter()
                .filter(|p| p["configured"] == json!(true))
                .map(|p| p["name"].clone())
                .collect()
        })
        .unwrap_or_default();
    let has_ai = providers["providers"]
        .as_array()
        .map(|list| {
            list.iter()
                .any(|p| p["kind"] == json!("ai") && p["configured"] == json!(true))
        })
        .unwrap_or(false);
    if !has_ai {
        problem(
            "provider",
            "No AI provider key is set (reports fall back to rules only)",
            "portfolio-ai agent providers set openrouter --ask",
        );
    }

    let watchdog_running = python::read_pid(&paths.watchdog_pid_file()).is_some();
    let integrations = integrate::status(paths);

    json!({
        "ok": problems.is_empty(),
        "app": "Portfolio AI (Trading212-AI-Assistant)",
        "version": env!("CARGO_PKG_VERSION"),
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "repo": paths.root().display().to_string(),
        "python": python_info,
        "files": files,
        "reports_dir_exists": paths.reports_dir().is_dir(),
        "providers_configured": configured,
        "automation_running": watchdog_running,
        "order_placement": "not available through the agent interface",
        "integrations": integrations,
        "problems": problems,
    })
}

/// Steps for a profile. `(id, description)`.
fn plan(profile: &str) -> Result<Vec<(&'static str, &'static str)>, String> {
    let mut steps = vec![(
        "examples",
        "Copy example config files that are missing (never overwrites)",
    )];
    match profile {
        "minimal" => {}
        "recommended" => {
            steps.push((
                "pip",
                "pip install -r requirements.txt into the app's Python (~300 MB download)",
            ));
            steps.push((
                "agent-files",
                "Create agent_data files from examples (scripts/setup_agent.py)",
            ));
        }
        "full" => {
            steps.push((
                "pip",
                "pip install -r requirements.txt into the app's Python (~300 MB download)",
            ));
            steps.push((
                "agent-files",
                "Create agent_data files from examples (scripts/setup_agent.py)",
            ));
            steps.push((
                "verify",
                "Run the offline environment check (scripts/verify_environment.py)",
            ));
        }
        other => {
            return Err(format!(
                "unknown profile {other}; use minimal, recommended or full"
            ))
        }
    }
    steps.push(("doctor", "Run agent doctor"));
    Ok(steps)
}

fn run_step(paths: &RepoPaths, id: &str) -> Result<String, String> {
    match id {
        "examples" => {
            let mut copied = Vec::new();
            for (example, real) in EXAMPLES {
                let src = paths.root().join(example);
                let dst = paths.root().join(real);
                if src.is_file() && !dst.exists() {
                    std::fs::copy(&src, &dst).map_err(|exc| exc.to_string())?;
                    copied.push(*real);
                }
            }
            Ok(format!(
                "copied: {}",
                if copied.is_empty() {
                    "nothing".into()
                } else {
                    copied.join(", ")
                }
            ))
        }
        "pip" => {
            let launcher = common::python_launcher(paths);
            let status = std::process::Command::new(&launcher.program)
                .args(&launcher.args)
                .args(["-m", "pip", "install", "-r", "requirements.txt"])
                .current_dir(paths.root())
                .stdout(std::process::Stdio::inherit_stderr())
                .status()
                .map_err(|exc| exc.to_string())?;
            status
                .success()
                .then(|| "installed".to_string())
                .ok_or_else(|| "pip install failed".into())
        }
        "agent-files" | "verify" => {
            let script = if id == "verify" {
                "verify_environment.py"
            } else {
                "setup_agent.py"
            };
            let status = common::script_process(paths, script, &[])
                .stdout(std::process::Stdio::inherit_stderr())
                .status()
                .map_err(|exc| exc.to_string())?;
            status
                .success()
                .then(|| "done".to_string())
                .ok_or_else(|| format!("{script} failed"))
        }
        _ => Ok(String::new()),
    }
}

trait InheritStderr {
    fn inherit_stderr() -> std::process::Stdio;
}
impl InheritStderr for std::process::Stdio {
    /// Child stdout goes to our stderr so stdout stays pure JSON.
    fn inherit_stderr() -> std::process::Stdio {
        #[cfg(windows)]
        {
            use std::os::windows::io::AsHandle;
            if let Ok(handle) = std::io::stderr().as_handle().try_clone_to_owned() {
                return std::process::Stdio::from(handle);
            }
        }
        #[cfg(unix)]
        {
            use std::os::fd::AsFd;
            if let Ok(fd) = std::io::stderr().as_fd().try_clone_to_owned() {
                return std::process::Stdio::from(fd);
            }
        }
        std::process::Stdio::null()
    }
}

pub fn setup(paths: &RepoPaths, args: &[String]) -> Result<Value, String> {
    let mut profile = "recommended".to_string();
    let mut yes = false;
    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            "--profile" => {
                profile = args
                    .get(index + 1)
                    .cloned()
                    .ok_or("--profile needs a value")?;
                index += 2;
            }
            "--yes" | "-y" => {
                yes = true;
                index += 1;
            }
            "--json" => index += 1,
            other => return Err(format!("unknown setup option {other}")),
        }
    }
    let steps = plan(&profile)?;
    let listed: Vec<Value> = steps
        .iter()
        .map(|(id, text)| json!({"id": id, "does": text}))
        .collect();
    if !yes {
        return Ok(
            json!({"ok": true, "dry_run": true, "profile": profile, "plan": listed,
                         "run": format!("portfolio-ai agent setup --profile {profile} --yes")}),
        );
    }
    let mut results = Vec::new();
    for (id, text) in &steps {
        if *id == "doctor" {
            continue;
        }
        eprintln!("[setup] {text} ...");
        let result = run_step(paths, id);
        let ok = result.is_ok();
        results.push(json!({"id": id, "ok": ok, "detail": result.unwrap_or_else(|e| e)}));
        if !ok {
            break;
        }
    }
    common::audit(paths, "setup", &json!({"profile": profile}), "done");
    let doctor = doctor(paths, true);
    let ok = results.iter().all(|r| r["ok"] == json!(true));
    Ok(json!({"ok": ok, "profile": profile, "steps": results, "doctor": doctor}))
}
