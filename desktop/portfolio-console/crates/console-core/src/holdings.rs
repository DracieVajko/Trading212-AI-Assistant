//! Current positions, parsed from the "Holdings" table of the latest report.
//!
//! The Python assistant writes the broker snapshot as a Markdown table with a
//! header row; columns are looked up by name, so added columns do not break it.

use std::path::Path;

use crate::snapshots::parse_money;

/// One open position in account currency (EUR).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Holding {
    pub ticker: String,
    pub company: String,
    pub quantity: Option<f64>,
    pub value: Option<f64>,
    pub profit: Option<f64>,
    pub profit_pct: Option<f64>,
    pub weight: Option<f64>,
    pub signal: String,
}

/// Positions of the live account (`current`) or the demo account
/// (`current/demo`), largest first. Empty when there is no report yet.
pub fn load(reports_dir: &Path, demo: bool) -> Vec<Holding> {
    let mut dir = reports_dir.join("current");
    if demo {
        dir = dir.join("demo");
    }
    let Ok(text) = std::fs::read_to_string(dir.join("portfolio_analysis.json")) else {
        return Vec::new();
    };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) else {
        return Vec::new();
    };
    value
        .get("snapshot_markdown")
        .and_then(|v| v.as_str())
        .map(parse)
        .unwrap_or_default()
}

fn cells(line: &str) -> Vec<String> {
    line.trim()
        .trim_matches('|')
        .split('|')
        .map(|cell| cell.replace("**", "").trim().to_string())
        .collect()
}

/// Parse the first table that has both `Ticker` and `Market Value` columns.
pub fn parse(markdown: &str) -> Vec<Holding> {
    let mut header: Option<Vec<String>> = None;
    let mut rows = Vec::new();
    for line in markdown.lines() {
        if !line.trim_start().starts_with('|') {
            if header.is_some() {
                break;
            }
            continue;
        }
        let row = cells(line);
        let Some(names) = &header else {
            if row.iter().any(|c| c == "Ticker") && row.iter().any(|c| c == "Market Value") {
                header = Some(row);
            }
            continue;
        };
        if row
            .iter()
            .all(|c| c.chars().all(|ch| matches!(ch, '-' | ':' | ' ')))
        {
            continue;
        }
        let text = |name: &str| {
            names
                .iter()
                .position(|n| n == name)
                .and_then(|i| row.get(i))
                .cloned()
                .unwrap_or_default()
        };
        let number = |name: &str| parse_money(&text(name).replace('%', ""));
        let ticker = text("Ticker");
        let is_total = ticker.is_empty() || ticker.to_lowercase().starts_with("total");
        if is_total {
            continue;
        }
        rows.push(Holding {
            ticker,
            company: text("Company"),
            quantity: number("Qty"),
            value: number("Market Value"),
            profit: number("Total P&L").or_else(|| number("Unrealized P&L")),
            profit_pct: number("P&L %"),
            weight: number("Weight"),
            signal: text("Canonical Signal"),
        });
    }
    rows.sort_by(|a, b| {
        b.value
            .unwrap_or(0.0)
            .total_cmp(&a.value.unwrap_or(0.0))
            .then_with(|| a.ticker.cmp(&b.ticker))
    });
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    const TABLE: &str = "## Holdings\n\n| Ticker | Company | Qty | Market Value | Total P&L | P&L % | Weight | Canonical Signal |\n|---|---|---:|---:|---:|---:|---:|---|\n| AAA | Alpha | 2.5 | €1,200.50 | -€20.10 | -1.65% | 40.0% | HOLD |\n| **BBB** | Beta | 1 | €1,800.00 | +€90.00 | +5.26% | 60.0% | BUY |\n| Total | | | €3,000.50 | | | | |\n\n| Other | Table |\n|---|---|\n| x | y |\n";

    #[test]
    fn parses_by_column_name_and_sorts_by_value() {
        let rows = parse(TABLE);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].ticker, "BBB");
        assert_eq!(rows[0].profit, Some(90.0));
        assert_eq!(rows[1].value, Some(1200.5));
        assert_eq!(rows[1].profit, Some(-20.1));
        assert_eq!(rows[1].profit_pct, Some(-1.65));
        assert_eq!(rows[1].signal, "HOLD");
    }

    #[test]
    fn missing_table_is_empty() {
        assert!(parse("# nothing here").is_empty());
        assert!(load(Path::new("/does/not/exist"), false).is_empty());
    }
}
