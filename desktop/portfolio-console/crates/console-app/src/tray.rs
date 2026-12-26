//! System tray icon and menu.
//!
//! Windows and macOS use the `tray-icon` crate. Linux builds without tray
//! support (no GTK/AppIndicator system dependency): the app still runs and the
//! UI explains that tray is unavailable on this platform.

use std::sync::mpsc::{channel, Receiver, Sender};

/// Actions emitted by the tray icon or its context menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
// Linux has no tray yet, so nothing creates these there.
#[cfg_attr(not(any(target_os = "windows", target_os = "macos")), allow(dead_code))]
pub enum TrayAction {
    Toggle,
    Show,
    Hide,
    StartWatchdog,
    StopWatchdog,
    OpenReports,
    Quit,
}

/// True when the system tray is compiled and available.
pub fn supported() -> bool {
    cfg!(any(target_os = "windows", target_os = "macos"))
}

pub struct Tray {
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    icon: tray_icon::TrayIcon,
    receiver: Receiver<TrayAction>,
    tooltip: String,
}

impl Tray {
    /// Create the tray icon. `repaint` is called whenever an event arrives so
    /// the (possibly hidden) egui window wakes up and processes it.
    pub fn new(repaint: impl Fn() + Send + Sync + 'static) -> Result<Self, String> {
        let (sender, receiver): (Sender<TrayAction>, Receiver<TrayAction>) = channel();
        let repaint: std::sync::Arc<dyn Fn() + Send + Sync> = std::sync::Arc::new(repaint);

        #[cfg(any(target_os = "windows", target_os = "macos"))]
        {
            use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
            use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};

            let tx_menu = sender.clone();
            let tx_tray = sender.clone();
            let wake_menu = repaint.clone();
            let wake_tray = repaint.clone();

            MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |event: MenuEvent| {
                let action = match event.id().as_ref() {
                    "open" => Some(TrayAction::Show),
                    "hide" => Some(TrayAction::Hide),
                    "start-watchdog" => Some(TrayAction::StartWatchdog),
                    "stop-watchdog" => Some(TrayAction::StopWatchdog),
                    "open-reports" => Some(TrayAction::OpenReports),
                    "quit" => Some(TrayAction::Quit),
                    _ => None,
                };
                if let Some(action) = action {
                    let _ = tx_menu.send(action);
                    wake_menu();
                }
            })));

            TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
                if let TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                } = event
                {
                    let _ = tx_tray.send(TrayAction::Toggle);
                    wake_tray();
                }
            }));

            let open = MenuItem::with_id(
                "open",
                crate::i18n::tr("Open Portfolio Console"),
                true,
                None::<tray_icon::menu::accelerator::Accelerator>,
            );
            let hide = MenuItem::with_id(
                "hide",
                crate::i18n::tr("Hide window"),
                true,
                None::<tray_icon::menu::accelerator::Accelerator>,
            );
            let start = MenuItem::with_id(
                "start-watchdog",
                crate::i18n::tr("Turn automatic runs on"),
                true,
                None::<tray_icon::menu::accelerator::Accelerator>,
            );
            let stop = MenuItem::with_id(
                "stop-watchdog",
                crate::i18n::tr("Turn automatic runs off"),
                true,
                None::<tray_icon::menu::accelerator::Accelerator>,
            );
            let reports = MenuItem::with_id(
                "open-reports",
                crate::i18n::tr("Open reports folder"),
                true,
                None::<tray_icon::menu::accelerator::Accelerator>,
            );
            let quit = MenuItem::with_id(
                "quit",
                crate::i18n::tr("Quit Portfolio Console"),
                true,
                None::<tray_icon::menu::accelerator::Accelerator>,
            );
            let separator_one = PredefinedMenuItem::separator();
            let separator_two = PredefinedMenuItem::separator();
            let separator_three = PredefinedMenuItem::separator();
            let menu = Menu::new();
            menu.append_items(&[
                &open,
                &hide,
                &separator_one,
                &start,
                &stop,
                &separator_two,
                &reports,
                &separator_three,
                &quit,
            ])
            .map_err(|exc| format!("tray menu: {exc}"))?;

            const ICON_RGBA: &[u8] = include_bytes!("../../../assets/icon-32.rgba");
            let icon = Icon::from_rgba(ICON_RGBA.to_vec(), 32, 32)
                .map_err(|exc| format!("tray icon: {exc}"))?;
            let tray = TrayIconBuilder::new()
                .with_menu(Box::new(menu))
                .with_tooltip("Portfolio Console")
                .with_icon(icon)
                .with_menu_on_left_click(false)
                .build()
                .map_err(|exc| format!("tray icon: {exc}"))?;

            Ok(Self {
                icon: tray,
                receiver,
                tooltip: "Portfolio Console".to_string(),
            })
        }

        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        {
            let _ = (sender, receiver, repaint);
            Err("system tray is not available on this platform".to_string())
        }
    }

    /// Drain the next pending tray action without blocking.
    pub fn try_recv(&self) -> Option<TrayAction> {
        self.receiver.try_recv().ok()
    }

    /// Update the hover tooltip (for example with watchdog state).
    pub fn set_tooltip(&mut self, text: &str) {
        if self.tooltip == text {
            return;
        }
        self.tooltip = text.to_string();
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        {
            let _ = self.icon.set_tooltip(Some(text));
        }
    }
}

/// Open a folder in the OS file manager (used by the tray and settings).
pub fn open_folder(path: &std::path::Path) -> Result<(), String> {
    if !path.exists() {
        return Err(format!("folder does not exist: {}", path.display()));
    }
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("explorer")
            .arg(path)
            .spawn()
            .map(|_| ())
            .map_err(|exc| exc.to_string())
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(path)
            .spawn()
            .map(|_| ())
            .map_err(|exc| exc.to_string())
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::process::Command::new("xdg-open")
            .arg(path)
            .spawn()
            .map(|_| ())
            .map_err(|exc| exc.to_string())
    }
}
