//! Watchdog schedule: read/edit `watchdog.json` and compute the next run.
//!
//! Unknown keys are preserved on save (`extra`), so the console never drops
//! settings written by the CLI or by hand.

use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime, NaiveTime};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::Path;

pub const DAY_KEYS: [&str; 7] = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"];

fn default_timezone() -> String {
    "Europe/Bratislava".to_string()
}

fn default_days() -> Vec<String> {
    ["mon", "tue", "wed", "thu", "fri"]
        .iter()
        .map(|day| day.to_string())
        .collect()
}

fn default_command() -> String {
    "run_automated.bat".to_string()
}

fn default_timeout() -> u64 {
    3600
}

/// Typed view of `watchdog.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WatchdogConfig {
    #[serde(default = "default_timezone")]
    pub timezone: String,
    #[serde(default)]
    pub runs: Vec<String>,
    #[serde(default = "default_days")]
    pub days: Vec<String>,
    #[serde(default = "default_command")]
    pub command: String,
    #[serde(default)]
    pub catch_up: bool,
    #[serde(default = "default_timeout")]
    pub run_timeout_seconds: u64,
    /// Keys this console does not know about: kept verbatim on save.
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

impl Default for WatchdogConfig {
    fn default() -> Self {
        Self {
            timezone: default_timezone(),
            runs: Vec::new(),
            days: default_days(),
            command: default_command(),
            catch_up: false,
            run_timeout_seconds: default_timeout(),
            extra: BTreeMap::new(),
        }
    }
}

impl WatchdogConfig {
    /// Load `watchdog.json`; a missing file yields defaults.
    pub fn load(path: &Path) -> Result<Self, String> {
        if !path.is_file() {
            return Ok(Self::default());
        }
        let text = std::fs::read_to_string(path)
            .map_err(|exc| format!("cannot read {}: {exc}", path.display()))?;
        serde_json::from_str(&text)
            .map_err(|exc| format!("invalid watchdog config {}: {exc}", path.display()))
    }

    /// Save atomically (tmp + rename).
    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|exc| format!("cannot create {}: {exc}", parent.display()))?;
        }
        let text = serde_json::to_string_pretty(self).map_err(|exc| exc.to_string())?;
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, format!("{text}\n"))
            .map_err(|exc| format!("cannot write {}: {exc}", tmp.display()))?;
        std::fs::rename(&tmp, path)
            .map_err(|exc| format!("cannot replace {}: {exc}", path.display()))
    }

    /// Normalized, sorted, unique run times.
    pub fn sorted_runs(&self) -> Vec<String> {
        let mut runs: Vec<String> = self
            .runs
            .iter()
            .filter_map(|raw| normalize_time(raw).ok())
            .collect();
        runs.sort();
        runs.dedup();
        runs
    }

    pub fn active_days(&self) -> Vec<String> {
        DAY_KEYS
            .iter()
            .filter(|day| self.days.iter().any(|d| d.to_lowercase().starts_with(*day)))
            .map(|day| day.to_string())
            .collect()
    }

    pub fn add_run(&mut self, raw: &str) -> Result<String, String> {
        let time = normalize_time(raw)?;
        if !self
            .runs
            .iter()
            .any(|existing| normalize_time(existing).ok().as_deref() == Some(time.as_str()))
        {
            self.runs.push(time.clone());
        }
        self.runs = self.sorted_runs();
        Ok(time)
    }

    pub fn remove_run(&mut self, raw: &str) -> bool {
        let Ok(time) = normalize_time(raw) else {
            return false;
        };
        let before = self.runs.len();
        self.runs
            .retain(|existing| normalize_time(existing).ok().as_deref() != Some(time.as_str()));
        self.runs.len() != before
    }

    pub fn set_day(&mut self, day: &str, enabled: bool) {
        let key = day.to_lowercase();
        let key = DAY_KEYS
            .iter()
            .find(|candidate| key.starts_with(*candidate))
            .map(|candidate| candidate.to_string());
        let Some(key) = key else { return };
        self.days
            .retain(|existing| !existing.to_lowercase().starts_with(&key));
        if enabled {
            self.days.push(key);
        }
    }

    pub fn day_enabled(&self, day: &str) -> bool {
        let key = day.to_lowercase();
        self.days
            .iter()
            .any(|existing| existing.to_lowercase().starts_with(&key))
    }

    /// Earliest configured run strictly after `now`.
    pub fn next_run(&self, now: NaiveDateTime) -> Option<NaiveDateTime> {
        next_run(&self.sorted_runs(), &self.active_days(), now)
    }
}

/// `"8:5"` -> `"08:05"`; rejects impossible times.
pub fn normalize_time(raw: &str) -> Result<String, String> {
    let text = raw.trim();
    let (hour, minute) = text
        .split_once(':')
        .ok_or_else(|| format!("invalid time {raw:?}: use HH:MM"))?;
    let hour: u32 = hour
        .trim()
        .parse()
        .map_err(|_| format!("invalid hour in {raw:?}"))?;
    let minute: u32 = minute
        .trim()
        .parse()
        .map_err(|_| format!("invalid minute in {raw:?}"))?;
    if hour > 23 || minute > 59 {
        return Err(format!("invalid time {raw:?}: expected 00:00-23:59"));
    }
    Ok(format!("{hour:02}:{minute:02}"))
}

fn weekday_index(date: NaiveDate) -> usize {
    date.weekday().num_days_from_monday() as usize
}

/// Earliest run after `now`, scanning up to a full week.
pub fn next_run(runs: &[String], days: &[String], now: NaiveDateTime) -> Option<NaiveDateTime> {
    let times: Vec<NaiveTime> = runs
        .iter()
        .filter_map(|raw| normalize_time(raw).ok())
        .filter_map(|time| NaiveTime::parse_from_str(&format!("{time}:00"), "%H:%M:%S").ok())
        .collect();
    if times.is_empty() {
        return None;
    }
    let enabled: Vec<bool> = (0..7)
        .map(|index| {
            days.iter().any(|day| {
                let day = day.to_lowercase();
                day.starts_with(DAY_KEYS[index])
            })
        })
        .collect();
    let enabled: Vec<bool> = if enabled.iter().any(|flag| *flag) {
        enabled
    } else {
        vec![true; 7]
    };
    for offset in 0..=7i64 {
        let date = (now + Duration::days(offset)).date();
        if !enabled[weekday_index(date)] {
            continue;
        }
        let mut candidates: Vec<NaiveDateTime> = times
            .iter()
            .map(|time| NaiveDateTime::new(date, *time))
            .filter(|candidate| *candidate > now)
            .collect();
        candidates.sort();
        if let Some(first) = candidates.first() {
            return Some(*first);
        }
    }
    None
}

/// Human label for a next run relative to `now`.
pub fn describe_next(next: Option<NaiveDateTime>, now: NaiveDateTime) -> String {
    match next {
        None => "no runs configured".to_string(),
        Some(next) => {
            let wait = next - now;
            let hours = wait.num_hours();
            let minutes = wait.num_minutes() % 60;
            let stamp = next.format("%a %d %b %H:%M").to_string();
            if hours > 0 {
                format!("{stamp} (in {hours}h {minutes}m)")
            } else {
                format!("{stamp} (in {minutes}m)")
            }
        }
    }
}

/// Recommended run times in Europe/Bratislava local time (winter CET
/// reference; the US/EU offset stays 6h in summer too, except the two
/// DST-transition weeks when it shifts by an hour).
///
/// Anchored to market opens across the venues this project trades: HKEX
/// morning open, US overnight/early/core/late sessions under 23/5, and the
/// European cash opens. Times are (HH:MM, why).
pub fn schedule_recommendations() -> Vec<(&'static str, &'static str)> {
    vec![
        ("02:35", "HKEX morning open 09:30 HKT (02:30 local)"),
        ("03:15", "US overnight session 21:00 ET (03:00 local)"),
        (
            "09:05",
            "EU cash open 09:00 (XETRA/Euronext) + LSE 08:00 London",
        ),
        ("10:05", "US early session 04:00 ET (10:00 local)"),
        ("15:35", "US core open 09:30 ET (15:30 local)"),
        (
            "15:50",
            "US opening range complete (09:45 ET) - first ORB entries",
        ),
        ("16:30", "US core mid-session"),
        ("18:45", "US afternoon session"),
        ("22:05", "US late session 16:00 ET (22:00 local)"),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    fn at(y: i32, m: u32, d: u32, h: u32, min: u32) -> NaiveDateTime {
        NaiveDate::from_ymd_opt(y, m, d)
            .unwrap()
            .and_hms_opt(h, min, 0)
            .unwrap()
    }

    #[test]
    fn normalize_time_pads_and_validates() {
        assert_eq!(normalize_time("8:5").unwrap(), "08:05");
        assert_eq!(normalize_time(" 21:00 ").unwrap(), "21:00");
        assert_eq!(normalize_time("00:00").unwrap(), "00:00");
        assert!(normalize_time("24:00").is_err());
        assert!(normalize_time("12:60").is_err());
        assert!(normalize_time("noon").is_err());
        assert!(normalize_time("").is_err());
    }

    #[test]
    fn missing_file_is_default() {
        let dir = std::env::temp_dir().join(format!("wd-default-{}", std::process::id()));
        let cfg = WatchdogConfig::load(&dir.join("nope.json")).unwrap();
        assert!(cfg.runs.is_empty());
        assert_eq!(cfg.command, "run_automated.bat");
        assert_eq!(cfg.run_timeout_seconds, 3600);
        assert_eq!(cfg.active_days(), vec!["mon", "tue", "wed", "thu", "fri"]);
    }

    #[test]
    fn save_preserves_unknown_keys() {
        let dir = std::env::temp_dir().join(format!("wd-save-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("watchdog.json");
        std::fs::write(&path, r#"{"runs":["08:00"],"future_key":{"a":1}}"#).unwrap();

        let mut cfg = WatchdogConfig::load(&path).unwrap();
        cfg.add_run("21:00").unwrap();
        cfg.save(&path).unwrap();

        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("future_key"));
        let reloaded = WatchdogConfig::load(&path).unwrap();
        assert_eq!(reloaded.sorted_runs(), vec!["08:00", "21:00"]);
        assert_eq!(reloaded.extra["future_key"], serde_json::json!({"a": 1}));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn add_and_remove_runs() {
        let mut cfg = WatchdogConfig::default();
        cfg.add_run("21:00").unwrap();
        cfg.add_run("8:0").unwrap();
        cfg.add_run("21:00").unwrap();
        assert_eq!(cfg.sorted_runs(), vec!["08:00", "21:00"]);
        assert!(cfg.remove_run("8:00"));
        assert!(!cfg.remove_run("8:00"));
        assert_eq!(cfg.sorted_runs(), vec!["21:00"]);
        assert!(cfg.add_run("99:99").is_err());
    }

    #[test]
    fn days_toggle() {
        let mut cfg = WatchdogConfig::default();
        assert!(cfg.day_enabled("Mon"));
        cfg.set_day("mon", false);
        assert!(!cfg.day_enabled("mon"));
        assert_eq!(cfg.active_days(), vec!["tue", "wed", "thu", "fri"]);
        cfg.set_day("sat", true);
        assert!(cfg.day_enabled("sat"));
        cfg.set_day("wat", true); // ignored
        assert_eq!(cfg.active_days(), vec!["tue", "wed", "thu", "fri", "sat"]);
    }

    #[test]
    fn next_run_same_day() {
        // Monday 2026-12-07, 07:00 -> 08:00 same day.
        let now = at(2026, 12, 7, 7, 0);
        let runs = vec!["08:00".to_string(), "21:00".to_string()];
        let days = vec!["mon".to_string(), "tue".to_string()];
        assert_eq!(next_run(&runs, &days, now), Some(at(2026, 12, 7, 8, 0)));
    }

    #[test]
    fn next_run_rolls_to_next_day() {
        let now = at(2026, 12, 7, 22, 0); // Monday after the last run
        let runs = vec!["08:00".to_string()];
        let days = vec!["mon".to_string(), "tue".to_string()];
        assert_eq!(next_run(&runs, &days, now), Some(at(2026, 12, 8, 8, 0)));
    }

    #[test]
    fn next_run_skips_weekend() {
        let now = at(2026, 12, 12, 9, 0); // Saturday
        let runs = vec!["08:00".to_string()];
        let days = vec![
            "mon".to_string(),
            "tue".to_string(),
            "wed".to_string(),
            "thu".to_string(),
            "fri".to_string(),
        ];
        assert_eq!(next_run(&runs, &days, now), Some(at(2026, 12, 14, 8, 0)));
    }

    #[test]
    fn next_run_empty_runs_is_none() {
        assert_eq!(
            next_run(&[], &["mon".to_string()], at(2026, 12, 7, 7, 0)),
            None
        );
    }

    #[test]
    fn empty_days_means_every_day() {
        let now = at(2026, 12, 12, 9, 0); // Saturday
        let runs = vec!["08:00".to_string()];
        assert_eq!(next_run(&runs, &[], now), Some(at(2026, 12, 13, 8, 0)));
    }

    #[test]
    fn schedule_recommendations_are_valid_times() {
        let recs = schedule_recommendations();
        assert!(recs.len() >= 5);
        for (time, why) in &recs {
            assert!(normalize_time(time).is_ok(), "{time}");
            assert!(!why.is_empty());
        }
        // Core-open anchored entries must be present.
        assert!(recs.iter().any(|(t, _)| *t == "15:50"));
        assert!(recs.iter().any(|(t, _)| *t == "09:05"));
    }

    #[test]
    fn describe_next_formats_waits() {
        let now = at(2026, 12, 7, 7, 0);
        let text = describe_next(Some(at(2026, 12, 7, 8, 30)), now);
        assert!(text.contains("in 1h 30m"), "{text}");
        let text = describe_next(Some(at(2026, 12, 7, 7, 20)), now);
        assert!(text.contains("in 20m"), "{text}");
        assert_eq!(describe_next(None, now), "no runs configured");
    }
}
