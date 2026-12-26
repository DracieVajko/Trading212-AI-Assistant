//! Renders the real pages with invented data, without opening a window.
//!
//! `cargo test -p console-app` checks behaviour. With `CONSOLE_SHOTS=<folder>`
//! the `pictures` test also writes a PNG of every page (needs a GPU driver).

use console_core::config::{load_json, save_json};
use egui_kittest::{kittest::Queryable, Harness};
use serde_json::json;

use super::*;

/// The palette and language are process-wide, so page tests run one by one.
static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());

struct Fixture(PathBuf);

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn report(value: f64, at: &str) -> Value {
    let positions = [
        ("NVDA", "NVIDIA Corporation", 4.0, 0.31, 18.2, "HOLD"),
        ("VWCE.DE", "Vanguard FTSE All-World", 20.0, 0.27, 9.4, "BUY"),
        ("ASML.AS", "ASML Holding", 1.2, 0.17, -3.1, "HOLD"),
        ("AAPL", "Apple Inc.", 3.5, 0.11, 4.8, "HOLD"),
        ("SAP.DE", "SAP SE", 2.0, 0.07, -1.2, "WATCH"),
        ("AMD", "Advanced Micro Devices", 2.5, 0.04, 22.9, "TRIM"),
        ("RWE.DE", "RWE AG", 6.0, 0.03, 0.0, "HOLD"),
    ];
    let rows: String = positions
        .iter()
        .map(|(ticker, name, qty, share, pct, signal)| {
            let worth = value * share;
            let profit = worth * pct / 100.0;
            format!("| {ticker} | {name} | {qty} | €{worth:.2} | €{profit:.2} | {pct:.2}% | {:.1}% | {signal} |\n", share * 100.0)
        })
        .collect();
    json!({
        "brief_generated_at": at,
        "account_performance": {"net_deposits_status": "VERIFIED", "net_deposits_eur": 7900.0, "total_deposits_eur": 8500.0, "total_withdrawals_eur": 600.0},
        "snapshot_markdown": format!("| Metric | Value |\n|---|---:|\n| Broker total equity | €{value:.2} |\n\n## Holdings\n| Ticker | Company | Qty | Market Value | Total P&L | P&L % | Weight | Canonical Signal |\n|---|---|---:|---:|---:|---:|---:|---|\n{rows}"),
        "recent_news": {"SPY": [
            {"title": "Example: chip makers lead a quiet session in Europe", "url": "https://example.com/1", "source": "Example News", "published_dt": "2026-12-24T09:30:00+00:00"},
            {"title": "Example: central bank leaves rates unchanged and says it will watch inflation closely in the coming months", "url": "https://example.com/2", "source": "Example Wire", "published_dt": "2026-12-23T14:05:00+00:00"}
        ]}
    })
}

/// A program folder with invented accounts, reports and settings.
fn fixture(name: &str) -> Fixture {
    let root = std::env::temp_dir().join(format!("console-ui-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let write = |path: &str, text: String| {
        let path = root.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    write(
        "portfolio_config.json",
        json!({"settings": {
            "language": "English", "provider": "auto", "execution_mode": "auto",
            "decision_model": "example/decision-model", "writer_model": "example/writer-model",
            "watchlist": ["AAPL", "NVDA", "ASML.AS"],
            "day_trader": {"execution": {"enabled": true, "demo_enabled": true, "live_enabled": false, "max_order_eur": 50.0, "max_daily_orders": 2}}
        }})
        .to_string(),
    );
    write(
        "watchdog.json",
        json!({"timezone": "Europe/Bratislava", "runs": ["09:00", "15:30"], "days": ["mon", "tue", "wed", "thu", "fri"], "command": "run.bat automated", "run_timeout_seconds": 3600, "catch_up": false}).to_string(),
    );
    write("api.env", "TRADING212_API_KEY=example\n".to_string());
    write("scripts/watchdog.py", String::new());
    let now = chrono::Local::now();
    for day in 0..40i64 {
        let at = (now - chrono::Duration::days(40 - day)).to_rfc3339();
        let wave = (day as f64 * 0.7).sin() * 90.0 + (day as f64 * 1.9).cos() * 45.0;
        let live = 8200.0 + day as f64 * 21.0 + wave;
        let demo = 50_000.0 - day as f64 * 12.0 + wave * 6.0;
        write(
            &format!("reports/archive/r{day}/portfolio_analysis.json"),
            {
                let mut live = report(live, &at);
                if day < 25 {
                    live["account_performance"]["net_deposits_eur"] = json!(7500.0);
                }
                live.to_string()
            },
        );
        write(
            &format!("reports/archive/r{day}-demo/portfolio_analysis.json"),
            report(demo, &at).to_string(),
        );
    }
    write(
        "reports/current/portfolio_analysis.json",
        report(9120.4, &now.to_rfc3339()).to_string(),
    );
    write(
        "reports/current/demo/portfolio_analysis.json",
        report(49_310.2, &now.to_rfc3339()).to_string(),
    );
    let brief = "# Summary\n\nThe account is **stable**. Two positions need attention.\n\n## Decisions\n\n| Position | Decision | Reason |\n|---|---|---|\n| NVDA | HOLD | Large share, trend intact |\n| AMD | TRIM | Target reached |\n\n- Cash covers the planned order\n- No earnings this week\n";
    write(
        "reports/current/portfolio_decision_brief.md",
        brief.to_string(),
    );
    write("reports/digest/2026-12-24.md", brief.to_string());
    Fixture(root)
}

fn open<'a>(
    fixture: &Fixture,
    size: [f32; 2],
    change: impl FnOnce(&mut AppSettings) + 'a,
) -> Harness<'a, ConsoleApp> {
    let paths = RepoPaths::new(&fixture.0);
    let mut settings = AppSettings {
        show_tray_icon: false,
        theme: "dark".into(),
        language: "en".into(),
        equity_range: "1M".into(),
        ..Default::default()
    };
    change(&mut settings);
    let mut builder = Harness::builder().with_size(size);
    if std::env::var_os("CONSOLE_SHOTS").is_some() {
        builder = builder.wgpu();
    }
    let mut harness = builder.build_eframe(|cc| {
        let mut app = ConsoleApp::new(cc, paths, settings, StartupMode::Normal);
        app.python = PythonState::Ready;
        app
    });
    harness.run_steps(4);
    harness
}

const PAGES: [Tab; 8] = [
    Tab::Dashboard,
    Tab::Portfolio,
    Tab::Runs,
    Tab::News,
    Tab::Schedule,
    Tab::Tools,
    Tab::Config,
    Tab::System,
];

#[test]
fn setting_changes_survive_the_next_frames_and_are_saved() {
    let _guard = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let files = fixture("save");
    let mut app = open(&files, [1200.0, 1600.0], |_| {});
    app.state_mut().tab = Tab::Config;
    app.run_steps(4);
    app.get_by_role_and_label(egui::accesskit::Role::Switch, "Demo account")
        .click();
    app.run_steps(12);
    assert!(app.state().config_dirty, "the change must stay visible");
    app.get_by_label("Save").click();
    app.run_steps(4);
    let saved = load_json(&files.0.join("portfolio_config.json")).unwrap();
    let demo = core_config::get_path(&saved, "settings.day_trader.execution.demo_enabled");
    assert_eq!(demo, Some(&Value::Bool(false)));
    let cap = core_config::get_path(&saved, "settings.day_trader.execution.max_order_eur");
    assert_eq!(
        cap,
        Some(&json!(50.0)),
        "untouched values stay as they were"
    );
}

#[test]
fn live_trading_needs_a_confirmation() {
    let _guard = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let files = fixture("live");
    let mut app = open(&files, [1200.0, 1600.0], |_| {});
    app.state_mut().tab = Tab::Config;
    app.run_steps(4);
    let live = "settings.day_trader.execution.live_enabled";
    let label = "Live account (real money)";
    for (button, expected) in [("Cancel", false), ("Turn on", true)] {
        app.get_by_role_and_label(egui::accesskit::Role::Switch, label)
            .click();
        app.run_steps(4);
        assert_eq!(
            core_config::get_path(&app.state().config, live),
            Some(&json!(false))
        );
        app.get_by_label(button).click();
        app.run_steps(4);
        assert_eq!(
            core_config::get_path(&app.state().config, live),
            Some(&json!(expected))
        );
    }
}

#[test]
fn a_damaged_settings_file_is_never_overwritten() {
    let _guard = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let files = fixture("damaged");
    let file = files.0.join("portfolio_config.json");
    std::fs::write(&file, "{ broken").unwrap();
    let mut app = open(&files, [1200.0, 900.0], |_| {});
    app.state_mut().tab = Tab::Config;
    app.run_steps(4);
    assert!(app.state().config_error.is_some());
    assert!(app.query_by_label("Save").is_none());
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "{ broken");
}

#[test]
fn older_console_settings_still_load() {
    let files = fixture("older");
    let paths = RepoPaths::new(&files.0);
    save_json(
        &paths.console_settings(),
        &json!({"widgets": ["equity", "log"], "close_to_tray": false}),
    )
    .unwrap();
    let settings = AppSettings::load(&paths);
    assert_eq!(settings.widgets, ["equity", "holdings", "log"]);
    assert!(!settings.close_to_tray);
    assert_eq!(settings.theme, "system");
}

#[test]
fn every_text_has_a_slovak_translation() {
    let _guard = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let files = fixture("slovak");
    crate::i18n::MISSING.lock().unwrap().clear();
    let mut app = open(&files, [1200.0, 900.0], |s| {
        s.language = "sk".into();
        s.widgets = WIDGETS.iter().map(|(id, _)| id.to_string()).collect();
    });
    for page in PAGES {
        app.state_mut().tab = page;
        app.run_steps(3);
    }
    // Names, numbers and file names are the same in every language.
    let same = [
        "Trading 212",
        "LM Studio",
        "Ollama",
        "Unsloth Desktop",
        "llama.cpp",
        "OpenRouter",
        "Gemini",
        "Groq",
        "OmniRoute",
        "OpenCode Zen",
        "Slovenčina",
        "Python 3.12",
    ];
    let missing: Vec<String> = crate::i18n::MISSING
        .lock()
        .unwrap()
        .iter()
        .filter(|text| {
            !same.contains(&text.as_str())
                && text.chars().any(char::is_alphabetic)
                && !text.contains(".json")
                && !secrets::KNOWN_KEYS.iter().any(|(_, label)| label == text)
        })
        // Texts that were already translated before reaching a widget.
        .filter(|text| text.is_ascii() && text.contains(char::is_whitespace))
        .cloned()
        .collect();
    crate::i18n::select("en");
    assert!(missing.is_empty(), "not translated: {missing:#?}");
}

/// WCAG contrast of every text colour on the surfaces it is used on.
#[test]
fn colours_are_readable_in_every_theme() {
    let _guard = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let luminance = |c: Color32| {
        let one = |v: u8| {
            let v = v as f64 / 255.0;
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * one(c.r()) + 0.7152 * one(c.g()) + 0.0722 * one(c.b())
    };
    let contrast = |a: Color32, b: Color32| {
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    };
    for dark in [true, false] {
        for (accent, ..) in theme::ACCENTS {
            theme::select(dark, accent, false);
            for (name, text) in [
                ("ink", theme::ink()),
                ("ink_soft", theme::ink_soft()),
                ("muted", theme::muted()),
                ("ok", theme::ok()),
                ("warn", theme::warn()),
                ("err", theme::err()),
                ("accent", theme::accent()),
            ] {
                for back in [
                    theme::bg(),
                    theme::sidebar_bg(),
                    theme::surface(),
                    theme::surface_alt(),
                ] {
                    let ratio = contrast(text, back);
                    assert!(ratio >= 4.5, "{name}/{accent} dark={dark}: {ratio:.2}");
                }
            }
            let ratio = contrast(theme::on_accent(), theme::accent());
            assert!(ratio >= 4.5, "on_accent/{accent} dark={dark}: {ratio:.2}");
        }
    }
    theme::select(true, "emerald", false);
}

#[test]
fn pictures() {
    let Some(folder) = std::env::var_os("CONSOLE_SHOTS").map(PathBuf::from) else {
        return;
    };
    let _guard = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    std::fs::create_dir_all(&folder).unwrap();
    let files = fixture("pictures");
    for (look, language, size) in [
        ("dark", "en", [1220.0, 800.0]),
        ("light", "sk", [1220.0, 800.0]),
        ("light", "en", [660.0, 800.0]),
    ] {
        let mut app = open(&files, size, |s| {
            s.theme = look.into();
            s.language = language.into();
        });
        for page in PAGES {
            app.state_mut().tab = page;
            if page == Tab::Runs {
                let file = files.0.join("reports/current/portfolio_decision_brief.md");
                app.state_mut().open_preview(file);
            }
            app.run_steps(6);
            let image = app.render().expect("render");
            let name = format!("{look}-{language}-{}-{}.png", size[0], page.label());
            image.save(folder.join(name)).unwrap();
        }
    }
}
