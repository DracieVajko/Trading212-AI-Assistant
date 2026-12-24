//! Portfolio Console: a small desktop front end for the portfolio assistant.
//!
//! Tabs: dashboard, config, runs, schedule, settings. The app only edits
//! non-secret config; broker keys stay in the secrets file, outside the repo.

mod app;
mod theme;

use std::path::PathBuf;

use console_core::autostart::{normalize_path, StartupMode};
use console_core::config::{find_repo_root, RepoPaths};

/// Locate the repository root: `--repo`, else walk up from the working dir.
fn find_root(explicit: Option<PathBuf>) -> PathBuf {
    let root = match explicit {
        Some(root) => root,
        None => {
            let start = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
            find_repo_root(&start).unwrap_or(start)
        }
    };
    // Launchers and autostart entries need an absolute path.
    normalize_path(root.canonicalize().unwrap_or(root))
}

fn main() -> eframe::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let repo_arg = args
        .iter()
        .position(|arg| arg == "--repo")
        .and_then(|index| args.get(index + 1))
        .map(PathBuf::from);
    let cli_mode = args.iter().find_map(|arg| StartupMode::from_arg(arg));
    let root = find_root(repo_arg);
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
