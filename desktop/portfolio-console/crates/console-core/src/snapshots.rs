//! Portfolio equity series for the console charts.
//!
//! Values are parsed from the saved run reports (`reports/archive/<run>` for
//! history and `reports/current` for the latest point), separately for the
//! live account and the demo account (`<run>-demo` / `reports/current/demo`).

use std::path::{Path, PathBuf};

use chrono::{DateTime, Local};

/// One observed portfolio value.
#[derive(Clone, Debug, PartialEq)]
pub struct EquityPoint {
    pub at: DateTime<Local>,
    pub equity: f64,
}

/// Live and demo series, oldest first.
#[derive(Clone, Debug, Default)]
pub struct PortfolioSeries {
    pub live: Vec<EquityPoint>,
    pub demo: Vec<EquityPoint>,
}

impl PortfolioSeries {
    pub fn latest_live(&self) -> Option<&EquityPoint> {
        self.live.last()
    }

    pub fn latest_demo(&self) -> Option<&EquityPoint> {
        self.demo.last()
    }
}

/// How many archived runs to read at most (newest ones).
pub const DEFAULT_LIMIT: usize = 120;

/// Load the series from the reports directory.
pub fn load_series(reports_dir: &Path, limit: usize) -> PortfolioSeries {
    let mut series = PortfolioSeries::default();
    let mut dirs = archived_dirs(&reports_dir.join("archive"));
    dirs.sort_by_key(|path| {
        std::fs::metadata(path)
            .and_then(|meta| meta.modified())
            .ok()
    });
    let start = dirs.len().saturating_sub(limit);
    for dir in &dirs[start..] {
        let demo = dir
            .file_name()
            .map(|name| name.to_string_lossy().ends_with("-demo"))
            .unwrap_or(false);
        if let Some(point) = read_point(dir) {
            if demo {
                series.demo.push(point);
            } else {
                series.live.push(point);
            }
        }
    }

    // The newest report may be newer than the newest archive entry.
    let current = reports_dir.join("current");
    if let Some(point) = read_point(&current) {
        series.live.push(point);
    }
    if let Some(point) = read_point(&current.join("demo")) {
        series.demo.push(point);
    }
    for list in [&mut series.live, &mut series.demo] {
        list.sort_by_key(|point| point.at);
        list.dedup_by_key(|point| point.at);
    }
    series
}

fn archived_dirs(archive: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(archive) else {
        return Vec::new();
    };
    entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect()
}

/// Read one run directory's report.
fn read_point(dir: &Path) -> Option<EquityPoint> {
    let file = dir.join("portfolio_analysis.json");
    let text = std::fs::read_to_string(&file).ok()?;
    let value: serde_json::Value = serde_json::from_str(&text).ok()?;
    let markdown = value.get("snapshot_markdown")?.as_str()?;
    let equity = parse_equity(markdown)?;
    let at = value
        .get("brief_generated_at")
        .and_then(|v| v.as_str())
        .or_else(|| {
            value
                .get("snapshot_metadata")
                .and_then(|m| m.get("generated_at"))
                .and_then(|v| v.as_str())
        })
        .and_then(parse_time)
        .or_else(|| {
            std::fs::metadata(&file)
                .and_then(|meta| meta.modified())
                .ok()
                .map(DateTime::<Local>::from)
        })?;
    Some(EquityPoint { at, equity })
}

fn parse_time(text: &str) -> Option<DateTime<Local>> {
    DateTime::parse_from_rfc3339(text)
        .ok()
        .map(|dt| dt.with_timezone(&Local))
}

/// Extract "Broker total equity" from the snapshot markdown table.
pub fn parse_equity(markdown: &str) -> Option<f64> {
    for line in markdown.lines() {
        if !line.contains("Broker total equity") {
            continue;
        }
        let cells: Vec<&str> = line.split('|').map(str::trim).collect();
        for (index, cell) in cells.iter().enumerate() {
            if *cell == "Broker total equity" {
                return cells.get(index + 1).and_then(|value| parse_money(value));
            }
        }
    }
    None
}

/// Parse a money cell ("€4,065.21", "4.065,21 €", "$1,200") into a number.
pub fn parse_money(text: &str) -> Option<f64> {
    let cleaned: String = text
        .chars()
        .filter(|c| c.is_ascii_digit() || *c == '.' || *c == ',' || *c == '-')
        .collect();
    if cleaned.is_empty() {
        return None;
    }
    let normalized = match (cleaned.rfind('.'), cleaned.rfind(',')) {
        // Both separators: the last one is the decimal separator.
        (Some(dot), Some(comma)) if dot > comma => cleaned.replace(',', ""),
        (Some(_), Some(_)) => cleaned.replace('.', "").replace(',', "."),
        // A lone comma followed by exactly three digits is a thousands
        // separator ("$1,200"); otherwise it is a decimal comma ("4,06").
        (None, Some(comma)) if cleaned.len() - comma - 1 == 3 => cleaned.replace(',', ""),
        (None, Some(_)) => cleaned.replace(',', "."),
        _ => cleaned,
    };
    normalized.parse::<f64>().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn money_parses_both_decimal_styles() {
        assert_eq!(parse_money("€4,065.21"), Some(4065.21));
        assert_eq!(parse_money("4.065,21 €"), Some(4065.21));
        assert_eq!(parse_money("$1,200"), Some(1200.0));
        assert_eq!(parse_money("-12.5"), Some(-12.5));
        assert_eq!(parse_money("n/a"), None);
    }

    #[test]
    fn equity_is_read_from_the_snapshot_table() {
        let markdown = "| Metric | Value |\n|---|---|\n| Broker total equity | €4,065.21 |\n| Reported free cash | €0.37 |\n";
        assert_eq!(parse_equity(markdown), Some(4065.21));
        assert_eq!(parse_equity("no table here"), None);
    }

    #[test]
    fn load_series_reads_archive_runs_split_by_branch() {
        let dir = std::env::temp_dir().join(format!("console-series-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let write_run = |name: &str, stamp: &str, equity: &str| {
            let run = dir.join("archive").join(name);
            std::fs::create_dir_all(&run).unwrap();
            let report = serde_json::json!({
                "brief_generated_at": stamp,
                "snapshot_markdown": format!("| Broker total equity | {} |\n", equity),
            });
            std::fs::write(run.join("portfolio_analysis.json"), report.to_string()).unwrap();
        };
        write_run("aaa", "2026-12-01T10:00:00+01:00", "€1,000.00");
        write_run("aaa-demo", "2026-12-01T10:00:00+01:00", "€2,000.00");
        write_run("bbb", "2026-12-02T10:00:00+01:00", "€1,100.00");
        let current = dir.join("current");
        std::fs::create_dir_all(&current).unwrap();
        std::fs::write(
            current.join("portfolio_analysis.json"),
            serde_json::json!({
                "brief_generated_at": "2026-12-03T10:00:00+01:00",
                "snapshot_markdown": "| Broker total equity | €1,200.00 |",
            })
            .to_string(),
        )
        .unwrap();

        let series = load_series(&dir, DEFAULT_LIMIT);
        let live: Vec<f64> = series.live.iter().map(|p| p.equity).collect();
        assert_eq!(live, vec![1000.0, 1100.0, 1200.0]);
        assert_eq!(series.demo.len(), 1);
        assert_eq!(series.latest_demo().unwrap().equity, 2000.0);
        assert_eq!(series.latest_live().unwrap().equity, 1200.0);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
