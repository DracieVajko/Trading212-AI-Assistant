//! Cross-platform app launchers and autostart at login.
//!
//! - **Windows:** `.lnk` shortcuts in the Start Menu (searchable) and in the
//!   Startup folder (autostart), created through `WScript.Shell`.
//! - **Linux:** XDG `.desktop` entries in `~/.local/share/applications`
//!   (app menu / search) and `~/.config/autostart` (autostart).
//! - **macOS:** an `.app` bundle in `~/Applications` (Spotlight / Launchpad)
//!   and a per-user LaunchAgent plist.
//!
//! Every entry embeds the repository path (`--repo <root>`) so the app works
//! regardless of the working directory chosen by the OS. The rendering and
//! path selection are pure functions so they are tested on every platform;
//! only `enable`/`disable`/`install_launcher`/`remove_launcher` touch the
//! real filesystem and OS tools.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// App icon for Linux launchers (256x256 PNG bundled into the binary).
pub const ICON_PNG: &[u8] = include_bytes!("../../../assets/icon.png");

/// How the window should appear when the app is started at login.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartupMode {
    Normal,
    Minimized,
    Maximized,
    /// Start hidden: only the system tray icon is visible.
    Tray,
}

impl StartupMode {
    pub fn label(self) -> &'static str {
        match self {
            StartupMode::Normal => "normal",
            StartupMode::Minimized => "minimized",
            StartupMode::Maximized => "maximized",
            StartupMode::Tray => "tray",
        }
    }

    /// Command-line argument passed to the app.
    pub fn arg(self) -> Option<&'static str> {
        match self {
            StartupMode::Normal => None,
            StartupMode::Minimized => Some("--minimized"),
            StartupMode::Maximized => Some("--maximized"),
            StartupMode::Tray => Some("--tray"),
        }
    }

    pub fn from_arg(arg: &str) -> Option<Self> {
        match arg {
            "--minimized" => Some(StartupMode::Minimized),
            "--maximized" => Some(StartupMode::Maximized),
            "--tray" => Some(StartupMode::Tray),
            "--normal" => Some(StartupMode::Normal),
            _ => None,
        }
    }

    pub fn from_label(label: &str) -> Option<Self> {
        match label.trim().to_lowercase().as_str() {
            "normal" => Some(StartupMode::Normal),
            "minimized" => Some(StartupMode::Minimized),
            "maximized" => Some(StartupMode::Maximized),
            "tray" | "tray only" => Some(StartupMode::Tray),
            _ => None,
        }
    }

    pub const ALL: [StartupMode; 4] = [
        StartupMode::Normal,
        StartupMode::Minimized,
        StartupMode::Maximized,
        StartupMode::Tray,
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

/// Whether an installed entry is missing, current, or stale (different exe,
/// repo path, mode or launcher arguments than the running app would write).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryState {
    Missing,
    Current,
    Outdated,
}

impl EntryState {
    pub fn label(self) -> &'static str {
        match self {
            EntryState::Missing => "not installed",
            EntryState::Current => "up to date",
            EntryState::Outdated => "outdated - apply to update",
        }
    }

    pub fn is_installed(self) -> bool {
        !matches!(self, EntryState::Missing)
    }
}

/// What to start and where the repository lives.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AutostartSpec {
    pub app_name: String,
    pub executable: PathBuf,
    pub repo: PathBuf,
    pub mode: StartupMode,
}

impl AutostartSpec {
    pub fn new(
        app_name: impl Into<String>,
        executable: impl Into<PathBuf>,
        repo: impl Into<PathBuf>,
        mode: StartupMode,
    ) -> Self {
        Self {
            app_name: app_name.into(),
            executable: normalize_path(executable.into()),
            repo: normalize_path(repo.into()),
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

    /// File-system safe display name for the Windows shortcut.
    pub fn file_label(&self) -> String {
        self.app_name
            .trim()
            .chars()
            .map(|ch| {
                if ch.is_control()
                    || matches!(ch, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
                {
                    '-'
                } else {
                    ch
                }
            })
            .collect()
    }

    /// Arguments passed to the executable. Autostart entries include the
    /// startup mode; launchers start the app normally.
    pub fn args(&self, include_mode: bool) -> Vec<String> {
        let mut args = vec!["--repo".to_string(), self.repo.display().to_string()];
        if include_mode {
            if let Some(mode) = self.mode.arg() {
                args.push(mode.to_string());
            }
        }
        args
    }

    /// Windows command-line arguments ready for a `.lnk` shortcut.
    pub fn windows_arguments(&self, include_mode: bool) -> String {
        self.args(include_mode)
            .iter()
            .map(|arg| quote_windows_arg(arg))
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// Human-readable command line for the settings page.
    pub fn command_preview(&self) -> String {
        let exe = quote_windows_arg(&self.executable.display().to_string());
        format!("{} {}", exe, self.windows_arguments(true))
    }

    /// File that controls autostart for the given platform.
    pub fn path_for(&self, platform: Platform, home: &Path, appdata: Option<&Path>) -> PathBuf {
        let slug = self.slug();
        match platform {
            Platform::Windows => windows_appdata(home, appdata)
                .join("Microsoft")
                .join("Windows")
                .join("Start Menu")
                .join("Programs")
                .join("Startup")
                .join(format!("{}.lnk", self.file_label())),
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

    /// Old Windows entry written by earlier versions (`.cmd` script).
    pub fn legacy_path_for(
        &self,
        platform: Platform,
        home: &Path,
        appdata: Option<&Path>,
    ) -> Option<PathBuf> {
        match platform {
            Platform::Windows => Some(
                windows_appdata(home, appdata)
                    .join("Microsoft")
                    .join("Windows")
                    .join("Start Menu")
                    .join("Programs")
                    .join("Startup")
                    .join(format!("{}.cmd", self.slug())),
            ),
            Platform::Linux | Platform::MacOs => None,
        }
    }

    /// Searchable app launcher location for the given platform.
    pub fn launcher_path_for(
        &self,
        platform: Platform,
        home: &Path,
        appdata: Option<&Path>,
    ) -> PathBuf {
        let slug = self.slug();
        match platform {
            Platform::Windows => windows_appdata(home, appdata)
                .join("Microsoft")
                .join("Windows")
                .join("Start Menu")
                .join("Programs")
                .join(format!("{}.lnk", self.file_label())),
            Platform::Linux => home
                .join(".local")
                .join("share")
                .join("applications")
                .join(format!("{slug}.desktop")),
            Platform::MacOs => home
                .join("Applications")
                .join(format!("{}.app", self.app_name)),
        }
    }

    /// Linux icon location installed next to the `.desktop` entry.
    pub fn icon_path_for(&self, home: &Path) -> PathBuf {
        home.join(".local")
            .join("share")
            .join("icons")
            .join("hicolor")
            .join("256x256")
            .join("apps")
            .join(format!("{}.png", self.slug()))
    }

    /// Autostart entry content for Linux and macOS. On Windows the entry is a
    /// binary `.lnk` shortcut; the returned string is the command line preview.
    pub fn render(&self, platform: Platform) -> String {
        match platform {
            Platform::Windows => {
                format!(
                    "{} {}",
                    quote_windows_arg(&self.executable.display().to_string()),
                    self.windows_arguments(true)
                )
            }
            Platform::Linux => self.linux_desktop_entry(true, None),
            Platform::MacOs => self.macos_autostart_plist(),
        }
    }

    /// Launcher content for the given platform. On Windows it returns the
    /// shortcut arguments; on Linux the `.desktop` entry; on macOS the
    /// bundle's launcher script.
    pub fn launcher_render(&self, platform: Platform, home: &Path) -> String {
        match platform {
            Platform::Windows => self.windows_arguments(false),
            Platform::Linux => {
                let icon = self.icon_path_for(home);
                self.linux_desktop_entry(false, Some(&icon))
            }
            Platform::MacOs => self.macos_app_launcher(),
        }
    }

    /// macOS `Info.plist` for the generated `.app` bundle.
    pub fn macos_info_plist(&self) -> String {
        let name = xml_escape(&self.app_name);
        let slug = self.slug();
        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
             <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \
             \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
             <plist version=\"1.0\">\n\
             <dict>\n\
             \t<key>CFBundleName</key><string>{name}</string>\n\
             \t<key>CFBundleDisplayName</key><string>{name}</string>\n\
             \t<key>CFBundleIdentifier</key><string>com.{slug}.app</string>\n\
             \t<key>CFBundleExecutable</key><string>{slug}</string>\n\
             \t<key>CFBundlePackageType</key><string>APPL</string>\n\
             \t<key>CFBundleVersion</key><string>0.1.0</string>\n\
             \t<key>CFBundleShortVersionString</key><string>0.1.0</string>\n\
             \t<key>LSMinimumSystemVersion</key><string>11.0</string>\n\
             \t<key>NSHighResolutionCapable</key><true/>\n\
             </dict>\n\
             </plist>\n"
        )
    }

    fn linux_desktop_entry(&self, autostart: bool, icon: Option<&Path>) -> String {
        let name = desktop_value(&self.app_name);
        let exec = self.linux_exec(true);
        let repo = desktop_value(&self.repo.display().to_string());
        let mut text = String::from("[Desktop Entry]\n");
        text.push_str("Type=Application\n");
        text.push_str("Version=1.0\n");
        text.push_str(&format!("Name={name}\n"));
        if autostart {
            text.push_str(&format!("Comment={name} autostart (managed by the app)\n"));
            text.push_str(&format!("Exec={exec}\n"));
            text.push_str(&format!("Path={repo}\n"));
            text.push_str("Terminal=false\n");
            text.push_str("X-GNOME-Autostart-enabled=true\n");
        } else {
            text.push_str("Comment=Local portfolio dashboard and configuration\n");
            text.push_str(&format!("Exec={exec}\n"));
            text.push_str(&format!("Path={repo}\n"));
            if let Some(icon) = icon {
                text.push_str(&format!("Icon={}\n", icon.display()));
            }
            text.push_str("Terminal=false\n");
            text.push_str("Categories=Office;Finance;\n");
            text.push_str("StartupNotify=true\n");
        }
        text
    }

    fn linux_exec(&self, include_mode: bool) -> String {
        let mut parts = vec![quote_desktop_arg(&self.executable.display().to_string())];
        parts.extend(
            self.args(include_mode)
                .iter()
                .map(|arg| quote_desktop_arg(arg)),
        );
        parts.join(" ")
    }

    fn macos_autostart_plist(&self) -> String {
        let mut arguments = format!(
            "<string>{}</string>",
            xml_escape(&self.executable.display().to_string())
        );
        for arg in self.args(true) {
            arguments.push_str(&format!("<string>{}</string>", xml_escape(&arg)));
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
             \t<key>WorkingDirectory</key><string>{repo}</string>\n\
             \t<key>RunAtLoad</key><true/>\n\
             </dict>\n\
             </plist>\n",
            slug = self.slug(),
            repo = xml_escape(&self.repo.display().to_string()),
        )
    }

    fn macos_app_launcher(&self) -> String {
        let args = self
            .args(false)
            .iter()
            .map(|arg| shell_quote(arg))
            .collect::<Vec<_>>()
            .join(" ");
        format!(
            "#!/bin/sh\nexec {} {} $@\n",
            shell_quote(&self.executable.display().to_string()),
            args
        )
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

    fn legacy_location(&self) -> Option<PathBuf> {
        let platform = Platform::current();
        self.legacy_path_for(platform, &Self::home_dir(), Self::appdata_dir().as_deref())
    }

    pub fn location(&self) -> PathBuf {
        self.path_for(
            Platform::current(),
            &Self::home_dir(),
            Self::appdata_dir().as_deref(),
        )
    }

    pub fn launcher_location(&self) -> PathBuf {
        self.launcher_path_for(
            Platform::current(),
            &Self::home_dir(),
            Self::appdata_dir().as_deref(),
        )
    }

    pub fn is_enabled(&self) -> bool {
        self.location().is_file()
            || self
                .legacy_location()
                .map(|path| path.is_file())
                .unwrap_or(false)
    }

    /// Startup mode stored in the installed autostart entry, if readable.
    /// Used by `console-cli autostart status` so users do not have to repeat
    /// `--mode` just to inspect an existing entry.
    pub fn installed_mode(&self) -> Option<StartupMode> {
        let platform = Platform::current();
        let text = match platform {
            Platform::Windows => {
                let path = if self.location().is_file() {
                    self.location()
                } else {
                    self.legacy_location()?
                };
                let (_, args) = inspect_windows_shortcut(&path).ok()?;
                args
            }
            _ => fs::read_to_string(self.location()).ok()?,
        };
        Some(mode_from_text(&text))
    }

    /// Inspect the autostart entry: missing, current, or outdated (including
    /// an old Windows `.cmd` entry from earlier versions).
    pub fn state(&self) -> EntryState {
        let platform = Platform::current();
        match platform {
            Platform::Windows => {
                let path = self.location();
                if path.is_file() {
                    let expected_args = self.windows_arguments(true);
                    return match inspect_windows_shortcut(&path) {
                        Ok((target, args))
                            if same_windows_path(
                                &target,
                                &self.executable.display().to_string(),
                            ) && args.trim() == expected_args.trim() =>
                        {
                            EntryState::Current
                        }
                        _ => EntryState::Outdated,
                    };
                }
                if self
                    .legacy_location()
                    .map(|path| path.is_file())
                    .unwrap_or(false)
                {
                    EntryState::Outdated
                } else {
                    EntryState::Missing
                }
            }
            Platform::Linux | Platform::MacOs => {
                compare_entry(&self.location(), &self.render(platform))
            }
        }
    }

    /// Inspect the searchable app launcher.
    pub fn launcher_state(&self) -> EntryState {
        let platform = Platform::current();
        let path = self.launcher_location();
        match platform {
            Platform::Windows => {
                if !path.is_file() {
                    return EntryState::Missing;
                }
                let expected_args = self.windows_arguments(false);
                match inspect_windows_shortcut(&path) {
                    Ok((target, args))
                        if same_windows_path(&target, &self.executable.display().to_string())
                            && args.trim() == expected_args.trim() =>
                    {
                        EntryState::Current
                    }
                    _ => EntryState::Outdated,
                }
            }
            Platform::Linux => {
                let icon = self.icon_path_for(&Self::home_dir());
                let expected = self.linux_desktop_entry(false, Some(&icon));
                compare_entry(&path, &expected)
            }
            Platform::MacOs => {
                if !path.is_dir() {
                    return EntryState::Missing;
                }
                let slug = self.slug();
                let wrapper = path.join("Contents").join("MacOS").join(&slug);
                let plist = path.join("Contents").join("Info.plist");
                let wrapper_ok = fs::read_to_string(&wrapper)
                    .map(|text| text == self.macos_app_launcher())
                    .unwrap_or(false);
                let plist_ok = fs::read_to_string(&plist)
                    .map(|text| text == self.macos_info_plist())
                    .unwrap_or(false);
                if wrapper_ok && plist_ok {
                    EntryState::Current
                } else {
                    EntryState::Outdated
                }
            }
        }
    }

    /// Write the autostart entry. Returns the file that was written.
    pub fn enable(&self) -> Result<PathBuf, String> {
        let platform = Platform::current();
        let path = self.location();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .map_err(|exc| format!("cannot create {}: {exc}", parent.display()))?;
        }
        match platform {
            Platform::Windows => {
                let shortcut = WindowsShortcut {
                    target: self.executable.clone(),
                    arguments: self.windows_arguments(true),
                    working_dir: self.repo.clone(),
                    description: format!("{} autostart", self.app_name),
                };
                create_windows_shortcut(&path, &shortcut)?;
                // Remove the legacy .cmd entry so Windows does not show two
                // startup entries / start the app twice.
                if let Some(legacy) = self.legacy_location() {
                    let _ = fs::remove_file(legacy);
                }
            }
            Platform::Linux | Platform::MacOs => {
                fs::write(&path, self.render(platform))
                    .map_err(|exc| format!("cannot write {}: {exc}", path.display()))?;
            }
        }
        Ok(path)
    }

    /// Remove the autostart entry (and any legacy Windows `.cmd` entry).
    pub fn disable(&self) -> Result<bool, String> {
        let mut removed = false;
        let path = self.location();
        if path.exists() || path.is_symlink() {
            fs::remove_file(&path)
                .map_err(|exc| format!("cannot remove {}: {exc}", path.display()))?;
            removed = true;
        }
        if let Some(legacy) = self.legacy_location() {
            if legacy.is_file() {
                fs::remove_file(&legacy)
                    .map_err(|exc| format!("cannot remove {}: {exc}", legacy.display()))?;
                removed = true;
            }
        }
        Ok(removed)
    }

    /// Install the searchable application launcher (Start Menu shortcut,
    /// XDG desktop entry or macOS .app bundle).
    pub fn install_launcher(&self) -> Result<PathBuf, String> {
        let platform = Platform::current();
        let home = Self::home_dir();
        let path = self.launcher_location();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .map_err(|exc| format!("cannot create {}: {exc}", parent.display()))?;
        }
        match platform {
            Platform::Windows => {
                let shortcut = WindowsShortcut {
                    target: self.executable.clone(),
                    arguments: self.windows_arguments(false),
                    working_dir: self.repo.clone(),
                    description: format!("{} - local portfolio dashboard", self.app_name),
                };
                create_windows_shortcut(&path, &shortcut)?;
            }
            Platform::Linux => {
                let icon = self.icon_path_for(&home);
                if let Some(parent) = icon.parent() {
                    fs::create_dir_all(parent)
                        .map_err(|exc| format!("cannot create {}: {exc}", parent.display()))?;
                }
                fs::write(&icon, ICON_PNG)
                    .map_err(|exc| format!("cannot write {}: {exc}", icon.display()))?;
                fs::write(&path, self.launcher_render(Platform::Linux, &home))
                    .map_err(|exc| format!("cannot write {}: {exc}", path.display()))?;
            }
            Platform::MacOs => {
                let slug = self.slug();
                let contents = path.join("Contents");
                let macos = contents.join("MacOS");
                fs::create_dir_all(&macos)
                    .map_err(|exc| format!("cannot create {}: {exc}", macos.display()))?;
                fs::write(contents.join("Info.plist"), self.macos_info_plist())
                    .map_err(|exc| format!("cannot write Info.plist: {exc}"))?;
                let wrapper = macos.join(&slug);
                fs::write(&wrapper, self.macos_app_launcher())
                    .map_err(|exc| format!("cannot write {}: {exc}", wrapper.display()))?;
                set_executable(&wrapper)?;
            }
        }
        Ok(path)
    }

    /// Remove the searchable application launcher.
    pub fn remove_launcher(&self) -> Result<bool, String> {
        let platform = Platform::current();
        let path = self.launcher_location();
        let home = Self::home_dir();
        if !path.exists() && !path.is_symlink() {
            return Ok(false);
        }
        match platform {
            Platform::Windows => fs::remove_file(&path)
                .map_err(|exc| format!("cannot remove {}: {exc}", path.display()))?,
            Platform::Linux => {
                fs::remove_file(&path)
                    .map_err(|exc| format!("cannot remove {}: {exc}", path.display()))?;
                let icon = self.icon_path_for(&home);
                if icon.is_file() {
                    let _ = fs::remove_file(icon);
                }
            }
            Platform::MacOs => fs::remove_dir_all(&path)
                .map_err(|exc| format!("cannot remove {}: {exc}", path.display()))?,
        }
        Ok(true)
    }
}

/// Strip the `\\?\` verbatim prefix that `canonicalize()` adds on Windows,
/// so shortcuts, desktop entries and the UI contain ordinary drive/UNC paths.
pub fn normalize_path(path: PathBuf) -> PathBuf {
    let text = path.to_string_lossy();
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        return PathBuf::from(format!(r"\\{rest}"));
    }
    if let Some(rest) = text.strip_prefix(r"\\?\") {
        return PathBuf::from(rest);
    }
    path
}

fn mode_from_text(text: &str) -> StartupMode {
    let has = |flag: &str| text.split_whitespace().any(|part| part == flag);
    if has("--minimized") {
        StartupMode::Minimized
    } else if has("--maximized") {
        StartupMode::Maximized
    } else if has("--tray") {
        StartupMode::Tray
    } else {
        StartupMode::Normal
    }
}

fn windows_appdata(home: &Path, appdata: Option<&Path>) -> PathBuf {
    appdata
        .map(Path::to_path_buf)
        .unwrap_or_else(|| home.join("AppData").join("Roaming"))
}

fn compare_entry(path: &Path, expected: &str) -> EntryState {
    match fs::read_to_string(path) {
        Ok(text) if text == expected => EntryState::Current,
        Ok(_) => EntryState::Outdated,
        Err(_) => EntryState::Missing,
    }
}

/// Quote one argument using the MSVC/CommandLineToArgvW rules.
fn quote_windows_arg(arg: &str) -> String {
    if !arg.is_empty() && !arg.chars().any(|c| c == ' ' || c == '\t' || c == '"') {
        return arg.to_string();
    }
    let mut out = String::from("\"");
    let mut backslashes = 0usize;
    for ch in arg.chars() {
        match ch {
            '\\' => backslashes += 1,
            '"' => {
                out.push_str(&"\\".repeat(backslashes * 2 + 1));
                out.push('"');
                backslashes = 0;
            }
            _ => {
                if backslashes > 0 {
                    out.push_str(&"\\".repeat(backslashes));
                    backslashes = 0;
                }
                out.push(ch);
            }
        }
    }
    if backslashes > 0 {
        out.push_str(&"\\".repeat(backslashes * 2));
    }
    out.push('"');
    out
}

/// Escape a Desktop Entry value used as a key (Name, Comment, Path).
fn desktop_value(text: &str) -> String {
    text.replace('\\', "\\\\")
        .replace('\n', "\\n")
        .replace('\r', "")
        .replace('\t', "\\t")
}

/// Freedesktop Exec argument quoting: quote only when the argument has
/// whitespace or characters with special meaning in a desktop entry.
fn quote_desktop_arg(arg: &str) -> String {
    let escaped = arg
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('`', "\\`")
        .replace('$', "\\$")
        .replace('%', "%%");
    let needs_quotes = arg.is_empty()
        || arg.chars().any(|ch| {
            ch.is_whitespace()
                || matches!(
                    ch,
                    '"' | '\''
                        | '\\'
                        | '`'
                        | '$'
                        | '%'
                        | ';'
                        | '&'
                        | '|'
                        | '<'
                        | '>'
                        | '('
                        | ')'
                        | '*'
                        | '?'
                        | '#'
                        | '~'
                )
        });
    if needs_quotes || escaped != arg {
        format!("\"{escaped}\"")
    } else {
        arg.to_string()
    }
}
fn shell_quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\\''"))
}

fn xml_escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct WindowsShortcut {
    target: PathBuf,
    arguments: String,
    working_dir: PathBuf,
    description: String,
}

fn ps_quote(text: &str) -> String {
    text.replace('\'', "''")
}

fn run_powershell(script: &str) -> Result<String, String> {
    let mut last_error = None;
    for executable in ["powershell.exe", "powershell", "pwsh"] {
        let mut command = Command::new(executable);
        command.args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            script,
        ]);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        match command.output() {
            Ok(output) if output.status.success() => {
                return Ok(String::from_utf8_lossy(&output.stdout).into_owned());
            }
            Ok(output) => {
                last_error = Some(format!(
                    "PowerShell failed: {}",
                    String::from_utf8_lossy(&output.stderr).trim()
                ));
            }
            Err(exc) => last_error = Some(exc.to_string()),
        }
    }
    Err(last_error.unwrap_or_else(|| "PowerShell not found".into()))
}

fn create_windows_shortcut(path: &Path, shortcut: &WindowsShortcut) -> Result<(), String> {
    let script = format!(
        "$ErrorActionPreference='Stop'; \
         $shell=New-Object -ComObject WScript.Shell; \
         $s=$shell.CreateShortcut('{path}'); \
         $s.TargetPath='{target}'; \
         $s.Arguments='{arguments}'; \
         $s.WorkingDirectory='{workdir}'; \
         $s.Description='{description}'; \
         $s.IconLocation='{icon},0'; \
         $s.Save()",
        path = ps_quote(&path.display().to_string()),
        target = ps_quote(&shortcut.target.display().to_string()),
        arguments = ps_quote(&shortcut.arguments),
        workdir = ps_quote(&shortcut.working_dir.display().to_string()),
        description = ps_quote(&shortcut.description),
        icon = ps_quote(&shortcut.target.display().to_string()),
    );
    run_powershell(&script).map(|_| ())
}

fn inspect_windows_shortcut(path: &Path) -> Result<(String, String), String> {
    let script = format!(
        "[Console]::OutputEncoding=[System.Text.Encoding]::UTF8; \
         $s=(New-Object -ComObject WScript.Shell).CreateShortcut('{}'); \
         [Console]::Out.WriteLine($s.TargetPath); \
         [Console]::Out.WriteLine($s.Arguments)",
        ps_quote(&path.display().to_string())
    );
    let output = run_powershell(&script)?;
    let mut lines = output.lines();
    let target = lines.next().unwrap_or("").trim().to_string();
    let arguments = lines.next().unwrap_or("").trim().to_string();
    if target.is_empty() {
        return Err("shortcut has no target".into());
    }
    Ok((target, arguments))
}

fn same_windows_path(actual: &str, expected: &str) -> bool {
    fn normalize(path: &str) -> String {
        path.trim()
            .trim_start_matches(r"\\?\")
            .replace('/', "\\")
            .trim_end_matches('\\')
            .to_lowercase()
    }
    normalize(actual) == normalize(expected)
}

fn set_executable(path: &Path) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = fs::metadata(path)
            .map_err(|exc| format!("cannot stat {}: {exc}", path.display()))?
            .permissions();
        perms.set_mode(0o755);
        fs::set_permissions(path, perms)
            .map_err(|exc| format!("cannot chmod {}: {exc}", path.display()))?;
    }
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(mode: StartupMode) -> AutostartSpec {
        AutostartSpec::new(
            "Portfolio Console",
            PathBuf::from(r"C:\Tools\Portfolio Console\console-app.exe"),
            PathBuf::from(r"C:\Tools\PortfolioAI"),
            mode,
        )
    }

    #[test]
    fn slug_is_file_safe() {
        assert_eq!(spec(StartupMode::Normal).slug(), "portfolio-console");
    }

    #[test]
    fn windows_paths_use_lnk_for_startup_and_start_menu() {
        let home = Path::new("C:/Users/me");
        let appdata = Some(Path::new("C:/Users/me/AppData/Roaming"));
        let s = spec(StartupMode::Normal);
        assert_eq!(
            s.path_for(Platform::Windows, home, appdata),
            PathBuf::from(
                "C:/Users/me/AppData/Roaming/Microsoft/Windows/Start Menu/Programs/Startup/Portfolio Console.lnk"
            )
        );
        assert_eq!(
            s.legacy_path_for(Platform::Windows, home, appdata),
            Some(PathBuf::from(
                "C:/Users/me/AppData/Roaming/Microsoft/Windows/Start Menu/Programs/Startup/portfolio-console.cmd"
            ))
        );
        assert_eq!(
            s.launcher_path_for(Platform::Windows, home, appdata),
            PathBuf::from(
                "C:/Users/me/AppData/Roaming/Microsoft/Windows/Start Menu/Programs/Portfolio Console.lnk"
            )
        );
    }

    #[test]
    fn linux_paths_are_xdg_entries() {
        let home = Path::new("/home/me");
        let s = spec(StartupMode::Normal);
        assert_eq!(
            s.path_for(Platform::Linux, home, None),
            PathBuf::from("/home/me/.config/autostart/portfolio-console.desktop")
        );
        assert_eq!(
            s.launcher_path_for(Platform::Linux, home, None),
            PathBuf::from("/home/me/.local/share/applications/portfolio-console.desktop")
        );
        assert_eq!(
            s.icon_path_for(home),
            PathBuf::from("/home/me/.local/share/icons/hicolor/256x256/apps/portfolio-console.png")
        );
        assert_eq!(s.legacy_path_for(Platform::Linux, home, None), None);
    }

    #[test]
    fn macos_paths_are_launch_agent_and_app_bundle() {
        let home = Path::new("/Users/me");
        let s = spec(StartupMode::Normal);
        assert_eq!(
            s.path_for(Platform::MacOs, home, None),
            PathBuf::from("/Users/me/Library/LaunchAgents/com.portfolio-console.app.plist")
        );
        assert_eq!(
            s.launcher_path_for(Platform::MacOs, home, None),
            PathBuf::from("/Users/me/Applications/Portfolio Console.app")
        );
    }

    #[test]
    fn arguments_include_repo_and_mode_only_for_autostart() {
        let s = spec(StartupMode::Minimized);
        assert_eq!(
            s.args(true),
            vec![
                "--repo".to_string(),
                r"C:\Tools\PortfolioAI".to_string(),
                "--minimized".to_string()
            ]
        );
        assert_eq!(
            s.args(false),
            vec!["--repo".to_string(), r"C:\Tools\PortfolioAI".to_string()]
        );
        assert_eq!(
            s.windows_arguments(true),
            r#"--repo C:\Tools\PortfolioAI --minimized"#
        );
        assert!(!s.windows_arguments(false).contains("--minimized"));
    }

    #[test]
    fn windows_quoting_handles_spaces_and_trailing_backslash() {
        assert_eq!(quote_windows_arg("simple"), "simple");
        assert_eq!(quote_windows_arg("two words"), "\"two words\"");
        assert_eq!(
            quote_windows_arg(r"C:\Program Files\PortfolioAI"),
            r#""C:\Program Files\PortfolioAI""#
        );
        assert_eq!(
            quote_windows_arg(r"C:\dir with space\"),
            r#""C:\dir with space\\""#
        );
        assert_eq!(
            quote_windows_arg(r#"--repo "C:\x""#),
            r#""--repo \"C:\x\"""#
        );
    }

    #[test]
    fn windows_entry_preview_contains_repo_and_mode() {
        let text = spec(StartupMode::Minimized).render(Platform::Windows);
        assert!(text.contains(r#""C:\Tools\Portfolio Console\console-app.exe""#));
        assert!(text.contains(r#"--repo C:\Tools\PortfolioAI"#));
        assert!(text.contains("--minimized"));
        let normal = spec(StartupMode::Normal).render(Platform::Windows);
        assert!(!normal.contains("--minimized"));
    }

    #[test]
    fn linux_autostart_entry_has_repo_and_mode() {
        let text = spec(StartupMode::Maximized).render(Platform::Linux);
        assert!(text.starts_with("[Desktop Entry]\n"));
        assert!(text.contains("Type=Application\n"));
        assert!(text.contains("Name=Portfolio Console\n"));
        assert!(text.contains("Exec=\"C:\\\\Tools\\\\Portfolio Console\\\\console-app.exe\""));
        assert!(text.contains("--repo \"C:\\\\Tools\\\\PortfolioAI\""));
        assert!(text.contains("--maximized"));
        assert!(text.contains("Path=C:\\\\Tools\\\\PortfolioAI\n"));
        assert!(text.contains("X-GNOME-Autostart-enabled=true"));
        assert!(!text.contains("Icon="));
    }

    #[test]
    fn linux_launcher_entry_is_searchable_with_icon() {
        let home = Path::new("/home/me");
        let s = spec(StartupMode::Normal);
        let text = s.launcher_render(Platform::Linux, home);
        assert!(text.contains("Type=Application\n"));
        assert!(text.contains("Name=Portfolio Console\n"));
        assert!(text.contains("Categories=Office;Finance;\n"));
        assert!(text.contains("Terminal=false\n"));
        assert!(text.contains(&format!("Icon={}\n", s.icon_path_for(home).display())));
        assert!(text.contains("Exec=\"C:\\\\Tools\\\\Portfolio Console\\\\console-app.exe\""));
        assert!(text.contains("--repo \"C:\\\\Tools\\\\PortfolioAI\""));
        assert!(!text.contains("--minimized"));
        assert!(!text.contains("X-GNOME-Autostart-enabled"));
    }

    #[test]
    fn macos_plist_has_repo_mode_and_escaped_xml() {
        let s = AutostartSpec::new(
            "Portfolio Console",
            PathBuf::from("/Applications/A&B/app"),
            PathBuf::from("/Users/me/Invest & Co"),
            StartupMode::Minimized,
        );
        let text = s.render(Platform::MacOs);
        assert!(text.starts_with("<?xml version=\"1.0\""));
        assert!(text.contains("<key>RunAtLoad</key><true/>"));
        assert!(text.contains("<string>/Applications/A&amp;B/app</string>"));
        assert!(text.contains("<string>--repo</string>"));
        assert!(text.contains("<string>/Users/me/Invest &amp; Co</string>"));
        assert!(text.contains("<string>--minimized</string>"));
        assert!(text.contains("<key>WorkingDirectory</key>"));
        assert!(text.trim_end().ends_with("</plist>"));
    }

    #[test]
    fn macos_launcher_is_an_app_bundle_script_and_plist() {
        let s = AutostartSpec::new(
            "Portfolio Console",
            PathBuf::from("/Applications/Portfolio Console.app/Contents/MacOS/portfolio-console"),
            PathBuf::from("/Users/me/My Repo"),
            StartupMode::Normal,
        );
        let script = s.launcher_render(Platform::MacOs, Path::new("/Users/me"));
        assert!(script.starts_with("#!/bin/sh\n"));
        assert!(script.contains(
            "exec '/Applications/Portfolio Console.app/Contents/MacOS/portfolio-console'"
        ));
        assert!(script.contains("'--repo' '/Users/me/My Repo'"));
        assert!(script.contains("$@"));
        let plist = s.macos_info_plist();
        assert!(plist.contains("<key>CFBundleName</key><string>Portfolio Console</string>"));
        assert!(plist.contains("<key>CFBundleExecutable</key><string>portfolio-console</string>"));
        assert!(plist.contains("<key>CFBundlePackageType</key><string>APPL</string>"));
    }

    #[test]
    fn installed_mode_is_read_from_entry_text() {
        assert_eq!(
            mode_from_text("--repo C:\\repo --minimized"),
            StartupMode::Minimized
        );
        assert_eq!(
            mode_from_text("--repo C:\\repo --maximized"),
            StartupMode::Maximized
        );
        assert_eq!(mode_from_text("--repo C:\\repo"), StartupMode::Normal);
        assert_eq!(mode_from_text("--repo C:\\repo --tray"), StartupMode::Tray);
    }

    #[test]
    fn tray_startup_mode_renders_in_autostart_entries() {
        let s = spec(StartupMode::Tray);
        assert_eq!(s.args(true).last().map(String::as_str), Some("--tray"));
        assert!(s.render(Platform::Linux).contains("--tray"));
        assert!(s
            .render(Platform::MacOs)
            .contains("<string>--tray</string>"));
        assert!(s.windows_arguments(true).contains("--tray"));
        assert_eq!(
            StartupMode::from_label("tray only"),
            Some(StartupMode::Tray)
        );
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
    fn entry_state_detects_missing_current_and_outdated_files() {
        let dir = std::env::temp_dir().join(format!("autostart-state-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("entry.desktop");
        assert_eq!(compare_entry(&path, "wanted"), EntryState::Missing);
        fs::write(&path, "wanted").unwrap();
        assert_eq!(compare_entry(&path, "wanted"), EntryState::Current);
        fs::write(&path, "stale").unwrap();
        assert_eq!(compare_entry(&path, "wanted"), EntryState::Outdated);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn verbatim_windows_prefix_is_removed_from_saved_paths() {
        let s = AutostartSpec::new(
            "Portfolio Console",
            PathBuf::from(r"\\?\C:\Tools\Portfolio Console\console-app.exe"),
            PathBuf::from(r"\\?\C:\Tools\PortfolioAI"),
            StartupMode::Normal,
        );
        assert_eq!(
            s.executable,
            PathBuf::from(r"C:\Tools\Portfolio Console\console-app.exe")
        );
        assert_eq!(s.repo, PathBuf::from(r"C:\Tools\PortfolioAI"));
        assert!(!s.windows_arguments(false).contains(r"\\?\"));
    }

    #[test]
    fn windows_path_comparison_is_case_and_separator_insensitive() {
        assert!(same_windows_path(
            r#"\\?\C:\Tools\Portfolio Console\console-app.exe"#,
            r"c:/tools/portfolio console/console-app.exe"
        ));
        assert!(!same_windows_path(
            r"C:\Tools\other.exe",
            r"C:\Tools\console-app.exe"
        ));
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn windows_lnk_roundtrips_through_the_shell() {
        let dir =
            std::env::temp_dir().join(format!("portfolio-console-lnk-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let link = dir.join("Portfolio Console.lnk");
        let shortcut = WindowsShortcut {
            target: PathBuf::from(r"C:\Tools\Portfolio Console\console-app.exe"),
            arguments: r#"--repo "C:\Tools\My Repo" --minimized"#.into(),
            working_dir: PathBuf::from(r"C:\Tools\My Repo"),
            description: "Portfolio Console autostart".into(),
        };
        create_windows_shortcut(&link, &shortcut).unwrap();
        assert!(link.is_file());
        let (target, arguments) = inspect_windows_shortcut(&link).unwrap();
        assert!(same_windows_path(
            &target,
            &shortcut.target.display().to_string()
        ));
        assert_eq!(arguments, shortcut.arguments);
        let _ = fs::remove_dir_all(&dir);
    }
}
