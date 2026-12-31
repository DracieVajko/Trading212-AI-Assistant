//! `portfolio-ai agent …`: the interface for AI harnesses (doctor, setup,
//! providers, integrate, mcp). Output is JSON. No command places trades.

pub mod common;
pub mod doctor;
pub mod integrate;
pub mod jobs;
pub mod providers;
pub mod server;
pub mod tools;

use console_core::config::RepoPaths;
use serde_json::Value;

use crate::Outcome;

pub fn usage() -> String {
    [
        "portfolio-ai agent doctor",
        "portfolio-ai agent setup [--profile minimal|recommended|full] [--yes]",
        "portfolio-ai agent providers list|set|test [name|KEY] [--key-env VAR | --key-file PATH | --ask]",
        "portfolio-ai agent integrate [claude-desktop|claude-code|codex|opencode|cursor|windsurf|all] [--write] [--remove]",
        "portfolio-ai agent mcp [--http [--port N]]",
    ]
    .join("\n")
}

fn json_outcome(result: Result<Value, String>) -> Outcome {
    match result {
        Ok(value) => {
            let ok = value.get("ok").and_then(Value::as_bool).unwrap_or(true);
            Outcome {
                code: if ok { 0 } else { 1 },
                stdout: common::pretty(&value),
                stderr: String::new(),
            }
        }
        Err(exc) => Outcome {
            code: 1,
            stdout: common::pretty(&serde_json::json!({"ok": false, "error": exc})),
            stderr: String::new(),
        },
    }
}

pub fn run(paths: &RepoPaths, args: &[String]) -> Outcome {
    let args: Vec<String> = args
        .iter()
        .filter(|a| a.as_str() != "--json")
        .cloned()
        .collect();
    let Some(command) = args.first().map(String::as_str) else {
        return Outcome {
            code: 0,
            stdout: usage(),
            stderr: String::new(),
        };
    };
    let rest = &args[1..];
    match command {
        "doctor" => json_outcome(Ok(doctor::doctor(paths, true))),
        "setup" => json_outcome(doctor::setup(paths, rest)),
        "providers" => match rest.first().map(String::as_str).unwrap_or("list") {
            "list" => json_outcome(Ok(providers::list(paths))),
            "set" => json_outcome(providers::set(paths, &rest[1..])),
            "test" => json_outcome(Ok(providers::test(paths, rest.get(1).map(String::as_str)))),
            other => json_outcome(Err(format!("unknown providers action {other}"))),
        },
        "integrate" => json_outcome(integrate::run(paths, rest)),
        "mcp" => {
            let ctx = tools::Ctx::new(paths.clone());
            if rest.iter().any(|a| a == "--http") {
                let port = rest
                    .iter()
                    .position(|a| a == "--port")
                    .and_then(|i| rest.get(i + 1))
                    .and_then(|p| p.parse().ok())
                    .unwrap_or(8791);
                match server::serve_http(&ctx, port) {
                    Ok(code) => Outcome {
                        code,
                        stdout: String::new(),
                        stderr: String::new(),
                    },
                    Err(exc) => Outcome {
                        code: 1,
                        stdout: String::new(),
                        stderr: exc,
                    },
                }
            } else {
                Outcome {
                    code: server::serve_stdio(&ctx),
                    stdout: String::new(),
                    stderr: String::new(),
                }
            }
        }
        "help" | "--help" => Outcome {
            code: 0,
            stdout: usage(),
            stderr: String::new(),
        },
        other => json_outcome(Err(format!("unknown agent command {other}\n{}", usage()))),
    }
}
