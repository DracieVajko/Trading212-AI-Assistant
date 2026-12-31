//! Temporary files the app leaves behind, and their removal.
//!
//! Only an explicit allowlist is touched:
//! - `<system temp>/portfolio-*` (engine scratch files, training-pack unpacking),
//! - `<program folder>/.update-<pid>` staging folders of finished updates,
//! - `<program>.old` left by a self-update,
//! - `__pycache__`, `.pytest_cache`, `.mypy_cache`, `.ruff_cache` in the code
//!   folders (never inside the bundled Python, vendor, reports, history or data),
//! - `.tmp.*.part` leftovers of interrupted atomic writes in `reports/`.
//!
//! Reports, history, databases, settings, keys and models are never on the
//! list. Symlinks and junctions are skipped, never followed. A file that is
//! locked is counted as skipped instead of failing the clean.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// Prefix of every temp file or folder the app creates in the system temp.
pub const TEMP_PREFIX: &str = "portfolio-";
/// Age after which leftovers are removed automatically at start.
pub const STARTUP_AGE: Duration = Duration::from_secs(24 * 3600);
/// Minimum age for a manual clean: protects files a running engine or
/// another instance is writing right now.
pub const MANUAL_AGE: Duration = Duration::from_secs(3600);

/// Code folders below the program folder where Python caches may appear.
const CODE_DIRS: &[&str] = &[
    "investment_engine",
    "trading212",
    "tools",
    "scripts",
    "tests",
    "trader",
    "experimental",
    "examples",
];
const CACHE_NAMES: &[&str] = &["__pycache__", ".pytest_cache", ".mypy_cache", ".ruff_cache"];

/// One removable entry and whether it ignores the age limit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub path: PathBuf,
    /// Caches are rebuilt on demand and safe to remove at any age.
    pub any_age: bool,
}

/// Size counted or freed.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Report {
    pub files: u64,
    pub bytes: u64,
    /// Entries left in place: locked, too young, or links.
    pub skipped: u64,
}

impl Report {
    fn add(&mut self, other: Report) {
        self.files += other.files;
        self.bytes += other.bytes;
        self.skipped += other.skipped;
    }
}

fn is_link(meta: &std::fs::Metadata) -> bool {
    // On Windows std reports junctions (mount points) as symlinks too.
    meta.file_type().is_symlink()
}

fn pid_from_update_dir(name: &str) -> Option<u32> {
    name.strip_prefix(".update-")?.parse().ok()
}

/// The allowlisted entries that exist right now.
pub fn targets(root: &Path, temp: &Path, exe: &Path) -> Vec<Target> {
    let mut out = Vec::new();
    let me = std::process::id();
    let mut push = |path: PathBuf, any_age: bool| {
        if let Ok(meta) = std::fs::symlink_metadata(&path) {
            if !is_link(&meta) {
                out.push(Target { path, any_age });
            }
        }
    };
    if let Ok(entries) = std::fs::read_dir(temp) {
        for entry in entries.flatten() {
            if entry.file_name().to_string_lossy().starts_with(TEMP_PREFIX) {
                push(entry.path(), false);
            }
        }
    }
    if let Ok(entries) = std::fs::read_dir(root) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            match pid_from_update_dir(&name) {
                Some(pid) if pid != me => push(entry.path(), false),
                _ => {}
            }
            if CACHE_NAMES.contains(&name.as_str()) {
                push(entry.path(), true);
            }
        }
    }
    let mut old = exe.as_os_str().to_os_string();
    old.push(".old");
    push(PathBuf::from(old), false);
    for dir in CODE_DIRS {
        collect(&root.join(dir), &mut |path, is_dir| {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            if is_dir && CACHE_NAMES.contains(&name.as_ref()) {
                push(path.to_path_buf(), true);
                return false;
            }
            true
        });
    }
    collect(&root.join("reports"), &mut |path, is_dir| {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        if !is_dir && name.starts_with(".tmp.") && name.ends_with(".part") {
            push(path.to_path_buf(), false);
        }
        true
    });
    out
}

/// Walk `dir` without following links; `visit` returns whether to descend.
fn collect(dir: &Path, visit: &mut dyn FnMut(&Path, bool) -> bool) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(meta) = std::fs::symlink_metadata(entry.path()) else {
            continue;
        };
        if is_link(&meta) {
            continue;
        }
        let path = entry.path();
        if visit(&path, meta.is_dir()) && meta.is_dir() {
            collect(&path, visit);
        }
    }
}

fn old_enough(meta: &std::fs::Metadata, min_age: Option<Duration>) -> bool {
    let Some(min_age) = min_age else {
        return true;
    };
    let modified = meta.modified().unwrap_or(SystemTime::now());
    SystemTime::now()
        .duration_since(modified)
        .map(|age| age >= min_age)
        .unwrap_or(false)
}

fn size_of(path: &Path) -> Report {
    let mut report = Report::default();
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return report;
    };
    if is_link(&meta) {
        report.skipped += 1;
    } else if meta.is_dir() {
        if let Ok(entries) = std::fs::read_dir(path) {
            for entry in entries.flatten() {
                report.add(size_of(&entry.path()));
            }
        }
    } else {
        report.files += 1;
        report.bytes += meta.len();
    }
    report
}

/// Total size of `targets`.
pub fn measure(targets: &[Target]) -> Report {
    let mut report = Report::default();
    for target in targets {
        report.add(size_of(&target.path));
    }
    report
}

fn remove(path: &Path) -> Report {
    let mut report = Report::default();
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return report;
    };
    if is_link(&meta) {
        // Never follow, never delete what it points to.
        report.skipped += 1;
        return report;
    }
    if meta.is_dir() {
        if let Ok(entries) = std::fs::read_dir(path) {
            for entry in entries.flatten() {
                report.add(remove(&entry.path()));
            }
        }
        let _ = std::fs::remove_dir(path);
    } else if std::fs::remove_file(path).is_ok() {
        report.files += 1;
        report.bytes += meta.len();
    } else {
        report.skipped += 1;
    }
    report
}

/// Remove `targets`; entries younger than `min_age` stay unless they are caches.
pub fn clean(targets: &[Target], min_age: Option<Duration>) -> Report {
    let mut report = Report::default();
    for target in targets {
        let Ok(meta) = std::fs::symlink_metadata(&target.path) else {
            continue;
        };
        if !target.any_age && !old_enough(&meta, min_age) {
            report.skipped += 1;
            continue;
        }
        report.add(remove(&target.path));
    }
    report
}

/// Human size with the units used elsewhere in the app (B, KB, MB, GB).
pub fn size_label(bytes: u64) -> String {
    let size = bytes as f64;
    const K: f64 = 1024.0;
    if size >= K * K * K {
        format!("{:.1} GB", size / (K * K * K))
    } else if size >= K * K {
        format!("{:.1} MB", size / (K * K))
    } else if size >= K {
        format!("{:.1} KB", size / K)
    } else {
        format!("{bytes} B")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fake {
        base: PathBuf,
    }
    impl Fake {
        fn new(tag: &str) -> Self {
            let base = std::env::temp_dir()
                .join(format!("portfolio-cleantest-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&base);
            std::fs::create_dir_all(base.join("root")).unwrap();
            std::fs::create_dir_all(base.join("temp")).unwrap();
            Fake { base }
        }
        fn root(&self) -> PathBuf {
            self.base.join("root")
        }
        fn temp(&self) -> PathBuf {
            self.base.join("temp")
        }
        fn write(&self, rel: &str, bytes: usize) -> PathBuf {
            let path = self.base.join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, vec![b'x'; bytes]).unwrap();
            path
        }
        fn targets(&self) -> Vec<Target> {
            targets(&self.root(), &self.temp(), &self.root().join("console.exe"))
        }
    }
    impl Drop for Fake {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.base);
        }
    }

    #[test]
    fn removes_own_temp_and_keeps_user_data() {
        let fake = Fake::new("keep");
        let own = [
            fake.write("temp/portfolio-toast.xml", 10),
            fake.write("temp/portfolio-pack-1/manifest.json", 20),
            fake.write("root/.update-999999999/files/a", 30),
            fake.write("root/console.exe.old", 40),
            fake.write("root/investment_engine/__pycache__/x.pyc", 50),
            fake.write("root/investment_engine/sub/__pycache__/y.pyc", 5),
            fake.write("root/.pytest_cache/v", 5),
            fake.write("root/reports/2026/.tmp.brief.json.part", 7),
        ];
        let keep = [
            fake.write("temp/other-app/file", 1),
            fake.write("temp/tmpabc.txt", 1),
            fake.write("root/reports/2026/brief.json", 1),
            fake.write("root/history/h.json", 1),
            fake.write("root/data/training_pack.db", 1),
            fake.write("root/portfolio_config.json", 1),
            fake.write("root/api.env", 1),
            fake.write("root/models/model.gguf", 1),
            fake.write("root/runtime/python/__pycache__/keep.pyc", 1),
            fake.write("root/vendor/__pycache__/keep.pyc", 1),
            fake.write(&format!("root/.update-{}/busy", std::process::id()), 1),
        ];
        let before = measure(&fake.targets());
        assert_eq!(before.files, own.len() as u64);
        assert_eq!(before.bytes, 167);
        let freed = clean(&fake.targets(), None);
        assert_eq!(freed.bytes, 167);
        for path in own {
            assert!(!path.exists(), "left: {}", path.display());
        }
        for path in keep {
            assert!(path.exists(), "removed: {}", path.display());
        }
        assert_eq!(measure(&fake.targets()).files, 0);
    }

    #[test]
    fn young_files_stay_but_caches_go() {
        let fake = Fake::new("age");
        let young = fake.write("temp/portfolio-now.txt", 3);
        let cache = fake.write("root/tools/__pycache__/z.pyc", 3);
        let report = clean(&fake.targets(), Some(STARTUP_AGE));
        assert!(young.exists());
        assert!(!cache.exists());
        assert_eq!(report.skipped, 1);
    }

    #[cfg(windows)]
    #[test]
    fn locked_file_is_skipped_without_failing() {
        use std::os::windows::fs::OpenOptionsExt;
        let fake = Fake::new("lock");
        let locked = fake.write("temp/portfolio-busy/locked.bin", 4);
        let free = fake.write("temp/portfolio-busy/free.bin", 4);
        let handle = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&locked)
            .unwrap();
        let report = clean(&fake.targets(), None);
        assert!(locked.exists());
        assert!(!free.exists());
        assert_eq!(report.skipped, 1);
        assert_eq!(report.files, 1);
        drop(handle);
    }

    #[test]
    fn links_are_never_followed() {
        let fake = Fake::new("link");
        let outside = fake.write("outside/precious.txt", 9);
        let dir = fake.temp().join("portfolio-linked");
        std::fs::create_dir_all(&dir).unwrap();
        let link = dir.join("escape");
        #[cfg(unix)]
        let made = std::os::unix::fs::symlink(outside.parent().unwrap(), &link).is_ok();
        #[cfg(windows)]
        let made = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&link)
            .arg(outside.parent().unwrap())
            .output()
            .map(|out| out.status.success())
            .unwrap_or(false);
        assert!(made, "could not create a link for the test");
        let size = measure(&fake.targets());
        assert_eq!(size.bytes, 0, "followed a link while measuring");
        clean(&fake.targets(), None);
        assert!(outside.exists(), "deleted through a link");
    }

    #[test]
    fn labels() {
        assert_eq!(size_label(10), "10 B");
        assert_eq!(size_label(2048), "2.0 KB");
        assert_eq!(size_label(3 * 1024 * 1024), "3.0 MB");
    }
}
