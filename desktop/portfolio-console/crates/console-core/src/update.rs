//! Updates from GitHub releases.
//!
//! A release is one archive per platform with the whole app folder (the Python
//! assistant plus this console). Updating copies the new program files over the
//! installed ones. Settings, keys, reports and history are not part of a
//! release, so they are never touched.
//!
//! Security: HTTPS only, fixed repository, the archive must match the SHA-256
//! file of the same release and may not contain absolute paths, `..` or links.
//! The checksum protects against damaged downloads; it is hosted next to the
//! archive, so it does not protect against a compromised GitHub account.

use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::Value;
use sha2::{Digest, Sha256};

pub const REPOSITORY: &str = "DracieVajko/Trading212-AI-Assistant";
/// Written into release archives; its presence marks an updatable install.
pub const MARKER: &str = "RELEASE_VERSION";
const MAX_BYTES: u64 = 300 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub version: String,
    pub notes: String,
    pub page: String,
    pub archive_url: String,
    pub checksum_url: String,
}

/// How this copy was installed, which decides how it can be updated.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InstallKind {
    /// Unpacked from a GitHub release.
    Release,
    /// A git checkout: updated with a fast-forward pull.
    Git,
    /// Something else (for example a downloaded source ZIP).
    Other,
}

pub fn install_kind(root: &Path) -> InstallKind {
    if root.join(".git").exists() {
        InstallKind::Git
    } else if root.join(MARKER).is_file() {
        InstallKind::Release
    } else {
        InstallKind::Other
    }
}

pub fn releases_page() -> String {
    format!("https://github.com/{REPOSITORY}/releases")
}

pub fn asset_name() -> String {
    let os = if cfg!(target_os = "windows") {
        "windows"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else {
        "linux"
    };
    let ext = if cfg!(target_os = "windows") {
        "zip"
    } else {
        "tar.gz"
    };
    format!("portfolio-ai-{os}-{}.{ext}", std::env::consts::ARCH)
}

fn numbers(version: &str) -> Vec<u64> {
    version
        .trim()
        .trim_start_matches('v')
        .split(['.', '-', '+'])
        .map_while(|part| part.parse().ok())
        .collect()
}

pub fn is_newer(candidate: &str, current: &str) -> bool {
    let (mut a, mut b) = (numbers(candidate), numbers(current));
    let len = a.len().max(b.len());
    a.resize(len, 0);
    b.resize(len, 0);
    a > b
}

/// Read GitHub's "latest release" answer for this platform.
pub fn parse_release(value: &Value, asset: &str) -> Result<Release, String> {
    let text = |key: &str| value.get(key).and_then(Value::as_str).unwrap_or("");
    let tag = text("tag_name");
    if tag.is_empty() {
        return Err(match text("message") {
            "Not Found" => "No release has been published yet.".to_string(),
            "" => "GitHub returned an unexpected answer.".to_string(),
            message => format!("GitHub: {message}"),
        });
    }
    let prefix = format!("https://github.com/{REPOSITORY}/releases/download/");
    let find = |name: &str| {
        value
            .get("assets")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter(|item| item.get("name").and_then(Value::as_str) == Some(name))
            .filter_map(|item| item.get("browser_download_url").and_then(Value::as_str))
            .find(|url| url.starts_with(&prefix))
            .unwrap_or("")
            .to_string()
    };
    Ok(Release {
        version: tag.trim_start_matches('v').to_string(),
        notes: text("body").to_string(),
        page: format!("{}/tag/{tag}", releases_page()),
        archive_url: find(asset),
        checksum_url: find(&format!("{asset}.sha256")),
    })
}

fn quiet(program: &str) -> Command {
    #[allow(unused_mut)]
    let mut command = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    command.stdin(Stdio::null());
    command
}

/// curl ships with Windows 10+, macOS and nearly every Linux desktop.
fn curl(url: &str, output: Option<&Path>) -> Result<Vec<u8>, String> {
    let mut command = quiet("curl");
    command.args(["-sSL", "--proto", "=https", "--proto-redir", "=https"]);
    command.args(["--connect-timeout", "15", "--retry", "2"]);
    command.args(["--max-filesize", &MAX_BYTES.to_string()]);
    command.args(["-A", "portfolio-console"]);
    if let Some(path) = output {
        command.args(["-f", "--max-time", "900", "-o"]).arg(path);
    } else {
        command.args(["--max-time", "30"]);
    }
    let result = command
        .arg("--")
        .arg(url)
        .output()
        .map_err(|exc| format!("curl is not available: {exc}"))?;
    if !result.status.success() {
        let reason = String::from_utf8_lossy(&result.stderr).trim().to_string();
        return Err(format!("Download failed. {reason}"));
    }
    Ok(result.stdout)
}

/// Ask GitHub for the newest release.
pub fn check() -> Result<Release, String> {
    let url = format!("https://api.github.com/repos/{REPOSITORY}/releases/latest");
    let body = curl(&url, None)?;
    let value: Value =
        serde_json::from_slice(&body).map_err(|_| "GitHub returned an unexpected answer.")?;
    parse_release(&value, &asset_name())
}

/// Compare `file` with the text of a `sha256sum` file.
pub fn verify(file: &Path, checksum: &str) -> Result<(), String> {
    let expected = checksum
        .split_whitespace()
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    if expected.len() != 64 || !expected.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("The release has no valid checksum; nothing was installed.".to_string());
    }
    let bytes = std::fs::read(file).map_err(|exc| exc.to_string())?;
    let actual: String = Sha256::digest(&bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    if actual == expected {
        Ok(())
    } else {
        Err("The download does not match its checksum; nothing was installed.".to_string())
    }
}

/// True for a relative path that stays inside the target folder.
pub fn is_safe_entry(entry: &str) -> bool {
    !entry.contains(':')
        && !entry.contains('\\')
        && Path::new(entry)
            .components()
            .all(|part| matches!(part, Component::Normal(_) | Component::CurDir))
}

fn tar(args: &[&str], archive: &Path, extra: &[&Path]) -> Result<Vec<u8>, String> {
    let program = if cfg!(windows) {
        // The system copy reads ZIP files; a tar from another toolset may not.
        let root = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into());
        format!("{root}\\System32\\tar.exe")
    } else {
        "tar".to_string()
    };
    let result = quiet(&program)
        .args(args)
        .arg(archive)
        .args(extra)
        .output()
        .map_err(|exc| format!("cannot unpack the update: {exc}"))?;
    if !result.status.success() {
        return Err(format!(
            "cannot unpack the update: {}",
            String::from_utf8_lossy(&result.stderr).trim()
        ));
    }
    Ok(result.stdout)
}

/// Copy `from` over `to`. A file that is in use (the running program on
/// Windows) is renamed to `*.old` first and removed on the next start.
pub fn overlay(from: &Path, to: &Path) -> Result<usize, String> {
    let mut copied = 0;
    std::fs::create_dir_all(to).map_err(|exc| format!("{}: {exc}", to.display()))?;
    for entry in std::fs::read_dir(from).map_err(|exc| exc.to_string())? {
        let entry = entry.map_err(|exc| exc.to_string())?;
        let kind = entry.file_type().map_err(|exc| exc.to_string())?;
        let target = to.join(entry.file_name());
        if kind.is_symlink() {
            return Err("The update contains a link; nothing more was installed.".to_string());
        }
        if kind.is_dir() {
            copied += overlay(&entry.path(), &target)?;
            continue;
        }
        let fresh = with_suffix(&target, "new");
        std::fs::copy(entry.path(), &fresh)
            .map_err(|exc| format!("cannot write {}: {exc}", fresh.display()))?;
        if std::fs::rename(&fresh, &target).is_err() {
            let old = with_suffix(&target, "old");
            let _ = std::fs::remove_file(&old);
            std::fs::rename(&target, &old)
                .and_then(|()| std::fs::rename(&fresh, &target))
                .map_err(|exc| {
                    if !target.exists() {
                        let _ = std::fs::rename(&old, &target);
                    }
                    let _ = std::fs::remove_file(&fresh);
                    format!("cannot replace {}: {exc}", target.display())
                })?;
        }
        copied += 1;
    }
    Ok(copied)
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".");
    name.push(suffix);
    path.with_file_name(name)
}

/// Remove the previous program file left behind by [`overlay`].
pub fn clean_old(exe: &Path) {
    let _ = std::fs::remove_file(with_suffix(exe, "old"));
}

/// Download, verify and install `release` over `root`.
pub fn install(release: &Release, root: &Path) -> Result<String, String> {
    if install_kind(root) != InstallKind::Release {
        return Err("Only copies unpacked from a release can be updated this way.".to_string());
    }
    if release.archive_url.is_empty() || release.checksum_url.is_empty() {
        return Err("This release has no download for your system.".to_string());
    }
    // Same folder as the app: same disk, and not writable by other users.
    let work = root.join(format!(".update-{}", std::process::id()));
    std::fs::create_dir(&work).map_err(|exc| format!("cannot write to the app folder: {exc}"))?;
    let result = (|| {
        let archive = work.join(asset_name());
        curl(&release.archive_url, Some(&archive))?;
        let sums = work.join("checksum");
        curl(&release.checksum_url, Some(&sums))?;
        verify(
            &archive,
            &std::fs::read_to_string(&sums).map_err(|exc| exc.to_string())?,
        )?;
        let listing = tar(&["-tf"], &archive, &[])?;
        for entry in String::from_utf8_lossy(&listing).lines() {
            if !is_safe_entry(entry.trim()) {
                return Err(format!("The update contains an unsafe path: {entry}"));
            }
        }
        let unpacked = work.join("files");
        std::fs::create_dir(&unpacked).map_err(|exc| exc.to_string())?;
        tar(&["-xf"], &archive, &[Path::new("-C"), &unpacked])?;
        let top = unpacked.join("PortfolioAI");
        if !top.join(MARKER).is_file() {
            return Err("The update has an unexpected layout; nothing was installed.".into());
        }
        let count = overlay(&top, root)?;
        Ok(format!(
            "Updated to {} ({count} files). Restart to use it.",
            release.version
        ))
    })();
    let _ = std::fs::remove_dir_all(&work);
    result
}

/// Update a git checkout. Refuses when tracked files were changed locally.
pub fn git_pull(root: &Path) -> Result<String, String> {
    let git = |args: &[&str]| {
        quiet("git")
            .arg("-C")
            .arg(root)
            .args(args)
            .output()
            .map_err(|exc| format!("git is not available: {exc}"))
    };
    let status = git(&["status", "--porcelain", "--untracked-files=no"])?;
    if !status.status.success() || !status.stdout.is_empty() {
        return Err("This copy has local changes, so it was not updated.".to_string());
    }
    let pull = git(&["pull", "--ff-only"])?;
    if pull.status.success() {
        Ok(String::from_utf8_lossy(&pull.stdout).trim().to_string())
    } else {
        Err(String::from_utf8_lossy(&pull.stderr).trim().to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("pc-update-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn versions_compare_by_number() {
        assert!(is_newer("v0.10.0", "0.9.9"));
        assert!(is_newer("1.0", "0.9.9"));
        assert!(!is_newer("1.0.0", "1.0"));
        assert!(!is_newer("0.2.0", "0.2.1"));
        assert!(!is_newer("nonsense", "0.1.0"));
    }

    #[test]
    fn release_keeps_only_links_of_this_repository() {
        let good = format!("https://github.com/{REPOSITORY}/releases/download/v1.2.3/a.zip");
        let value = json!({"tag_name": "v1.2.3", "body": "notes", "assets": [
            {"name": "a.zip", "browser_download_url": good},
            {"name": "a.zip.sha256", "browser_download_url": "https://evil.example/a.zip.sha256"}
        ]});
        let release = parse_release(&value, "a.zip").unwrap();
        assert_eq!(release.version, "1.2.3");
        assert_eq!(release.archive_url, good);
        assert_eq!(release.checksum_url, "");
        let missing = parse_release(&json!({"message": "Not Found"}), "a.zip");
        assert!(missing.unwrap_err().contains("No release"));
    }

    #[test]
    fn unsafe_archive_paths_are_refused() {
        assert!(is_safe_entry("PortfolioAI/scripts/run_cli.py"));
        assert!(is_safe_entry("./PortfolioAI/"));
        for bad in ["../x", "PortfolioAI/../../x", "/etc/x", "C:/x", "a\\..\\x"] {
            assert!(!is_safe_entry(bad), "{bad}");
        }
    }

    #[test]
    fn checksum_must_match() {
        let dir = temp("sum");
        let file = dir.join("a");
        std::fs::write(&file, b"abc").unwrap();
        let sum = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert!(verify(&file, &format!("{sum} *a")).is_ok());
        assert!(verify(&file, &sum.replace('b', "c")).is_err());
        assert!(verify(&file, "").is_err());
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn overlay_replaces_program_files_and_keeps_user_files() {
        let dir = temp("overlay");
        let (from, to) = (dir.join("from"), dir.join("to"));
        std::fs::create_dir_all(from.join("scripts")).unwrap();
        std::fs::create_dir_all(&to).unwrap();
        std::fs::write(from.join("scripts/a.py"), "new").unwrap();
        std::fs::write(from.join("app"), "2").unwrap();
        std::fs::write(to.join("app"), "1").unwrap();
        std::fs::write(to.join("portfolio_config.json"), "mine").unwrap();
        assert_eq!(overlay(&from, &to).unwrap(), 2);
        assert_eq!(std::fs::read_to_string(to.join("app")).unwrap(), "2");
        assert_eq!(
            std::fs::read_to_string(to.join("portfolio_config.json")).unwrap(),
            "mine"
        );
        assert!(!to.join("app.new").exists());
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn install_kind_is_detected() {
        let dir = temp("kind");
        assert_eq!(install_kind(&dir), InstallKind::Other);
        std::fs::write(dir.join(MARKER), "1.0.0").unwrap();
        assert_eq!(install_kind(&dir), InstallKind::Release);
        std::fs::create_dir(dir.join(".git")).unwrap();
        assert_eq!(install_kind(&dir), InstallKind::Git);
        std::fs::remove_dir_all(dir).ok();
    }
}
