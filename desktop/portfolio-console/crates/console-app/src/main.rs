//! Portfolio Console: a native desktop app for the portfolio assistant.
//!
//! The app uses egui (OpenGL) with a system tray icon, a searchable app
//! launcher and per-user autostart entries. It never reads secret values:
//! broker and LLM keys stay in the secrets file and are only written from the
//! masked form in Config.

// Do not open a console window behind the GUI on release Windows builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod charts;
mod i18n;
mod markdown;
mod theme;
mod tray;
mod window;

use std::path::PathBuf;

use console_core::autostart::{normalize_path, StartupMode};
use console_core::config::{find_repo_root, RepoPaths};

/// Window title; a second launch finds the running window by it.
const TITLE: &str = "Portfolio Console";

const WINDOW_ICON_RGBA: &[u8] = include_bytes!("../../../assets/icon-256.rgba");

/// Locate the repository root: `--repo`, else walk up from the working dir.
fn find_root(explicit: Option<PathBuf>) -> PathBuf {
    let root = match explicit {
        Some(root) => root,
        None => {
            let start = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
            // Started by double click: the app sits inside the program folder.
            find_repo_root(&start)
                .or_else(|| find_repo_root(console_core::python::current_exe().parent()?))
                .unwrap_or(start)
        }
    };
    // Launchers and autostart entries need an absolute path.
    normalize_path(root.canonicalize().unwrap_or(root))
}

/// How the window opens. The sign-in entry always names its mode; a start
/// without one is a click by the user, who expects to see the window.
fn opening_mode(from_entry: Option<StartupMode>, saved: StartupMode) -> StartupMode {
    match (from_entry, saved) {
        (Some(mode), _) => mode,
        (None, StartupMode::Maximized) => StartupMode::Maximized,
        (None, _) => StartupMode::Normal,
    }
}

/// Installers ship their own Python in `python/`. Use it unless the user chose
/// another interpreter; a path to an older install location is replaced too.
fn use_bundled_python(settings: &mut app::AppSettings, root: &std::path::Path) {
    use console_core::python::{Launcher, Platform};
    let Some(bundled) = Launcher::bundled(root) else {
        return;
    };
    let saved = Launcher::parse(&settings.python_launcher);
    let default = Launcher::default_for(Platform::current());
    let stale_bundle = !std::path::Path::new(&saved.program).is_file()
        && saved.program.replace('\\', "/").contains("/python/");
    if saved == default || stale_bundle || settings.python_launcher.trim().is_empty() {
        settings.python_launcher = bundled.to_setting();
    }
}

fn window_icon() -> eframe::egui::IconData {
    eframe::egui::IconData {
        rgba: WINDOW_ICON_RGBA.to_vec(),
        width: 256,
        height: 256,
    }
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

    // A second launch (for example from the launcher or autostart) focuses
    // the window that is already running instead of duplicating the app.
    // After an update the old window is still closing, so it is not looked for.
    if args.iter().any(|arg| arg == "--after-update") {
        std::thread::sleep(std::time::Duration::from_millis(800));
    } else {
        #[cfg(target_os = "windows")]
        if window::activate_existing(TITLE)
            || window::another_copy_runs(TITLE, std::time::Duration::from_secs(10))
        {
            return Ok(());
        }
    }

    let mut settings = app::AppSettings::load(&paths);
    use_bundled_python(&mut settings, paths.root());
    if let Some(mode) = cli_mode {
        settings.startup_mode = mode.label().to_string();
    }
    let start_mode = opening_mode(cli_mode, settings.mode());
    let effective_mode = if start_mode == StartupMode::Tray && !tray::supported() {
        // Linux build has no tray backend: fall back to a taskbar-minimized
        // window instead of starting permanently invisible.
        StartupMode::Minimized
    } else {
        start_mode
    };

    let mut viewport = eframe::egui::ViewportBuilder::default()
        .with_title(TITLE)
        .with_app_id("portfolio-console")
        .with_icon(window_icon())
        .with_inner_size([1220.0, 800.0])
        .with_min_inner_size([640.0, 480.0]);
    if effective_mode == StartupMode::Maximized {
        viewport = viewport.with_maximized(true);
    }
    if matches!(effective_mode, StartupMode::Minimized | StartupMode::Tray) {
        // Start hidden, then either minimize to the taskbar or stay in the tray.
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
                cc,
                paths,
                settings,
                effective_mode,
            )))
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_sign_in_entry_starts_hidden() {
        use StartupMode::{Maximized, Minimized, Normal, Tray};
        assert_eq!(opening_mode(Some(Tray), Normal), Tray);
        assert_eq!(opening_mode(Some(Minimized), Tray), Minimized);
        assert_eq!(opening_mode(None, Tray), Normal);
        assert_eq!(opening_mode(None, Minimized), Normal);
        assert_eq!(opening_mode(None, Maximized), Maximized);
    }
}
