//! Portfolio equity series for the console charts.
//!
//! Values are parsed from the saved run reports (`reports/archive/<run>` for
//! history and `reports/current` for the latest point), separately for the
//! live account and the demo account (`<run>-demo` / `reports/current/demo`).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

use chrono::{DateTime, Datelike, Duration, Local, TimeZone};
use serde::Deserialize;

/// The owner's own money in the account, as the broker reports it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Paid {
    /// Deposits minus withdrawals.
    pub net: f64,
    pub deposits: Option<f64>,
    pub withdrawals: Option<f64>,
}

/// One observed portfolio value.
#[derive(Clone, Debug, PartialEq)]
pub struct EquityPoint {
    pub at: DateTime<Local>,
    pub equity: f64,
    /// Known only for the live account, from the broker's transactions.
    pub paid: Option<Paid>,
}

impl EquityPoint {
    /// Profit or loss since the account was opened, in euros and percent.
    pub fn result(&self) -> Option<(f64, f64)> {
        let paid = self.paid.filter(|paid| paid.net > 0.0)?;
        let result = self.equity - paid.net;
        Some((result, result / paid.net * 100.0))
    }

    /// Money paid in (or, negative, taken out) between two reports.
    pub fn added_since(&self, earlier: &EquityPoint) -> Option<f64> {
        Some(self.paid?.net - earlier.paid?.net)
    }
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
            EquityRange::Day => "24 hours up to the latest report",
            EquityRange::Week => "7 days up to the latest report",
            EquityRange::Month => "30 days up to the latest report",
            EquityRange::SixMonths => "6 months up to the latest report",
            EquityRange::Year => "12 months up to the latest report",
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

    /// The points of this period, oldest first.
    ///
    /// The period ends at the latest report, not at this moment, so a pause of
    /// the automatic runs does not empty the short periods. The value the
    /// period started with is the last report before it, when it is recent.
    pub fn filter(self, points: &[EquityPoint]) -> Vec<&EquityPoint> {
        let Some(cutoff) = points.last().and_then(|last| self.cutoff(last.at)) else {
            return points.iter().collect();
        };
        let mut start = points.partition_point(|point| point.at < cutoff);
        if start > 0
            && points[start].at > cutoff
            && cutoff - points[start - 1].at <= Duration::days(MAX_GAP_DAYS)
        {
            start -= 1;
        }
        points[start..].iter().collect()
    }

    /// True when the saved history begins later than this period.
    pub fn is_longer_than(self, points: &[EquityPoint]) -> bool {
        match (points.first(), points.last()) {
            (Some(first), Some(last)) => self
                .cutoff(last.at)
                .is_some_and(|cutoff| cutoff + Duration::days(1) < first.at),
            _ => false,
        }
    }
}

/// A weekend with a holiday: an older report does not describe the start.
const MAX_GAP_DAYS: i64 = 4;

/// Summary numbers shown under one equity chart.
#[derive(Clone, Debug, PartialEq)]
pub struct SeriesStats {
    pub first: f64,
    pub last: f64,
    pub min: f64,
    pub max: f64,
    /// Money paid in during the period, when the broker reports it.
    pub added: Option<f64>,
    /// Result of the period; paid-in money is not a profit.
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
        let added = last.added_since(first);
        let change = last.equity - first.equity - added.unwrap_or(0.0);
        let base = first.equity + added.unwrap_or(0.0).max(0.0);
        let change_pct = if base.abs() > f64::EPSILON {
            change / base * 100.0
        } else {
            0.0
        };
        Some(Self {
            first: first.equity,
            last: last.equity,
            min,
            max,
            added,
            change,
            change_pct,
        })
    }
}

/// True when two neighbouring reports differ by more than 15 %, apart from the
/// deposits and withdrawals the broker reports. A diversified
/// account does not move that much between runs, so it is a deposit, a
/// withdrawal or a demo reset, and a percentage over it is not a return.
pub fn has_jump(points: &[&EquityPoint]) -> bool {
    points.windows(2).any(|pair| {
        let a = pair[0].equity;
        let b = pair[1].equity - pair[1].added_since(pair[0]).unwrap_or(0.0);
        a > 0.0 && ((b - a) / a).abs() > 0.15
    })
}

/// The points since the last jump that no deposit explains.
///
/// A demo account that was reset is a new account: comparing it with the old
/// balance would show the reset as a profit.
pub fn since_reset(points: Vec<&EquityPoint>) -> (Vec<&EquityPoint>, bool) {
    match points.windows(2).rposition(has_jump) {
        Some(index) => (points[index + 1..].to_vec(), true),
        None => (points, false),
    }
}

/// Load the whole saved history from the reports directory.
pub fn load_series(reports_dir: &Path) -> PortfolioSeries {
    let mut series = PortfolioSeries::default();
    for dir in archived_dirs(&reports_dir.join("archive")) {
        let demo = dir
            .file_name()
            .map(|name| name.to_string_lossy().ends_with("-demo"))
            .unwrap_or(false);
        if let Some(point) = read_point(&dir) {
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
    // Demo reports repeat the deposits of the live account.
    for point in &mut series.demo {
        point.paid = None;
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

/// The few report fields the charts need; the rest is skipped while reading.
#[derive(Deserialize)]
struct Report {
    snapshot_markdown: Option<String>,
    brief_generated_at: Option<String>,
    #[serde(default)]
    snapshot_metadata: serde_json::Value,
    #[serde(default)]
    account_performance: serde_json::Value,
}

/// Archived reports never change, so each one is read once per start.
type Cache = HashMap<PathBuf, (SystemTime, u64, Option<EquityPoint>)>;
static CACHE: Mutex<Option<Cache>> = Mutex::new(None);

/// Read one run directory's report.
fn read_point(dir: &Path) -> Option<EquityPoint> {
    let file = dir.join("portfolio_analysis.json");
    let meta = std::fs::metadata(&file).ok()?;
    let modified = meta.modified().ok()?;
    let mut guard = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    let cache = guard.get_or_insert_with(HashMap::new);
    if let Some((at, size, point)) = cache.get(&file) {
        if *at == modified && *size == meta.len() {
            return point.clone();
        }
    }
    // A file that is being written right now is tried again next time.
    let text = std::fs::read(&file).ok()?;
    let report: Report = serde_json::from_slice(&text).ok()?;
    let point = point_from(&report, modified);
    cache.insert(file, (modified, meta.len(), point.clone()));
    point
}

fn point_from(report: &Report, modified: SystemTime) -> Option<EquityPoint> {
    let equity = parse_equity(report.snapshot_markdown.as_deref()?)?;
    let at = report
        .brief_generated_at
        .as_deref()
        .or_else(|| report.snapshot_metadata.get("generated_at")?.as_str())
        .and_then(parse_time)
        .unwrap_or_else(|| DateTime::<Local>::from(modified));
    Some(EquityPoint {
        at,
        equity,
        paid: parse_paid(&report.account_performance),
    })
}

/// Deposits and withdrawals, unless the report marks them as incomplete.
fn parse_paid(performance: &serde_json::Value) -> Option<Paid> {
    let status = performance.get("net_deposits_status")?.as_str()?;
    if !matches!(status, "VERIFIED" | "MANUAL") {
        return None;
    }
    let number = |key: &str| performance.get(key).and_then(|v| v.as_f64());
    Some(Paid {
        net: number("net_deposits_eur")?,
        deposits: number("total_deposits_eur"),
        withdrawals: number("total_withdrawals_eur"),
    })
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
    fn equity_range_filters_points_before_the_latest_report() {
        let now = Local
            .with_ymd_and_hms(2026, 12, 25, 12, 0, 0)
            .single()
            .unwrap();
        let at = |days_ago: i64| EquityPoint {
            at: now - Duration::days(days_ago),
            equity: 1000.0,
            paid: None,
        };
        let points = vec![at(400), at(300), at(180), at(40), at(10), at(3), at(0)];
        let count = |range: EquityRange| range.filter(&points).len();
        assert_eq!(count(EquityRange::Day), 2);
        assert_eq!(count(EquityRange::Week), 3);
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
                paid: None,
            },
            EquityPoint {
                at: Local::now(),
                equity: 140.0,
                paid: None,
            },
            EquityPoint {
                at: Local::now(),
                equity: 80.0,
                paid: None,
            },
            EquityPoint {
                at: Local::now(),
                equity: 120.0,
                paid: None,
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

        let series = load_series(&dir);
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
            paid: None,
        };
        let (a, b, c) = (point(5000.0), point(5200.0), point(50_000.0));
        assert!(!has_jump(&[&a, &b]));
        assert!(has_jump(&[&a, &b, &c]));
        assert!(!has_jump(&[]));
        let (rest, reset) = since_reset(vec![&a, &b, &c]);
        assert!(reset);
        assert_eq!(rest, [&c]);
        assert_eq!(since_reset(vec![&a, &b]), (vec![&a, &b], false));
    }

    fn paid(net: f64) -> Option<Paid> {
        Some(Paid {
            net,
            deposits: Some(net),
            withdrawals: Some(0.0),
        })
    }

    #[test]
    fn short_periods_work_while_automatic_runs_are_paused() {
        let start = Local
            .with_ymd_and_hms(2026, 1, 5, 9, 0, 0)
            .single()
            .unwrap();
        // The last report is many months old when the console is opened.
        let points: Vec<EquityPoint> = [0, 20, 44, 68, 80]
            .iter()
            .map(|hours| EquityPoint {
                at: start + Duration::hours(*hours),
                equity: 1000.0 + *hours as f64,
                paid: None,
            })
            .collect();
        let day = EquityRange::Day.filter(&points);
        // 80 h - 24 h = 56 h: the period starts with the value of 44 h.
        let hours: Vec<i64> = day.iter().map(|p| (p.at - start).num_hours()).collect();
        assert_eq!(hours, [44, 68, 80]);
        assert_eq!(EquityRange::Week.filter(&points).len(), 5);
        assert!(!EquityRange::Day.is_longer_than(&points));
        assert!(EquityRange::Year.is_longer_than(&points));
        assert!(!EquityRange::All.is_longer_than(&points));
        assert!(EquityRange::Day.filter(&[]).is_empty());
    }

    #[test]
    fn paid_in_money_is_not_a_profit() {
        let point = |equity: f64, net: f64| EquityPoint {
            at: Local::now(),
            equity,
            paid: paid(net),
        };
        // 600 paid in, 18 earned.
        let (a, b) = (point(3300.0, 3600.0), point(3918.0, 4200.0));
        let stats = SeriesStats::from_points(&[&a, &b]).unwrap();
        assert_eq!(stats.added, Some(600.0));
        assert!((stats.change - 18.0).abs() < 1e-9);
        assert!((stats.change_pct - 18.0 / 3900.0 * 100.0).abs() < 1e-9);
        assert!(!has_jump(&[&a, &b]));
        let (result, pct) = b.result().unwrap();
        assert!((result + 282.0).abs() < 1e-9);
        assert!((pct + 282.0 / 4200.0 * 100.0).abs() < 1e-9);
        // Taking money out is not a loss.
        let c = point(3418.0, 3700.0);
        let stats = SeriesStats::from_points(&[&b, &c]).unwrap();
        assert!(stats.change.abs() < 1e-9);
    }

    #[test]
    fn unverified_deposits_are_not_shown() {
        let report = |status: &str| serde_json::json!({"net_deposits_status": status, "net_deposits_eur": 100.0});
        assert_eq!(parse_paid(&report("VERIFIED")).unwrap().net, 100.0);
        assert!(parse_paid(&report("PARTIAL")).is_none());
        assert!(parse_paid(&serde_json::Value::Null).is_none());
    }

    #[test]
    fn long_histories_are_read_completely() {
        let dir = std::env::temp_dir().join(format!("console-long-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let start = Local::now() - Duration::days(150);
        for day in 0..150 {
            for (suffix, equity) in [("", 1000), ("-demo", 5000)] {
                let run = dir.join("archive").join(format!("run{day}{suffix}"));
                std::fs::create_dir_all(&run).unwrap();
                let report = serde_json::json!({
                    "brief_generated_at": (start + Duration::days(day)).to_rfc3339(),
                    "snapshot_markdown": format!("| Broker total equity | €{}.00 |", equity + day),
                    "account_performance": {"net_deposits_status": "VERIFIED", "net_deposits_eur": 900.0},
                });
                std::fs::write(run.join("portfolio_analysis.json"), report.to_string()).unwrap();
            }
        }
        for _ in 0..2 {
            let series = load_series(&dir);
            assert_eq!((series.live.len(), series.demo.len()), (150, 150));
            assert_eq!(series.live[0].equity, 1000.0);
            assert!(series.live[0].paid.is_some());
            assert!(series.demo[0].paid.is_none());
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
