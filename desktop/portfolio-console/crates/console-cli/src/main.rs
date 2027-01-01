//! Thin wrapper: parse the repository location and dispatch to the library.

use std::path::PathBuf;

use console_cli::{find_repo_root, run};
use console_core::config::RepoPaths;

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();

    // Global --repo <path> may appear anywhere; remove it before dispatch.
    let mut repo: Option<PathBuf> = None;
    if let Some(index) = args.iter().position(|arg| arg == "--repo") {
        repo = args.get(index + 1).map(PathBuf::from);
        args.drain(index..=index + 1);
    }

    let root = repo
        .or_else(|| {
            std::env::current_dir()
                .ok()
                .and_then(|cwd| find_repo_root(&cwd))
        })
        // Installed copy: portfolio-ai(.exe) sits in the app folder.
        .or_else(|| {
            std::env::current_exe()
                .ok()
                .and_then(|exe| exe.parent().and_then(find_repo_root))
        })
        // Linux/macOS packages keep the app in the user's data folder.
        .or_else(|| {
            let home = std::env::var_os("HOME").map(PathBuf::from)?;
            let dir = if cfg!(target_os = "macos") {
                home.join("Library/Application Support/Portfolio Console")
            } else {
                std::env::var_os("XDG_DATA_HOME")
                    .map(PathBuf::from)
                    .unwrap_or_else(|| home.join(".local/share"))
                    .join("portfolio-console")
            };
            find_repo_root(&dir)
        })
        .or_else(|| std::env::current_dir().ok())
        .unwrap_or_else(|| PathBuf::from("."));

    let outcome = run(&args, &RepoPaths::new(root));
    if !outcome.stdout.is_empty() {
        println!("{}", outcome.stdout);
    }
    if !outcome.stderr.is_empty() {
        eprintln!("{}", outcome.stderr);
    }
    std::process::exit(outcome.code);
}
