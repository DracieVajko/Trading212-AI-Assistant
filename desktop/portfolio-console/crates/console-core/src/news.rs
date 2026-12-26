//! News artifacts under `reports/`.
//!
//! The assistant writes news context as `reports/ai_context/news_context_*.md`
//! (and occasionally other `news*` text files into `reports/current/`). The
//! console lists them newest first and previews the selected one.

use std::path::Path;

use crate::runs::{self, RunEntry};

/// True when a file name looks like a news artifact (`news_context_*.md`, ...).
pub fn is_news_file(name: &str) -> bool {
    let lower = name.to_lowercase();
    if !lower.starts_with("news") {
        return false;
    }
    let extension = lower.rsplit_once('.').map(|(_, ext)| ext).unwrap_or("");
    runs::TEXT_EXTENSIONS.contains(&extension)
}

/// Keep only news artifacts, newest first, at most `limit`.
pub fn newest_news(mut entries: Vec<RunEntry>, limit: usize) -> Vec<RunEntry> {
    entries.retain(|entry| {
        entry
            .path
            .file_name()
            .and_then(|name| name.to_str())
            .map(is_news_file)
            .unwrap_or(false)
    });
    entries.sort_by(|a, b| {
        b.modified_epoch_s
            .cmp(&a.modified_epoch_s)
            .then_with(|| a.path.cmp(&b.path))
    });
    entries.truncate(limit);
    entries
}

/// News files under `reports/ai_context` and `reports/current`, newest first.
pub fn scan_news(reports_dir: &Path, limit: usize) -> Vec<RunEntry> {
    let mut entries = Vec::new();
    for dir in [reports_dir.join("ai_context"), reports_dir.join("current")] {
        let Ok(read) = std::fs::read_dir(&dir) else {
            continue;
        };
        for item in read.flatten() {
            let path = item.path();
            let Ok(meta) = item.metadata() else { continue };
            if !meta.is_file() {
                continue;
            }
            let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            if !is_news_file(name) {
                continue;
            }
            let kind = path
                .strip_prefix(reports_dir)
                .ok()
                .and_then(|rel| rel.components().next())
                .map(|part| runs::RunKind::from_top_level(&part.as_os_str().to_string_lossy()))
                .unwrap_or(runs::RunKind::Other);
            entries.push(RunEntry {
                path,
                kind,
                modified_epoch_s: runs::modified_epoch_s(&meta),
                size_bytes: meta.len(),
            });
        }
    }
    newest_news(entries, limit)
}

/// One headline from the latest report.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Headline {
    pub title: String,
    pub url: String,
    pub source: String,
    pub published: String,
    /// Bucket the assistant filed it under (a ticker, `SLOVAK`, ...).
    pub topic: String,
}

/// Headlines saved in `current/portfolio_analysis.json`, newest first.
pub fn load_headlines(reports_dir: &Path) -> Vec<Headline> {
    std::fs::read_to_string(reports_dir.join("current").join("portfolio_analysis.json"))
        .ok()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
        .map(|value| parse_headlines(&value))
        .unwrap_or_default()
}

/// Read `recent_news`. Only http(s) links are kept: the text comes from public
/// feeds, so other schemes must never reach the system's link handler.
pub fn parse_headlines(report: &serde_json::Value) -> Vec<Headline> {
    let Some(buckets) = report.get("recent_news").and_then(|v| v.as_object()) else {
        return Vec::new();
    };
    let mut seen = std::collections::HashSet::new();
    let mut items = Vec::new();
    for (topic, list) in buckets {
        for item in list.as_array().into_iter().flatten() {
            let text = |key: &str| {
                item.get(key)
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim()
                    .to_string()
            };
            let title = text("title");
            if title.is_empty() || !seen.insert(title.clone()) {
                continue;
            }
            let url = text("url");
            let safe = url.starts_with("https://") || url.starts_with("http://");
            items.push(Headline {
                title,
                url: if safe { url } else { String::new() },
                source: text("source"),
                published: text("published_dt"),
                topic: topic.replace('_', " "),
            });
        }
    }
    items.sort_by(|a, b| b.published.cmp(&a.published));
    items
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runs::RunKind;
    use std::path::PathBuf;

    fn entry(name: &str, modified_epoch_s: u64) -> RunEntry {
        RunEntry {
            path: PathBuf::from(name),
            kind: RunKind::Other,
            modified_epoch_s,
            size_bytes: 1,
        }
    }

    #[test]
    fn news_name_filter() {
        assert!(is_news_file("news_context_20261222_080256.md"));
        assert!(is_news_file("NEWS_context.md"));
        assert!(is_news_file("news_brief.json"));
        assert!(!is_news_file("ai_context_123.md"));
        assert!(!is_news_file("news_context_1.png"));
        assert!(!is_news_file("newsletter"));
    }

    #[test]
    fn newest_news_filters_sorts_and_limits() {
        let entries = vec![
            entry("old_news.md", 10),
            entry("news_context_a.md", 30),
            entry("notes.md", 99),
            entry("news_context_b.md", 20),
        ];
        let found = newest_news(entries, 2);
        assert_eq!(found.len(), 2);
        assert!(found[0].path.ends_with("news_context_a.md"));
        assert!(found[1].path.ends_with("news_context_b.md"));
    }

    #[test]
    fn scan_news_reads_both_directories() {
        let reports = std::env::temp_dir().join(format!("news-scan-{}", std::process::id()));
        std::fs::create_dir_all(reports.join("ai_context")).unwrap();
        std::fs::create_dir_all(reports.join("current")).unwrap();
        std::fs::write(reports.join("ai_context").join("news_context_1.md"), "a").unwrap();
        std::fs::write(reports.join("ai_context").join("ai_context_1.md"), "b").unwrap();
        std::fs::write(reports.join("current").join("news_brief.md"), "c").unwrap();
        std::fs::write(
            reports.join("current").join("portfolio_analysis.json"),
            "{}",
        )
        .unwrap();
        let found = scan_news(&reports, 10);
        assert_eq!(found.len(), 2);
        assert!(found.iter().all(|e| e
            .path
            .file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("news")));
        std::fs::remove_dir_all(&reports).ok();
    }

    #[test]
    fn scan_news_missing_dirs_is_empty() {
        assert!(scan_news(Path::new("no-such-reports-dir"), 10).is_empty());
    }

    #[test]
    fn headlines_are_deduplicated_sorted_and_links_checked() {
        let report = serde_json::json!({"recent_news": {
            "SPY": [
                {"title": "Old", "url": "https://a.example/1", "source": "A", "published_dt": "2026-12-01T08:00:00+00:00"},
                {"title": "Bad link", "url": "file:///etc/passwd", "source": "A", "published_dt": "2026-12-03T08:00:00+00:00"}
            ],
            "RSS_FALLBACK": [
                {"title": "Old", "url": "https://b.example/1", "source": "B", "published_dt": "2026-12-02T08:00:00+00:00"},
                {"title": ""}
            ]
        }});
        let items = parse_headlines(&report);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].title, "Bad link");
        assert_eq!(items[0].url, "");
        assert_eq!(items[1].url, "https://a.example/1");
    }
}
