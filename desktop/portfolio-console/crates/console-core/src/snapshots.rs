//! Portfolio equity series for the console charts.
//!
//! Values are parsed from the saved run reports (`reports/archive/<run>` for
//! history and `reports/current` for the latest point), separately for the
//! live account and the demo account (`<run>-demo` / `reports/current/demo`).

use std::path::{Path, PathBuf};

use chrono::{DateTime, Datelike, Duration, Local, TimeZone};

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

/// Time range offered by the equity chart picker.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EquityRange {
    Day,
    Week,
    Month,
    SixMonths,
    Year,
    Ytd,
    All,
}

impl EquityRange {
    pub const ALL: [EquityRange; 7] = [
        EquityRange::Day,
        EquityRange::Week,
        EquityRange::Month,
        EquityRange::SixMonths,
        EquityRange::Year,
        EquityRange::Ytd,
        EquityRange::All,
    ];

    pub fn label(self) -> &'static str {
        match self {
            EquityRange::Day => "1D",
            EquityRange::Week => "1W",
            EquityRange::Month => "1M",
            EquityRange::SixMonths => "6M",
            EquityRange::Year => "1Y",
            EquityRange::Ytd => "YTD",
            EquityRange::All => "MAX",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            EquityRange::Day => "Last 24 hours",
            EquityRange::Week => "Last 7 days",
            EquityRange::Month => "Last 30 days",
            EquityRange::SixMonths => "Last 6 months",
            EquityRange::Year => "Last 12 months",
            EquityRange::Ytd => "Year to date",
            EquityRange::All => "All snapshots",
        }
    }

    /// Start of the selected range, or `None` for everything.
    pub fn cutoff(self, now: DateTime<Local>) -> Option<DateTime<Local>> {
        match self {
            EquityRange::Day => Some(now - Duration::days(1)),
            EquityRange::Week => Some(now - Duration::days(7)),
            EquityRange::Month => Some(now - Duration::days(30)),
            EquityRange::SixMonths => Some(now - Duration::days(182)),
            EquityRange::Year => Some(now - Duration::days(365)),
            EquityRange::Ytd => {
                let start =
                    chrono::NaiveDate::from_ymd_opt(now.year(), 1, 1)?.and_hms_opt(0, 0, 0)?;
                Local.from_local_datetime(&start).earliest()
            }
            EquityRange::All => None,
        }
    }

    pub fn filter(self, points: &[EquityPoint], now: DateTime<Local>) -> Vec<&EquityPoint> {
        match self.cutoff(now) {
            Some(cutoff) => points.iter().filter(|point| point.at >= cutoff).collect(),
            None => points.iter().collect(),
        }
    }
}

/// Summary numbers shown under one equity chart.
#[derive(Clone, Debug, PartialEq)]
pub struct SeriesStats {
    pub first: f64,
    pub last: f64,
    pub min: f64,
    pub max: f64,
    pub change: f64,
    pub change_pct: f64,
}

impl SeriesStats {
    pub fn from_points(points: &[&EquityPoint]) -> Option<Self> {
        let first = points.first()?;
        let last = points.last()?;
        let mut min = first.equity;
        let mut max = first.equity;
        for point in points {
            min = min.min(point.equity);
            max = max.max(point.equity);
        }
        let change = last.equity - first.equity;
        let change_pct = if first.equity.abs() > f64::EPSILON {
            change / first.equity * 100.0
        } else {
            0.0
        };
        Some(Self {
            first: first.equity,
            last: last.equity,
            min,
            max,
            change,
            change_pct,
        })
    }
}

/// True when two neighbouring reports differ by more than 15 %. A diversified
/// account does not move that much between runs, so it is a deposit, a
/// withdrawal or a demo reset, and a percentage over it is not a return.
pub fn has_jump(points: &[&EquityPoint]) -> bool {
    points.windows(2).any(|pair| {
        let (a, b) = (pair[0].equity, pair[1].equity);
        a > 0.0 && ((b - a) / a).abs() > 0.15
    })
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
    fn equity_range_filters_points_relative_to_now() {
        let now = Local
            .with_ymd_and_hms(2026, 12, 25, 12, 0, 0)
            .single()
            .unwrap();
        let at = |days_ago: i64| EquityPoint {
            at: now - Duration::days(days_ago),
            equity: 1000.0,
        };
        let points = vec![at(400), at(300), at(180), at(40), at(10), at(3), at(0)];
        let count = |range: EquityRange| range.filter(&points, now).len();
        assert_eq!(count(EquityRange::Day), 1);
        assert_eq!(count(EquityRange::Week), 2);
        assert_eq!(count(EquityRange::Month), 3);
        assert_eq!(count(EquityRange::SixMonths), 5);
        assert_eq!(count(EquityRange::Year), 6);
        assert_eq!(count(EquityRange::Ytd), 6);
        assert_eq!(count(EquityRange::All), 7);
        assert_eq!(EquityRange::All.label(), "MAX");
    }

    #[test]
    fn series_stats_compute_change_min_and_max() {
        let points = [
            EquityPoint {
                at: Local::now(),
                equity: 100.0,
            },
            EquityPoint {
                at: Local::now(),
                equity: 140.0,
            },
            EquityPoint {
                at: Local::now(),
                equity: 80.0,
            },
            EquityPoint {
                at: Local::now(),
                equity: 120.0,
            },
        ];
        let refs: Vec<&EquityPoint> = points.iter().collect();
        let stats = SeriesStats::from_points(&refs).unwrap();
        assert_eq!(stats.first, 100.0);
        assert_eq!(stats.last, 120.0);
        assert_eq!(stats.min, 80.0);
        assert_eq!(stats.max, 140.0);
        assert_eq!(stats.change, 20.0);
        assert!((stats.change_pct - 20.0).abs() < 1e-9);
        assert!(SeriesStats::from_points(&[]).is_none());
    }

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

    #[test]
    fn deposits_are_recognised_as_jumps() {
        let point = |equity: f64| EquityPoint {
            at: Local::now(),
            equity,
        };
        let (a, b, c) = (point(5000.0), point(5200.0), point(50_000.0));
        assert!(!has_jump(&[&a, &b]));
        assert!(has_jump(&[&a, &b, &c]));
        assert!(!has_jump(&[]));
    }
}
