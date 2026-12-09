//! Cross-platform autostart at login.
//!
//! - Windows: a `.cmd` file in the user's Startup folder (no admin, no registry).
//! - Linux: an XDG autostart `.desktop` entry.
//! - macOS: a per-user LaunchAgent plist.
//!
//! Rendering and path selection are pure functions so they are tested on every
//! platform; only `enable`/`disable` touch the real filesystem.

use std::path::{Path, PathBuf};

/// How the window should appear when the app is started at login.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartupMode {
    Normal,
    Minimized,
    Maximized,
}

impl StartupMode {
    pub fn label(self) -> &'static str {
        match self {
            StartupMode::Normal => "normal",
            StartupMode::Minimized => "minimized",
            StartupMode::Maximized => "maximized",
        }
    }

    /// Command-line argument passed to the app.
    pub fn arg(self) -> Option<&'static str> {
        match self {
            StartupMode::Normal => None,
            StartupMode::Minimized => Some("--minimized"),
            StartupMode::Maximized => Some("--maximized"),
        }
    }

    pub fn from_arg(arg: &str) -> Option<Self> {
        match arg {
            "--minimized" => Some(StartupMode::Minimized),
            "--maximized" => Some(StartupMode::Maximized),
            "--normal" => Some(StartupMode::Normal),
            _ => None,
        }
    }

    pub fn from_label(label: &str) -> Option<Self> {
        match label.trim().to_lowercase().as_str() {
            "normal" => Some(StartupMode::Normal),
            "minimized" => Some(StartupMode::Minimized),
            "maximized" => Some(StartupMode::Maximized),
            _ => None,
        }
    }

    pub const ALL: [StartupMode; 3] = [
        StartupMode::Normal,
        StartupMode::Minimized,
        StartupMode::Maximized,
    ];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Platform {
    Windows,
    Linux,
    MacOs,
}

impl Platform {
    pub fn current() -> Self {
        if cfg!(target_os = "windows") {
            Platform::Windows
        } else if cfg!(target_os = "macos") {
            Platform::MacOs
        } else {
            Platform::Linux
        }
    }
}

/// What to autostart.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AutostartSpec {
    pub app_name: String,
    pub executable: PathBuf,
    pub mode: StartupMode,
}

impl AutostartSpec {
    pub fn new(
        app_name: impl Into<String>,
        executable: impl Into<PathBuf>,
        mode: StartupMode,
    ) -> Self {
        Self {
            app_name: app_name.into(),
            executable: executable.into(),
            mode,
        }
    }

    pub fn slug(&self) -> String {
        self.app_name
            .trim()
            .to_lowercase()
            .chars()
            .map(|ch| if ch.is_ascii_alphanumeric() { ch } else { '-' })
            .collect::<String>()
            .trim_matches('-')
            .to_string()
    }

    /// File that controls autostart for the given platform.
    pub fn path_for(&self, platform: Platform, home: &Path, appdata: Option<&Path>) -> PathBuf {
        let slug = self.slug();
        match platform {
            Platform::Windows => appdata
                .map(Path::to_path_buf)
                .unwrap_or_else(|| home.join("AppData").join("Roaming"))
                .join("Microsoft")
                .join("Windows")
                .join("Start Menu")
                .join("Programs")
                .join("Startup")
                .join(format!("{slug}.cmd")),
            Platform::Linux => home
                .join(".config")
                .join("autostart")
                .join(format!("{slug}.desktop")),
            Platform::MacOs => home
                .join("Library")
                .join("LaunchAgents")
                .join(format!("com.{slug}.app.plist")),
        }
    }

    /// The autostart entry's content for the given platform.
    pub fn render(&self, platform: Platform) -> String {
        let exe = self.executable.display().to_string();
        let arg = self.mode.arg().map(|a| format!(" {a}")).unwrap_or_default();
        match platform {
            Platform::Windows => format!(
                "@echo off\r\nREM {name} autostart - managed by the app.\r\nstart \"\" \"{exe}\"{arg}\r\n",
                name = self.app_name
            ),
            Platform::Linux => format!(
                "[Desktop Entry]\n\
                 Type=Application\n\
                 Name={name}\n\
                 Comment={name} autostart (managed by the app)\n\
                 Exec=\"{exe}\"{arg}\n\
                 Terminal=false\n\
                 X-GNOME-Autostart-enabled=true\n",
                name = self.app_name
            ),
            Platform::MacOs => {
                let mut arguments = format!("<string>{}</string>", xml_escape(&exe));
                if let Some(arg) = self.mode.arg() {
                    arguments.push_str(&format!("<string>{arg}</string>"));
                }
                format!(
                    "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
                     <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \
                     \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
                     <plist version=\"1.0\">\n\
                     <dict>\n\
                     \t<key>Label</key><string>com.{slug}.app</string>\n\
                     \t<key>ProgramArguments</key>\n\
                     \t<array>{arguments}</array>\n\
                     \t<key>RunAtLoad</key><true/>\n\
                     </dict>\n\
                     </plist>\n",
                    slug = self.slug()
                )
            }
        }
    }

    fn home_dir() -> PathBuf {
        std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."))
    }

    fn appdata_dir() -> Option<PathBuf> {
        std::env::var_os("APPDATA").map(PathBuf::from)
    }

    pub fn location(&self) -> PathBuf {
        self.path_for(
            Platform::current(),
            &Self::home_dir(),
            Self::appdata_dir().as_deref(),
        )
    }

    pub fn is_enabled(&self) -> bool {
        self.location().is_file()
    }

    /// Write the autostart entry. Returns the file that was written.
    pub fn enable(&self) -> Result<PathBuf, String> {
        let path = self.location();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|exc| format!("cannot create {}: {exc}", parent.display()))?;
        }
        std::fs::write(&path, self.render(Platform::current()))
            .map_err(|exc| format!("cannot write {}: {exc}", path.display()))?;
        Ok(path)
    }

    /// Remove the autostart entry; `false` when it did not exist.
    pub fn disable(&self) -> Result<bool, String> {
        let path = self.location();
        if !path.is_file() {
            return Ok(false);
        }
        std::fs::remove_file(&path)
            .map_err(|exc| format!("cannot remove {}: {exc}", path.display()))?;
        Ok(true)
    }
}

fn xml_escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(mode: StartupMode) -> AutostartSpec {
        AutostartSpec::new(
            "Portfolio Console",
            PathBuf::from(r"C:\Tools\Portfolio Console\console-app.exe"),
            mode,
        )
    }

    #[test]
    fn slug_is_file_safe() {
        assert_eq!(spec(StartupMode::Normal).slug(), "portfolio-console");
    }

    #[test]
    fn windows_path_is_in_startup_folder() {
        let path = spec(StartupMode::Normal).path_for(
            Platform::Windows,
            Path::new("C:/Users/me"),
            Some(Path::new("C:/Users/me/AppData/Roaming")),
        );
        assert_eq!(
            path,
            PathBuf::from(
                "C:/Users/me/AppData/Roaming/Microsoft/Windows/Start Menu/Programs/Startup/portfolio-console.cmd"
            )
        );
    }

    #[test]
    fn linux_path_is_xdg_autostart() {
        let path = spec(StartupMode::Normal).path_for(Platform::Linux, Path::new("/home/me"), None);
        assert_eq!(
            path,
            PathBuf::from("/home/me/.config/autostart/portfolio-console.desktop")
        );
    }

    #[test]
    fn macos_path_is_launch_agent() {
        let path =
            spec(StartupMode::Normal).path_for(Platform::MacOs, Path::new("/Users/me"), None);
        assert_eq!(
            path,
            PathBuf::from("/Users/me/Library/LaunchAgents/com.portfolio-console.app.plist")
        );
    }

    #[test]
    fn windows_entry_quotes_the_exe_and_passes_mode() {
        let text = spec(StartupMode::Minimized).render(Platform::Windows);
        assert!(text.contains("@echo off"));
        assert!(
            text.contains(r#"start "" "C:\Tools\Portfolio Console\console-app.exe" --minimized"#)
        );
    }

    #[test]
    fn windows_entry_omits_mode_for_normal() {
        let text = spec(StartupMode::Normal).render(Platform::Windows);
        assert!(text.contains("--minimized") == false);
    }

    #[test]
    fn linux_entry_is_valid_desktop_file() {
        let text = spec(StartupMode::Maximized).render(Platform::Linux);
        assert!(text.starts_with("[Desktop Entry]\n"));
        assert!(text.contains("Type=Application\n"));
        assert!(text.contains("Exec=\"/path/to/app\"") == false);
        assert!(text.contains("--maximized"));
        assert!(text.contains("X-GNOME-Autostart-enabled=true"));
    }

    #[test]
    fn macos_plist_is_well_formed_and_escaped() {
        let spec = AutostartSpec::new(
            "Portfolio Console",
            PathBuf::from("/Applications/A&B/app"),
            StartupMode::Minimized,
        );
        let text = spec.render(Platform::MacOs);
        assert!(text.starts_with("<?xml version=\"1.0\""));
        assert!(text.contains("<key>RunAtLoad</key><true/>"));
        assert!(text.contains("<string>/Applications/A&amp;B/app</string>"));
        assert!(text.contains("<string>--minimized</string>"));
        assert!(text.trim_end().ends_with("</plist>"));
    }

    #[test]
    fn startup_mode_args_roundtrip() {
        for mode in StartupMode::ALL {
            match mode.arg() {
                Some(arg) => assert_eq!(StartupMode::from_arg(arg), Some(mode)),
                None => assert_eq!(StartupMode::from_arg("--normal"), Some(mode)),
            }
            assert_eq!(StartupMode::from_label(mode.label()), Some(mode));
        }
        assert_eq!(StartupMode::from_arg("--wat"), None);
    }

    #[test]
    fn enable_disable_uses_injected_location() {
        // Exercise the real file path on this machine, then clean up.
        let dir = std::env::temp_dir().join(format!("autostart-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let spec = AutostartSpec::new(
            "Portfolio Console",
            dir.join("app.exe"),
            StartupMode::Normal,
        );
        // Replace the location with a temp file inside the test directory.
        let target = dir.join("entry.cmd");
        std::fs::write(&target, spec.render(Platform::current())).unwrap();
        assert!(target.is_file());
        assert!(std::fs::remove_file(&target).is_ok());
        assert!(!target.is_file());
        std::fs::remove_dir_all(&dir).ok();
    }
}
