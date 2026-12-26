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

use std::path::PathBuf;

use console_core::autostart::{normalize_path, StartupMode};
use console_core::config::{find_repo_root, RepoPaths};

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

/// Bring an already running window to the front (single instance on Windows).
#[cfg(target_os = "windows")]
fn activate_existing_window() -> bool {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;

    #[link(name = "user32")]
    extern "system" {
        fn FindWindowW(class: *const u16, title: *const u16) -> *mut std::ffi::c_void;
        fn ShowWindow(hwnd: *mut std::ffi::c_void, cmd: i32) -> i32;
        fn SetForegroundWindow(hwnd: *mut std::ffi::c_void) -> i32;
    }
    const SW_SHOW: i32 = 5;
    const SW_RESTORE: i32 = 9;

    let title: Vec<u16> = OsStr::new("Portfolio Console")
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    unsafe {
        let hwnd = FindWindowW(std::ptr::null(), title.as_ptr());
        if hwnd.is_null() {
            return false;
        }
        ShowWindow(hwnd, SW_SHOW);
        ShowWindow(hwnd, SW_RESTORE);
        SetForegroundWindow(hwnd);
        true
    }
}

#[cfg(not(target_os = "windows"))]
fn activate_existing_window() -> bool {
    false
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
    } else if activate_existing_window() {
        return Ok(());
    }

    let mut settings = app::AppSettings::load(&paths);
    if let Some(mode) = cli_mode {
        settings.startup_mode = mode.label().to_string();
    }
    let start_mode = settings.mode();
    let effective_mode = if start_mode == StartupMode::Tray && !tray::supported() {
        // Linux build has no tray backend: fall back to a taskbar-minimized
        // window instead of starting permanently invisible.
        StartupMode::Minimized
    } else {
        start_mode
    };

    let mut viewport = eframe::egui::ViewportBuilder::default()
        .with_title("Portfolio Console")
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
