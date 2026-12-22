//! Browse run outputs under `reports/`.
//!
//! The console shows every text artifact a run wrote (Markdown, JSON, CSV,
//! logs), newest first, with a size-capped preview.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub const TEXT_EXTENSIONS: [&str; 7] = ["md", "json", "jsonl", "csv", "log", "txt", "yaml"];
const MAX_DEPTH: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunKind {
    Current,
    Digest,
    Archive,
    Debug,
    Log,
    Other,
}

impl RunKind {
    pub const ALL: [RunKind; 6] = [
        RunKind::Current,
        RunKind::Digest,
        RunKind::Archive,
        RunKind::Debug,
        RunKind::Log,
        RunKind::Other,
    ];

    pub fn label(self) -> &'static str {
        match self {
            RunKind::Current => "current",
            RunKind::Digest => "digest",
            RunKind::Archive => "archive",
            RunKind::Debug => "debug",
            RunKind::Log => "log",
            RunKind::Other => "other",
        }
    }

    pub fn from_top_level(name: &str) -> Self {
        match name.to_lowercase().as_str() {
            "current" => RunKind::Current,
            "digest" => RunKind::Digest,
            "archive" => RunKind::Archive,
            "debug" => RunKind::Debug,
            "logs" => RunKind::Log,
            _ => RunKind::Other,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunEntry {
    pub path: PathBuf,
    pub kind: RunKind,
    pub modified_epoch_s: u64,
    pub size_bytes: u64,
}

impl RunEntry {
    /// Path relative to the reports directory, with forward slashes.
    pub fn relative(&self, base: &Path) -> String {
        self.path
            .strip_prefix(base)
            .unwrap_or(&self.path)
            .components()
            .map(|part| part.as_os_str().to_string_lossy().to_string())
            .collect::<Vec<_>>()
            .join("/")
    }

    pub fn size_label(&self) -> String {
        let size = self.size_bytes as f64;
        if size >= 1024.0 * 1024.0 {
            format!("{:.1} MB", size / (1024.0 * 1024.0))
        } else if size >= 1024.0 {
            format!("{:.1} KB", size / 1024.0)
        } else {
            format!("{} B", self.size_bytes)
        }
    }
}

fn is_text_file(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| TEXT_EXTENSIONS.contains(&ext.to_lowercase().as_str()))
        .unwrap_or(false)
}

pub fn modified_epoch_s(meta: &std::fs::Metadata) -> u64 {
    meta.modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

/// Newest text artifacts under `base`, up to `limit` entries.
pub fn scan_reports(base: &Path, limit: usize) -> Vec<RunEntry> {
    let mut entries = Vec::new();
    let mut stack = vec![(base.to_path_buf(), 0usize)];
    while let Some((dir, depth)) = stack.pop() {
        if depth > MAX_DEPTH || entries.len() > limit * 20 {
            continue;
        }
        let Ok(read) = std::fs::read_dir(&dir) else {
            continue;
        };
        for item in read.flatten() {
            let path = item.path();
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if name.starts_with('.') {
                continue;
            }
            let Ok(meta) = item.metadata() else { continue };
            if meta.is_dir() {
                stack.push((path, depth + 1));
            } else if meta.is_file() && is_text_file(&path) {
                let kind = path
                    .strip_prefix(base)
                    .ok()
                    .and_then(|rel| rel.components().next())
                    .map(|part| RunKind::from_top_level(&part.as_os_str().to_string_lossy()))
                    .unwrap_or(RunKind::Other);
                entries.push(RunEntry {
                    path,
                    kind,
                    modified_epoch_s: modified_epoch_s(&meta),
                    size_bytes: meta.len(),
                });
            }
        }
    }
    entries.sort_by(|a, b| {
        b.modified_epoch_s
            .cmp(&a.modified_epoch_s)
            .then_with(|| a.path.cmp(&b.path))
    });
    entries.truncate(limit);
    entries
}

/// Newest digest Markdown under `base/digest`, if any.
pub fn latest_digest(base: &Path) -> Option<PathBuf> {
    let dir = base.join("digest");
    let mut best: Option<(u64, PathBuf)> = None;
    for item in std::fs::read_dir(dir).ok()?.flatten() {
        let path = item.path();
        if path.extension().and_then(|ext| ext.to_str()) != Some("md") {
            continue;
        }
        let Ok(meta) = item.metadata() else { continue };
        let stamp = modified_epoch_s(&meta);
        if best
            .as_ref()
            .map(|(known, _)| stamp > *known)
            .unwrap_or(true)
        {
            best = Some((stamp, path));
        }
    }
    best.map(|(_, path)| path)
}

/// Filter entries by kind (`None` = every kind) and a case-insensitive
/// substring of the full path. Empty query matches everything.
pub fn filter_entries(entries: &[RunEntry], kind: Option<RunKind>, query: &str) -> Vec<RunEntry> {
    let needle = query.trim().to_lowercase();
    entries
        .iter()
        .filter(|entry| kind.map(|wanted| entry.kind == wanted).unwrap_or(true))
        .filter(|entry| {
            needle.is_empty()
                || entry
                    .path
                    .to_string_lossy()
                    .to_lowercase()
                    .contains(&needle)
        })
        .cloned()
        .collect()
}

/// Read at most `max_bytes` of a text file for display.///
/// Returns `(text, truncated)`. Invalid UTF-8 is replaced, never an error.
pub fn preview(path: &Path, max_bytes: u64) -> Result<(String, bool), String> {
    let meta =
        std::fs::metadata(path).map_err(|exc| format!("cannot stat {}: {exc}", path.display()))?;
    let truncated = meta.len() > max_bytes;
    let bytes = if truncated {
        use std::io::Read;
        let file = std::fs::File::open(path)
            .map_err(|exc| format!("cannot open {}: {exc}", path.display()))?;
        let mut buffer = Vec::new();
        file.take(max_bytes)
            .read_to_end(&mut buffer)
            .map_err(|exc| format!("cannot read {}: {exc}", path.display()))?;
        buffer
    } else {
        std::fs::read(path).map_err(|exc| format!("cannot read {}: {exc}", path.display()))?
    };
    Ok((String::from_utf8_lossy(&bytes).to_string(), truncated))
}

/// Last `max_lines` lines of a file, without loading the whole file.
pub fn tail(path: &Path, max_lines: usize) -> Result<String, String> {
    use std::io::{Read, Seek, SeekFrom};

    let mut file = std::fs::File::open(path)
        .map_err(|exc| format!("cannot open {}: {exc}", path.display()))?;
    let len = file
        .metadata()
        .map_err(|exc| format!("cannot stat {}: {exc}", path.display()))?
        .len();
    let window: u64 = (max_lines as u64 * 200).min(len).max(1);
    file.seek(SeekFrom::Start(len.saturating_sub(window)))
        .map_err(|exc| exc.to_string())?;
    let mut buffer = Vec::new();
    file.read_to_end(&mut buffer)
        .map_err(|exc| exc.to_string())?;
    let text = String::from_utf8_lossy(&buffer);
    let mut lines: Vec<&str> = text.lines().collect();
    if lines.len() > max_lines {
        lines = lines.split_off(lines.len() - max_lines);
    }
    Ok(lines.join("\n"))
}

/// Minutes since the epoch for display (`YYYY-MM-DD HH:MM` in UTC).
pub fn format_epoch_s(epoch_s: u64) -> String {
    let seconds = UNIX_EPOCH + std::time::Duration::from_secs(epoch_s);
    let Ok(duration) = SystemTime::now().duration_since(UNIX_EPOCH) else {
        return epoch_s.to_string();
    };
    let _ = duration;
    let date = chrono::DateTime::<chrono::Utc>::from(seconds);
    date.format("%Y-%m-%d %H:%M").to_string()
}

/// One day of the activity chart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DayCount {
    pub date: chrono::NaiveDate,
    pub count: usize,
}

/// Local calendar date of a Unix timestamp.
pub fn local_date_of_epoch_s(epoch_s: u64) -> chrono::NaiveDate {
    let time = UNIX_EPOCH + std::time::Duration::from_secs(epoch_s);
    let utc = chrono::DateTime::<chrono::Utc>::from(time);
    utc.with_timezone(&chrono::Local).date_naive()
}

/// File counts per local day for the `days` days ending at `today`
/// (oldest first, zero-count days included).
pub fn runs_per_day(entries: &[RunEntry], today: chrono::NaiveDate, days: usize) -> Vec<DayCount> {
    if days == 0 {
        return Vec::new();
    }
    let start = today - chrono::Duration::days(days as i64 - 1);
    let mut counts = vec![0usize; days];
    for entry in entries {
        let date = local_date_of_epoch_s(entry.modified_epoch_s);
        if date < start || date > today {
            continue;
        }
        counts[(date - start).num_days() as usize] += 1;
    }
    (0..days)
        .map(|index| DayCount {
            date: start + chrono::Duration::days(index as i64),
            count: counts[index],
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(base: &Path) {
        std::fs::create_dir_all(base.join("current")).unwrap();
        std::fs::create_dir_all(base.join("digest")).unwrap();
        std::fs::create_dir_all(base.join("archive").join("run-1")).unwrap();
        std::fs::create_dir_all(base.join("debug").join("abc")).unwrap();
        std::fs::write(base.join("current").join("brief.md"), "# brief").unwrap();
        std::fs::write(base.join("current").join("analysis.json"), "{}").unwrap();
        std::fs::write(base.join("digest").join("digest_2026-12-09.md"), "digest").unwrap();
        std::fs::write(base.join("archive").join("run-1").join("old.md"), "old").unwrap();
        std::fs::write(base.join("debug").join("abc").join("run.log"), "log line").unwrap();
        std::fs::write(base.join("current").join("image.png"), "binary").unwrap();
        std::fs::write(base.join("current").join(".hidden.md"), "hidden").unwrap();
    }

    #[test]
    fn scan_finds_text_artifacts_only() {
        let base = std::env::temp_dir().join(format!("runs-scan-{}", std::process::id()));
        fixture(&base);
        let entries = scan_reports(&base, 100);
        let names: Vec<String> = entries.iter().map(|e| e.relative(&base)).collect();
        assert!(names.iter().any(|n| n.ends_with("brief.md")));
        assert!(names.iter().any(|n| n.ends_with("analysis.json")));
        assert!(names.iter().any(|n| n.contains("digest_2026-12-09.md")));
        assert!(names.iter().any(|n| n.contains("archive/run-1/old.md")));
        assert!(names.iter().any(|n| n.contains("debug/abc/run.log")));
        assert!(!names.iter().any(|n| n.ends_with(".png")));
        assert!(!names.iter().any(|n| n.contains(".hidden")));
        assert!(entries.len() <= 100);
        std::fs::remove_dir_all(&base).ok();
    }

    #[test]
    fn kind_classification() {
        let base = std::env::temp_dir().join(format!("runs-kind-{}", std::process::id()));
        fixture(&base);
        let entries = scan_reports(&base, 100);
        let by_name = |needle: &str| {
            entries
                .iter()
                .find(|e| e.relative(&base).contains(needle))
                .map(|e| e.kind)
                .unwrap()
        };
        assert_eq!(by_name("brief.md"), RunKind::Current);
        assert_eq!(by_name("digest_2026"), RunKind::Digest);
        assert_eq!(by_name("archive/run-1"), RunKind::Archive);
        assert_eq!(by_name("debug/abc"), RunKind::Debug);
        std::fs::remove_dir_all(&base).ok();
    }

    #[test]
    fn scan_missing_dir_is_empty() {
        let base = std::env::temp_dir().join("runs-missing-dir");
        assert!(scan_reports(&base, 10).is_empty());
    }

    #[test]
    fn scan_respects_limit_and_is_newest_first() {
        let base = std::env::temp_dir().join(format!("runs-limit-{}", std::process::id()));
        fixture(&base);
        let entries = scan_reports(&base, 2);
        assert_eq!(entries.len(), 2);
        assert!(entries[0].modified_epoch_s >= entries[1].modified_epoch_s);
        std::fs::remove_dir_all(&base).ok();
    }

    #[test]
    fn preview_truncates() {
        let base = std::env::temp_dir().join(format!("runs-preview-{}", std::process::id()));
        std::fs::create_dir_all(&base).unwrap();
        let path = base.join("big.md");
        std::fs::write(&path, "a".repeat(500)).unwrap();
        let (text, truncated) = preview(&path, 100).unwrap();
        assert_eq!(text.len(), 100);
        assert!(truncated);
        let (text, truncated) = preview(&path, 1000).unwrap();
        assert_eq!(text.len(), 500);
        assert!(!truncated);
        std::fs::remove_dir_all(&base).ok();
    }

    #[test]
    fn preview_missing_file_errors() {
        assert!(preview(Path::new("does-not-exist.md"), 10).is_err());
    }

    #[test]
    fn tail_keeps_last_lines() {
        let base = std::env::temp_dir().join(format!("runs-tail-{}", std::process::id()));
        std::fs::create_dir_all(&base).unwrap();
        let path = base.join("run.log");
        let content: String = (1..=500).map(|n| format!("line {n}\n")).collect();
        std::fs::write(&path, content).unwrap();
        let text = tail(&path, 3).unwrap();
        assert_eq!(text, "line 498\nline 499\nline 500");
        std::fs::remove_dir_all(&base).ok();
    }

    #[test]
    fn latest_digest_prefers_markdown() {
        let base = std::env::temp_dir().join(format!("runs-digest-{}", std::process::id()));
        std::fs::create_dir_all(base.join("digest")).unwrap();
        assert_eq!(latest_digest(&base), None);
        std::fs::write(base.join("digest").join("digest_2026-12-09.json"), "{}").unwrap();
        assert_eq!(latest_digest(&base), None);
        std::fs::write(base.join("digest").join("digest_2026-12-09.md"), "# digest").unwrap();
        let found = latest_digest(&base).unwrap();
        assert!(found.ends_with("digest_2026-12-09.md"));
        std::fs::remove_dir_all(&base).ok();
    }

    #[test]
    fn filter_by_kind_and_query() {
        let base = std::env::temp_dir().join(format!("runs-filter-{}", std::process::id()));
        fixture(&base);
        let entries = scan_reports(&base, 100);

        let current = filter_entries(&entries, Some(RunKind::Current), "");
        assert!(!current.is_empty());
        assert!(current.iter().all(|e| e.kind == RunKind::Current));

        let digest = filter_entries(&entries, Some(RunKind::Digest), "");
        assert_eq!(digest.len(), 1);
        assert!(digest[0].path.to_string_lossy().contains("digest_"));

        let found = filter_entries(&entries, None, "BRIEF.MD");
        assert_eq!(found.len(), 1);

        let none = filter_entries(&entries, Some(RunKind::Log), "brief");
        assert!(none.is_empty());

        let all = filter_entries(&entries, None, "  ");
        assert_eq!(all.len(), entries.len());
        std::fs::remove_dir_all(&base).ok();
    }

    #[test]
    fn size_labels() {
        let entry = |size| RunEntry {
            path: PathBuf::from("x"),
            kind: RunKind::Other,
            modified_epoch_s: 0,
            size_bytes: size,
        };
        assert_eq!(entry(512).size_label(), "512 B");
        assert_eq!(entry(2048).size_label(), "2.0 KB");
        assert_eq!(entry(3 * 1024 * 1024).size_label(), "3.0 MB");
    }

    fn entry_on(date: chrono::NaiveDate) -> RunEntry {
        use chrono::TimeZone;
        let local = chrono::Local
            .from_local_datetime(&date.and_hms_opt(12, 0, 0).unwrap())
            .unwrap();
        RunEntry {
            path: PathBuf::from(format!("current/{date}.md")),
            kind: RunKind::Current,
            modified_epoch_s: local.timestamp() as u64,
            size_bytes: 1,
        }
    }

    #[test]
    fn runs_per_day_buckets_the_last_days() {
        let today = chrono::NaiveDate::from_ymd_opt(2026, 12, 22).unwrap();
        let day = |offset: i64| today - chrono::Duration::days(offset);
        assert_eq!(
            local_date_of_epoch_s(entry_on(today).modified_epoch_s),
            today
        );
        let entries = vec![
            entry_on(today),
            entry_on(today),
            entry_on(day(3)),
            entry_on(day(20)), // outside the 14-day window
        ];
        let days = runs_per_day(&entries, today, 14);
        assert_eq!(days.len(), 14);
        assert_eq!(days.first().unwrap().date, day(13));
        assert_eq!(days.last().unwrap().date, today);
        assert_eq!(days.last().unwrap().count, 2);
        assert_eq!(days[10].count, 1); // today - 3
        assert_eq!(days.iter().map(|d| d.count).sum::<usize>(), 3);
        assert!(runs_per_day(&entries, today, 0).is_empty());
    }
}
