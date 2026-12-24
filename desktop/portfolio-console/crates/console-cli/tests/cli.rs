//! CLI behavior tests against a temporary repository (no processes spawned).

use console_cli::{parse_value, run};
use console_core::config::RepoPaths;
use serde_json::{json, Value};

fn repo() -> (RepoPaths, std::path::PathBuf) {
    let dir = std::env::temp_dir().join(format!(
        "console-cli-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(dir.join("scripts")).unwrap();
    std::fs::write(dir.join("scripts").join("watchdog.py"), "").unwrap();
    std::fs::write(
        dir.join("portfolio_config.json"),
        serde_json::to_string_pretty(&json!({
            "settings": {
                "broker": "manual",
                "watchlist": ["aapl"]
            }
        }))
        .unwrap(),
    )
    .unwrap();
    (RepoPaths::new(dir.clone()), dir)
}

fn args(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

fn config(paths: &RepoPaths) -> Value {
    console_core::config::load_json(&paths.config_file()).unwrap()
}

#[test]
fn value_parsing() {
    assert_eq!(parse_value("true"), json!(true));
    assert_eq!(parse_value("250"), json!(250));
    assert_eq!(parse_value("[\"A\"]"), json!(["A"]));
    assert_eq!(parse_value("08:30"), json!("08:30"));
    assert_eq!(parse_value("alpaca"), json!("alpaca"));
}

#[test]
fn show_prints_settings() {
    let (paths, dir) = repo();
    let out = run(&args(&["show"]), &paths);
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(out.stdout.contains("broker: manual"));
    assert!(out.stdout.contains("watchlist: AAPL"));
    assert!(out.stdout.contains("next run:"));
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn config_get_set_unset() {
    let (paths, dir) = repo();

    let out = run(
        &args(&[
            "config",
            "set",
            "settings.day_trader.execution.live_enabled",
            "true",
        ]),
        &paths,
    );
    assert_eq!(out.code, 0);
    assert_eq!(
        config(&paths)["settings"]["day_trader"]["execution"]["live_enabled"],
        json!(true)
    );

    let out = run(
        &args(&[
            "config",
            "get",
            "settings.day_trader.execution.live_enabled",
        ]),
        &paths,
    );
    assert_eq!(
        out.stdout,
        "settings.day_trader.execution.live_enabled: true"
    );

    let out = run(
        &args(&[
            "config",
            "unset",
            "settings.day_trader.execution.live_enabled",
        ]),
        &paths,
    );
    assert_eq!(out.code, 0);
    assert!(config(&paths)["settings"]["day_trader"]["execution"]
        .get("live_enabled")
        .is_none());

    let out = run(
        &args(&[
            "config",
            "get",
            "settings.day_trader.execution.live_enabled",
        ]),
        &paths,
    );
    assert_eq!(out.code, 1);
    assert!(out.stderr.contains("(not set)"));
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn watchlist_commands_keep_the_shape() {
    let (paths, dir) = repo();
    let out = run(&args(&["watchlist", "add", "msft", "AAPL"]), &paths);
    assert_eq!(out.stdout, "AAPL\nMSFT");
    assert!(config(&paths)["settings"]["watchlist"].is_array());

    let out = run(&args(&["watchlist", "remove", "aapl"]), &paths);
    assert_eq!(out.stdout, "MSFT");
    let out = run(&args(&["watchlist", "list"]), &paths);
    assert_eq!(out.stdout, "MSFT");
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn runs_lists_and_filters_artifacts() {
    let (paths, dir) = repo();
    std::fs::create_dir_all(paths.reports_dir().join("digest")).unwrap();
    std::fs::write(
        paths
            .reports_dir()
            .join("digest")
            .join("digest_2026-12-09.md"),
        "x",
    )
    .unwrap();
    std::fs::create_dir_all(paths.reports_dir().join("current")).unwrap();
    std::fs::write(paths.reports_dir().join("current").join("brief.md"), "x").unwrap();

    let out = run(&args(&["runs", "--limit", "5"]), &paths);
    assert_eq!(out.code, 0);
    assert!(out.stdout.contains("digest/digest_2026-12-09.md"));
    assert!(out.stdout.contains("current/brief.md"));

    let out = run(&args(&["runs", "--kind", "digest"]), &paths);
    assert!(out.stdout.contains("digest_2026-12-09.md"));
    assert!(!out.stdout.contains("brief.md"));

    let out = run(&args(&["runs", "--query", "brief"]), &paths);
    assert!(out.stdout.contains("brief.md"));
    assert!(!out.stdout.contains("digest_2026"));

    let out = run(&args(&["runs", "--kind", "nope"]), &paths);
    assert_eq!(out.code, 1);
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn schedule_add_remove() {
    let (paths, dir) = repo();
    let out = run(&args(&["schedule", "add", "8:5"]), &paths);
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(out.stdout.contains("added 08:05"));
    let saved = console_core::schedule::WatchdogConfig::load(&paths.watchdog_file()).unwrap();
    assert_eq!(saved.sorted_runs(), vec!["08:05"]);

    let out = run(&args(&["schedule", "list"]), &paths);
    assert!(out.stdout.contains("runs: 08:05"));

    let out = run(&args(&["schedule", "remove", "08:05"]), &paths);
    assert!(out.stdout.contains("removed 08:05"));
    let out = run(&args(&["schedule", "remove", "08:05"]), &paths);
    assert_eq!(out.code, 1);
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn autostart_status_renders_state_path_and_command() {
    let out = run(&args(&["autostart", "status"]), &RepoPaths::new("."));
    assert_eq!(out.code, 0);
    assert!(out.stdout.contains("autostart:"));
    assert!(out.stdout.contains("state:"));
    assert!(out.stdout.contains("file:"));
    assert!(out.stdout.contains("mode:"));
    assert!(out.stdout.contains("command:"));
    assert!(out.stdout.contains("--repo"));
}

#[test]
fn launcher_status_renders_a_known_path() {
    let out = run(&args(&["launcher", "status"]), &RepoPaths::new("."));
    assert_eq!(out.code, 0);
    assert!(out.stdout.contains("launcher:"));
    assert!(out.stdout.contains("state:"));
    assert!(out.stdout.contains("file:"));
}

#[test]
fn unknown_command_and_help() {
    let (paths, dir) = repo();
    let out = run(&args(&["nope"]), &paths);
    assert_eq!(out.code, 1);
    assert!(out.stderr.contains("unknown command"));

    let out = run(&args(&["help"]), &paths);
    assert_eq!(out.code, 0);
    assert!(out.stdout.contains("console-cli config"));
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn find_repo_root_walks_up() {
    let (paths, dir) = repo();
    let nested = paths.root().join("desktop").join("deep");
    std::fs::create_dir_all(&nested).unwrap();
    assert_eq!(console_cli::find_repo_root(&nested), Some(dir.clone()));
    std::fs::remove_dir_all(dir).ok();
}
