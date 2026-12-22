//! Python launcher and watchdog process helpers.
//!
//! The console does not reimplement the watchdog: it runs the same Python CLI
//! (`scripts/watchdog.py start|stop|status`) the user runs by hand.

use std::path::{Path, PathBuf};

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

/// A Python interpreter invocation, e.g. `py -3.12` or `python3`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Launcher {
    pub program: String,
    pub args: Vec<String>,
}

impl Launcher {
    pub fn new(program: impl Into<String>, args: Vec<String>) -> Self {
        Self {
            program: program.into(),
            args,
        }
    }

    pub fn default_for(platform: Platform) -> Self {
        match platform {
            Platform::Windows => Launcher::new("py", vec!["-3.12".to_string()]),
            Platform::Linux | Platform::MacOs => Launcher::new("python3", Vec::new()),
        }
    }

    /// Parse a user-supplied string like `py -3.12` or `/usr/bin/python3`.
    pub fn parse(text: &str) -> Self {
        let mut parts = text.split_whitespace();
        let program = parts.next().unwrap_or("python3").to_string();
        Launcher::new(program, parts.map(str::to_string).collect())
    }

    pub fn display(&self) -> String {
        std::iter::once(self.program.clone())
            .chain(self.args.iter().cloned())
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// Command that runs `script` with `args` (e.g. `secrets_cli.py status`).
    pub fn script_command<S: AsRef<str>>(&self, script: &Path, args: &[S]) -> Vec<String> {
        let mut command = vec![self.program.clone()];
        command.extend(self.args.iter().cloned());
        command.push(script.display().to_string());
        command.extend(args.iter().map(|arg| arg.as_ref().to_string()));
        command
    }

    /// Command that runs `script` with `action` (`start`, `stop`, `status`).
    pub fn watchdog_command(&self, script: &Path, action: &str) -> Vec<String> {
        self.script_command(script, &[action])
    }
}

/// PID from a watchdog pid file, if it parses.
pub fn read_pid(path: &Path) -> Option<u32> {
    std::fs::read_to_string(path).ok()?.trim().parse().ok()
}

/// Last `max_lines` lines of a string (used for the watchdog log).
pub fn tail_lines(text: &str, max_lines: usize) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let start = lines.len().saturating_sub(max_lines);
    lines[start..].join("\n")
}

/// Resolve the executable of this running app.
pub fn current_exe() -> PathBuf {
    std::env::current_exe().unwrap_or_else(|_| PathBuf::from("portfolio-console"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_launchers() {
        assert_eq!(
            Launcher::default_for(Platform::Windows).display(),
            "py -3.12"
        );
        assert_eq!(Launcher::default_for(Platform::Linux).display(), "python3");
        assert_eq!(Launcher::default_for(Platform::MacOs).display(), "python3");
    }

    #[test]
    fn parse_user_launcher() {
        let launcher = Launcher::parse("py -3.12");
        assert_eq!(launcher.program, "py");
        assert_eq!(launcher.args, vec!["-3.12"]);
        assert_eq!(Launcher::parse("").program, "python3");
    }

    #[test]
    fn watchdog_command_shape() {
        let command = Launcher::default_for(Platform::Windows)
            .watchdog_command(Path::new("scripts/watchdog.py"), "start");
        assert_eq!(command, vec!["py", "-3.12", "scripts/watchdog.py", "start"]);
    }

    #[test]
    fn script_command_shape_with_extra_args() {
        let launcher = Launcher::default_for(Platform::Linux);
        let command = launcher.script_command(
            Path::new("scripts/backfill_prices.py"),
            &["--start", "2026-12-01"],
        );
        assert_eq!(
            command,
            vec![
                "python3",
                "scripts/backfill_prices.py",
                "--start",
                "2026-12-01"
            ]
        );
        let owned = vec!["--symbols".to_string(), "AAPL".to_string()];
        let command = launcher.script_command(Path::new("scripts/backfill_prices.py"), &owned);
        assert_eq!(
            command,
            vec!["python3", "scripts/backfill_prices.py", "--symbols", "AAPL"]
        );
    }

    #[test]
    fn pid_file_parsing() {
        let dir = std::env::temp_dir().join(format!("pid-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("watchdog.pid");
        std::fs::write(&path, " 12345\n").unwrap();
        assert_eq!(read_pid(&path), Some(12345));
        std::fs::write(&path, "not-a-pid").unwrap();
        assert_eq!(read_pid(&path), None);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn tail_lines_keeps_end() {
        let text = "a\nb\nc\nd";
        assert_eq!(tail_lines(text, 2), "c\nd");
        assert_eq!(tail_lines(text, 10), text);
        assert_eq!(tail_lines("", 3), "");
    }
}
