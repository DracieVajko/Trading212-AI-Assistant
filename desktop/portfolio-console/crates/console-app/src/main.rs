//! Portfolio Console: a small desktop front end for the portfolio assistant.
//!
//! Tabs: dashboard, config, runs, schedule, settings. The app only edits
//! non-secret config; broker keys stay in the secrets file, outside the repo.

mod app;

use std::path::PathBuf;

use console_core::autostart::StartupMode;
use console_core::config::RepoPaths;

/// Locate the repository root: `--repo`, else walk up from the working dir.
fn find_repo_root(explicit: Option<PathBuf>) -> PathBuf {
    if let Some(root) = explicit {
        return root;
    }
    let start = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let mut candidate = start.as_path();
    for _ in 0..8 {
        if candidate.join("portfolio_config.json").is_file()
            || candidate.join("scripts").join("watchdog.py").is_file()
        {
            return candidate.to_path_buf();
        }
        match candidate.parent() {
            Some(parent) => candidate = parent,
            None => break,
        }
    }
    start
}

fn main() -> eframe::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let repo_arg = args
        .iter()
        .position(|arg| arg == "--repo")
        .and_then(|index| args.get(index + 1))
        .map(PathBuf::from);
    let cli_mode = args.iter().find_map(|arg| StartupMode::from_arg(arg));
    let root = find_repo_root(repo_arg);
    let paths = RepoPaths::new(root);

    let mut settings = app::AppSettings::load(&paths);
    if let Some(mode) = cli_mode {
        settings.startup_mode = mode.label().to_string();
    }
    let start_mode = settings.mode();

    let mut viewport = eframe::egui::ViewportBuilder::default()
        .with_title("Portfolio Console")
        .with_inner_size([1080.0, 720.0])
        .with_min_inner_size([760.0, 480.0]);
    if start_mode == StartupMode::Maximized {
        viewport = viewport.with_maximized(true);
    }
    if start_mode == StartupMode::Minimized {
        // Start hidden, then minimize on the first frame (taskbar entry kept).
        viewport = viewport.with_visible(false);
    }

    let options = eframe::NativeOptions {
        viewport,
        // OpenGL (glow) measured much lower RAM than wgpu on this machine.
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };
    eframe::run_native(
        "Portfolio Console",
        options,
        Box::new(move |cc| {
            Ok(Box::new(app::ConsoleApp::new(
                cc, paths, settings, start_mode,
            )))
        }),
    )
}
