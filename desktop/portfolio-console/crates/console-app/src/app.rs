//! The egui front end: sidebar navigation, dashboard widgets, portfolio
//! charts, runs/news browser, configuration, schedule, tools and system
//! settings (tray, startup, launcher).

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::Duration;

use console_core::autostart::{AutostartSpec, EntryState, StartupMode};
use console_core::config::{self as core_config, BrokerConfig, RepoPaths};
use console_core::news;
use console_core::python::{self, Launcher};
use console_core::rules;
use console_core::runs::{self, RunEntry, RunKind};
use console_core::schedule::{self, WatchdogConfig, DAY_KEYS};
use console_core::secrets::{self, KeyStatus};
use console_core::snapshots::{EquityRange, PortfolioSeries, SeriesStats};
use console_core::training::{self, TrainingPack};
use eframe::egui::{self, Align2, Color32, FontId, RichText};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::charts;
use crate::theme;
use crate::tray::{self, Tray, TrayAction};

pub const APP_NAME: &str = "Portfolio Console";
const PREVIEW_LIMIT_BYTES: u64 = 400_000;
const TOOL_OUTPUT_LIMIT: usize = 120_000;

/// Dashboard widgets: id and label. Order/visibility live in the settings file.
pub const WIDGETS: &[(&str, &str)] = &[
    ("equity", "Portfolio value"),
    ("account", "Account & limits"),
    ("watchdog", "Watchdog"),
    ("activity", "Run activity"),
    ("digest", "Latest digest"),
    ("log", "Watchdog log"),
];

pub fn default_widgets() -> Vec<String> {
    WIDGETS.iter().map(|(id, _)| (*id).to_string()).collect()
}

fn widget_label(id: &str) -> &'static str {
    WIDGETS
        .iter()
        .find(|(known, _)| *known == id)
        .map(|(_, label)| *label)
        .unwrap_or("Widget")
}

fn default_launcher() -> String {
    Launcher::default_for(python::Platform::current()).display()
}

fn default_mode_label() -> String {
    StartupMode::Normal.label().to_string()
}

fn default_true() -> bool {
    true
}

fn default_range() -> String {
    EquityRange::All.label().to_string()
}

fn range_from_label(label: &str) -> EquityRange {
    EquityRange::ALL
        .iter()
        .copied()
        .find(|range| range.label() == label)
        .unwrap_or(EquityRange::All)
}

fn mode_description(mode: StartupMode) -> &'static str {
    match mode {
        StartupMode::Normal => "Open the main window",
        StartupMode::Maximized => "Open full screen",
        StartupMode::Minimized => "Taskbar button only",
        StartupMode::Tray => "Hidden, tray icon visible",
    }
}

/// Machine-local settings for the console itself (gitignored file).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AppSettings {
    #[serde(default = "default_launcher")]
    pub python_launcher: String,
    #[serde(default = "default_mode_label")]
    pub startup_mode: String,
    /// Dashboard widget order; hidden widgets are simply absent.
    #[serde(default = "default_widgets")]
    pub widgets: Vec<String>,
    /// Hide the window to the tray instead of quitting on close.
    #[serde(default = "default_true")]
    pub close_to_tray: bool,
    /// Show the system tray icon (takes effect when supported).
    #[serde(default = "default_true")]
    pub show_tray_icon: bool,
    /// Last selected equity-chart range (1D / 1W / 1M / 6M / 1Y / YTD / MAX).
    #[serde(default = "default_range")]
    pub equity_range: String,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            python_launcher: default_launcher(),
            startup_mode: default_mode_label(),
            widgets: default_widgets(),
            close_to_tray: true,
            show_tray_icon: true,
            equity_range: default_range(),
        }
    }
}

impl AppSettings {
    pub fn mode(&self) -> StartupMode {
        StartupMode::from_label(&self.startup_mode).unwrap_or(StartupMode::Normal)
    }

    pub fn range(&self) -> EquityRange {
        range_from_label(&self.equity_range)
    }

    pub fn load(paths: &RepoPaths) -> Self {
        let path = paths.console_settings();
        let Ok(value) = core_config::load_json(&path) else {
            return Self::default();
        };
        serde_json::from_value(value).unwrap_or_default()
    }

    pub fn save(&self, paths: &RepoPaths) -> Result<(), String> {
        let value = serde_json::to_value(self).map_err(|exc| exc.to_string())?;
        core_config::save_json(&paths.console_settings(), &value)
    }
}

/// Recursive editor for a JSON tree. Returns true when a value changed.
fn json_editor(ui: &mut egui::Ui, value: &mut Value, path: &str, depth: usize) -> bool {
    let mut changed = false;
    match value {
        Value::Bool(flag) => {
            ui.horizontal(|ui| {
                changed |= theme::switch(ui, flag).changed();
                ui.label(leaf_label(path));
            });
        }
        Value::Number(number) => {
            ui.horizontal(|ui| {
                ui.label(leaf_label(path));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if let Some(int) = number.as_i64() {
                        let mut edited = int;
                        if ui
                            .add(egui::DragValue::new(&mut edited).speed(1.0))
                            .changed()
                        {
                            *number = edited.into();
                            changed = true;
                        }
                    } else if let Some(float) = number.as_f64() {
                        let mut edited = float;
                        if ui
                            .add(egui::DragValue::new(&mut edited).speed(0.1))
                            .changed()
                        {
                            if let Some(new_number) = serde_json::Number::from_f64(edited) {
                                *number = new_number;
                            }
                            changed = true;
                        }
                    }
                });
            });
        }
        Value::String(text) => {
            ui.horizontal(|ui| {
                ui.label(leaf_label(path));
                let mut edit = egui::TextEdit::singleline(text)
                    .desired_width(220.0)
                    .background_color(theme::INPUT_BG);
                if looks_secret(path) {
                    edit = edit.password(true);
                }
                changed |= ui.add(edit).changed();
            });
        }
        Value::Array(items) => {
            if items.iter().all(|item| item.is_string()) {
                ui.horizontal(|ui| {
                    ui.label(leaf_label(path));
                    let mut joined: String = items
                        .iter()
                        .filter_map(|item| item.as_str())
                        .collect::<Vec<_>>()
                        .join(", ");
                    if ui
                        .add(
                            egui::TextEdit::singleline(&mut joined)
                                .desired_width(220.0)
                                .background_color(theme::INPUT_BG),
                        )
                        .changed()
                    {
                        *items = joined
                            .split(',')
                            .map(str::trim)
                            .filter(|part| !part.is_empty())
                            .map(|part| Value::String(part.to_string()))
                            .collect();
                        changed = true;
                    }
                });
            } else {
                ui.label(leaf_label(path));
                let mut text = serde_json::to_string_pretty(&items).unwrap_or_default();
                let response = ui.add(
                    egui::TextEdit::multiline(&mut text)
                        .code_editor()
                        .desired_rows(5)
                        .desired_width(f32::INFINITY),
                );
                if response.changed() {
                    if let Ok(Value::Array(parsed)) = serde_json::from_str::<Value>(&text) {
                        *items = parsed;
                        changed = true;
                    }
                }
            }
        }
        Value::Object(map) => {
            egui::CollapsingHeader::new(leaf_label(path))
                .id_salt(path)
                .default_open(depth < 2)
                .show(ui, |ui| {
                    for (key, child) in map.iter_mut() {
                        let child_label = if depth == 0 {
                            key.clone()
                        } else {
                            format!("{path}.{key}")
                        };
                        changed |= json_editor(ui, child, &child_label, depth + 1);
                    }
                });
        }
        Value::Null => {
            ui.label(
                RichText::new(format!("{}: null", leaf_label(path)))
                    .size(11.0)
                    .color(theme::MUTED),
            );
        }
    }
    changed
}

fn leaf_label(path: &str) -> String {
    let last = path.rsplit('.').next().unwrap_or(path).replace('_', " ");
    let mut chars = last.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => last,
    }
}

fn looks_secret(path: &str) -> bool {
    let last = path.rsplit('.').next().unwrap_or(path).to_lowercase();
    last.contains("secret")
        || last.contains("password")
        || last.contains("token")
        || last.ends_with("_key")
        || last == "key"
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tab {
    Dashboard,
    Portfolio,
    Runs,
    News,
    Schedule,
    Tools,
    Config,
    System,
}

impl Tab {
    fn label(self) -> &'static str {
        match self {
            Tab::Dashboard => "Dashboard",
            Tab::Portfolio => "Portfolio",
            Tab::Runs => "Runs",
            Tab::News => "News",
            Tab::Schedule => "Schedule",
            Tab::Tools => "Tools",
            Tab::Config => "Config",
            Tab::System => "System",
        }
    }

    fn subtitle(self) -> &'static str {
        match self {
            Tab::Dashboard => "Portfolio health, watchdog and latest runs at a glance",
            Tab::Portfolio => "Equity history for live and demo accounts",
            Tab::Runs => "Browse and preview every report artifact",
            Tab::News => "News context artifacts from the latest runs",
            Tab::Schedule => "Watchdog runs, active days and timing",
            Tab::Tools => "Rules, training packs, data backfill and command output",
            Tab::Config => "Broker, execution, strategy, API keys and every setting",
            Tab::System => "Startup, system tray, launcher and console paths",
        }
    }

    fn icon(self) -> theme::IconKind {
        match self {
            Tab::Dashboard => theme::IconKind::Dashboard,
            Tab::Portfolio => theme::IconKind::Portfolio,
            Tab::Runs => theme::IconKind::Runs,
            Tab::News => theme::IconKind::News,
            Tab::Schedule => theme::IconKind::Schedule,
            Tab::Tools => theme::IconKind::Tools,
            Tab::Config => theme::IconKind::Config,
            Tab::System => theme::IconKind::System,
        }
    }
}

/// One background command whose captured output arrives over a channel.
struct ToolJob {
    label: String,
    rx: Receiver<Result<String, String>>,
}

struct SummaryStat {
    label: &'static str,
    value: String,
    sub: String,
    sub_color: Color32,
}

pub struct ConsoleApp {
    paths: RepoPaths,
    settings: AppSettings,
    startup_mode: StartupMode,
    tab: Tab,
    first_frame: bool,

    tray: Option<Tray>,
    tray_error: Option<String>,
    hidden: bool,
    allow_close: bool,

    config: Value,
    watchdog: WatchdogConfig,
    runs: Vec<RunEntry>,
    kind_filter: Option<RunKind>,
    run_query: String,
    selected_run: Option<PathBuf>,
    preview: String,
    preview_truncated: bool,

    new_time: String,
    autostart_enabled: bool,
    autostart_state: EntryState,
    launcher_state: EntryState,
    status: String,

    news: Vec<RunEntry>,
    packs: Vec<TrainingPack>,
    rules_editor: String,
    rules_status: String,
    tool_output: String,
    tool_job: Option<ToolJob>,
    backfill_start: String,
    backfill_symbols: String,
    backfill_universe: bool,
    series: PortfolioSeries,
    secrets_status: Vec<KeyStatus>,
    secret_inputs: std::collections::BTreeMap<String, String>,
    secrets_path: PathBuf,
    config_filter: String,
    config_dirty: bool,
    new_ticker: String,
    equity_range: EquityRange,
}

impl ConsoleApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        paths: RepoPaths,
        settings: AppSettings,
        startup_mode: StartupMode,
    ) -> Self {
        theme::install(&cc.egui_ctx);

        let root = paths
            .root()
            .canonicalize()
            .unwrap_or_else(|_| paths.root().to_path_buf());
        let launch_spec =
            AutostartSpec::new(APP_NAME, python::current_exe(), root, settings.mode());
        let autostart_enabled = launch_spec.is_enabled();
        let autostart_state = launch_spec.state();
        let launcher_state = launch_spec.launcher_state();

        let mut tray = None;
        let mut tray_error = None;
        if settings.show_tray_icon && tray::supported() {
            let repaint_ctx = cc.egui_ctx.clone();
            match Tray::new(move || repaint_ctx.request_repaint()) {
                Ok(icon) => tray = Some(icon),
                Err(exc) => tray_error = Some(exc),
            }
        } else if !tray::supported() {
            tray_error = Some("system tray is not available in this platform build".to_string());
        }

        let equity_range = settings.range();
        let backfill_start = (chrono::Local::now().date_naive() - chrono::Duration::days(30))
            .format("%Y-%m-%d")
            .to_string();

        let mut app = Self {
            paths,
            settings,
            startup_mode,
            tab: Tab::Dashboard,
            first_frame: true,
            tray,
            tray_error,
            hidden: false,
            allow_close: false,
            config: Value::Object(Default::default()),
            watchdog: WatchdogConfig::default(),
            runs: Vec::new(),
            kind_filter: None,
            run_query: String::new(),
            selected_run: None,
            preview: String::new(),
            preview_truncated: false,
            new_time: String::from("08:00"),
            autostart_enabled,
            autostart_state,
            launcher_state,
            status: String::new(),
            news: Vec::new(),
            packs: Vec::new(),
            rules_editor: String::new(),
            rules_status: String::new(),
            tool_output: String::new(),
            tool_job: None,
            backfill_start,
            backfill_symbols: String::new(),
            backfill_universe: true,
            series: PortfolioSeries::default(),
            secrets_status: Vec::new(),
            secret_inputs: std::collections::BTreeMap::new(),
            secrets_path: PathBuf::new(),
            config_filter: String::new(),
            config_dirty: false,
            new_ticker: String::new(),
            equity_range,
        };
        app.secrets_path = secrets::secrets_path(app.paths.root());
        app.secret_inputs = secrets::KNOWN_KEYS
            .iter()
            .map(|(key, _)| ((*key).to_string(), String::new()))
            .collect();
        app.reload_config();
        app.reload_watchdog();
        app.reload_runs();
        app.reload_series();
        app.reload_secrets();
        app.reload_packs();
        app.reload_news();
        app.reload_rules();
        app.status = format!("Repository: {}", app.paths.root().display());
        app
    }

    // ------------------------------------------------------------ data loads
    fn reload_config(&mut self) {
        match core_config::load_json(&self.paths.config_file()) {
            Ok(value) => {
                self.config = value;
                self.config_dirty = false;
            }
            Err(exc) => self.status = exc,
        }
    }

    fn reload_watchdog(&mut self) {
        match WatchdogConfig::load(&self.paths.watchdog_file()) {
            Ok(value) => self.watchdog = value,
            Err(exc) => self.status = exc,
        }
    }

    fn reload_runs(&mut self) {
        self.runs = runs::scan_reports(&self.paths.reports_dir(), 300);
    }

    fn reload_series(&mut self) {
        self.series = snapshots_load(&self.paths.reports_dir());
    }

    fn reload_secrets(&mut self) {
        self.secrets_status = secrets::status(&self.secrets_path);
    }

    fn reload_packs(&mut self) {
        self.packs = training::list_packs(&self.paths.training_pack_dir());
    }

    fn reload_news(&mut self) {
        self.news = news::scan_news(&self.paths.reports_dir(), 200);
    }

    fn reload_rules(&mut self) {
        match rules::load_text(&self.paths.custom_rules_file()) {
            Ok(text) => {
                self.rules_editor = text;
                self.rules_status.clear();
            }
            Err(exc) => self.rules_status = exc,
        }
    }

    fn open_preview(&mut self, path: PathBuf) {
        match runs::preview(&path, PREVIEW_LIMIT_BYTES) {
            Ok((text, truncated)) => {
                self.selected_run = Some(path);
                self.preview = text;
                self.preview_truncated = truncated;
            }
            Err(exc) => self.status = exc,
        }
    }

    // ------------------------------------------------------- config helpers
    fn path_string(&self, path: &str) -> String {
        core_config::get_path(&self.config, path)
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string()
    }

    fn path_f64(&self, path: &str, default: f64) -> f64 {
        core_config::get_path(&self.config, path)
            .and_then(Value::as_f64)
            .unwrap_or(default)
    }

    fn set_value(&mut self, path: &str, value: Value) {
        core_config::set_path(&mut self.config, path, value);
        self.config_dirty = true;
    }

    fn save_config(&mut self, broker: &BrokerConfig) {
        let mut value = self.config.clone();
        core_config::set_path(
            &mut value,
            "settings.broker",
            Value::String(broker.broker.clone()),
        );
        core_config::set_path(
            &mut value,
            "settings.broker_environment",
            Value::String(broker.environment.clone()),
        );
        if let Some(flag) = broker.demo_enabled {
            core_config::set_path(
                &mut value,
                "settings.day_trader.execution.demo_enabled",
                Value::Bool(flag),
            );
        }
        if let Some(flag) = broker.live_enabled {
            core_config::set_path(
                &mut value,
                "settings.day_trader.execution.live_enabled",
                Value::Bool(flag),
            );
        }
        if let Some(cap) = broker.max_order_eur {
            core_config::set_path(
                &mut value,
                "settings.day_trader.execution.max_order_eur",
                serde_json::json!(cap),
            );
        }
        if let Some(cap) = broker.max_sell_eur {
            core_config::set_path(
                &mut value,
                "settings.day_trader.execution.max_sell_eur",
                serde_json::json!(cap),
            );
        }
        // Keep any extra execution edits made in the structured card.
        for path in [
            "settings.day_trader.execution.min_order_eur",
            "settings.day_trader.execution.max_daily_orders",
            "settings.day_trader.execution.max_sell_pct_of_position",
        ] {
            if let Some(extra) = core_config::get_path(&self.config, path).cloned() {
                core_config::set_path(&mut value, path, extra);
            }
        }
        match core_config::save_json(&self.paths.config_file(), &value) {
            Ok(()) => {
                self.config = value;
                self.config_dirty = false;
                self.status = "Config saved".to_string();
            }
            Err(exc) => self.status = exc,
        }
    }

    fn save_watchdog(&mut self) {
        match self.watchdog.save(&self.paths.watchdog_file()) {
            Ok(()) => self.status = "Schedule saved".to_string(),
            Err(exc) => self.status = exc,
        }
    }

    // ------------------------------------------------------ process control
    fn spawn_watchdog(&mut self, action: &str, wait: bool) {
        let launcher = Launcher::parse(&self.settings.python_launcher);
        let command = launcher.watchdog_command(&self.paths.watchdog_script(), action);
        let (program, args) = command.split_first().expect("launcher command");
        let mut process = Command::new(program);
        process.args(args).current_dir(self.paths.root());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            process.creation_flags(CREATE_NO_WINDOW);
        }
        if wait {
            match process.output() {
                Ok(output) => {
                    let text = format!(
                        "{}{}",
                        String::from_utf8_lossy(&output.stdout),
                        String::from_utf8_lossy(&output.stderr)
                    );
                    self.status = text.trim().to_string();
                }
                Err(exc) => self.status = format!("watchdog {action} failed: {exc}"),
            }
        } else {
            match process.spawn() {
                Ok(_) => self.status = format!("watchdog {action} launched"),
                Err(exc) => self.status = format!("watchdog {action} failed: {exc}"),
            }
        }
    }

    // ------------------------------------------------------- background tools
    /// Run `command` off the UI thread; its output is picked up by `poll_tool`.
    fn start_tool(&mut self, label: &str, command: Vec<String>) {
        if self.tool_job.is_some() {
            self.push_tool_output("(a tool command is already running - wait for it)");
            return;
        }
        let Some((program, args)) = command.split_first() else {
            return;
        };
        let program = program.clone();
        let args: Vec<String> = args.to_vec();
        let root = self.paths.root().to_path_buf();
        let shown = command.join(" ");
        let thread_shown = shown.clone();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let mut process = Command::new(program);
            process.args(args).current_dir(root);
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                const CREATE_NO_WINDOW: u32 = 0x0800_0000;
                process.creation_flags(CREATE_NO_WINDOW);
            }
            let result = match process.output() {
                Ok(output) => {
                    let mut text = String::from_utf8_lossy(&output.stdout).to_string();
                    let stderr = String::from_utf8_lossy(&output.stderr);
                    if !stderr.trim().is_empty() {
                        if !text.is_empty() && !text.ends_with('\n') {
                            text.push('\n');
                        }
                        text.push_str(&stderr);
                    }
                    if !output.status.success() {
                        text.push_str(&format!(
                            "\n[exit code {}]",
                            output.status.code().unwrap_or(-1)
                        ));
                    }
                    if text.trim().is_empty() {
                        text = "(no output)".to_string();
                    }
                    Ok(text)
                }
                Err(exc) => Err(format!("failed to start {thread_shown}: {exc}")),
            };
            let _ = tx.send(result);
        });
        self.push_tool_output(&format!("$ {shown}"));
        self.status = format!("{label}: running");
        self.tool_job = Some(ToolJob {
            label: label.to_string(),
            rx,
        });
    }

    /// Drain a finished background command (never blocks the UI).
    fn poll_tool(&mut self, ctx: &egui::Context) {
        let Some(job) = self.tool_job.take() else {
            return;
        };
        let result = match job.rx.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => {
                self.tool_job = Some(job);
                ctx.request_repaint_after(Duration::from_millis(150));
                return;
            }
            Err(TryRecvError::Disconnected) => Err("(command ended without output)".to_string()),
        };
        match result {
            Ok(text) => self.push_tool_output(&text),
            Err(exc) => self.push_tool_output(&exc),
        }
        self.push_tool_output(&format!("[{} finished]", job.label));
        self.status = format!("{} finished", job.label);
        self.reload_packs();
        self.reload_runs();
    }

    /// Append text to the shared tool output, keeping the newest part.
    fn push_tool_output(&mut self, text: &str) {
        if !self.tool_output.is_empty() && !self.tool_output.ends_with('\n') {
            self.tool_output.push('\n');
        }
        self.tool_output.push_str(text);
        if !self.tool_output.ends_with('\n') {
            self.tool_output.push('\n');
        }
        if self.tool_output.len() > TOOL_OUTPUT_LIMIT {
            let mut cut = self.tool_output.len() - TOOL_OUTPUT_LIMIT;
            while !self.tool_output.is_char_boundary(cut) {
                cut += 1;
            }
            self.tool_output.drain(..cut);
        }
    }

    // ------------------------------------------------------------- tray glue
    fn show_window(&mut self, ctx: &egui::Context) {
        self.hidden = false;
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
    }

    fn hide_window(&mut self, ctx: &egui::Context) {
        if self.tray.is_some() {
            self.hidden = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            self.status = "Minimized to tray - use the tray icon to reopen".to_string();
        } else {
            self.status = "System tray is unavailable - window stays open".to_string();
        }
    }

    fn poll_tray(&mut self, ctx: &egui::Context) {
        let mut actions = Vec::new();
        if let Some(icon) = &self.tray {
            while let Some(action) = icon.try_recv() {
                actions.push(action);
            }
        }
        for action in actions {
            match action {
                TrayAction::Toggle => {
                    if self.hidden {
                        self.show_window(ctx);
                    } else {
                        self.hide_window(ctx);
                    }
                }
                TrayAction::Show => self.show_window(ctx),
                TrayAction::Hide => self.hide_window(ctx),
                TrayAction::StartWatchdog => self.spawn_watchdog("start", false),
                TrayAction::StopWatchdog => self.spawn_watchdog("stop", true),
                TrayAction::OpenReports => match tray::open_folder(&self.paths.reports_dir()) {
                    Ok(()) => self.status = "Opened reports folder".to_string(),
                    Err(exc) => self.status = exc,
                },
                TrayAction::Quit => {
                    self.allow_close = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
        }
        let tooltip = if python::read_pid(&self.paths.watchdog_pid_file()).is_some() {
            "Portfolio Console — watchdog running"
        } else {
            "Portfolio Console — watchdog stopped"
        };
        if let Some(icon) = &mut self.tray {
            icon.set_tooltip(tooltip);
        }
    }

    /// Create or drop the tray icon after the "show tray icon" toggle changes.
    fn sync_tray(&mut self, ctx: &egui::Context) {
        if self.settings.show_tray_icon {
            if self.tray.is_none() && tray::supported() {
                let repaint_ctx = ctx.clone();
                match Tray::new(move || repaint_ctx.request_repaint()) {
                    Ok(icon) => {
                        self.tray = Some(icon);
                        self.tray_error = None;
                    }
                    Err(exc) => self.tray_error = Some(exc),
                }
            }
        } else if self.tray.is_some() {
            self.tray = None;
            if self.hidden {
                self.show_window(ctx);
            }
        }
    }

    fn entry_spec(&self) -> AutostartSpec {
        let root = self
            .paths
            .root()
            .canonicalize()
            .unwrap_or_else(|_| self.paths.root().to_path_buf());
        AutostartSpec::new(APP_NAME, python::current_exe(), root, self.settings.mode())
    }

    fn refresh_launch_state(&mut self, spec: &AutostartSpec) {
        self.autostart_enabled = spec.is_enabled();
        self.autostart_state = spec.state();
        self.launcher_state = spec.launcher_state();
    }

    fn apply_autostart(&mut self) {
        let spec = self.entry_spec();
        // Persist the startup window too, so the saved setting matches the entry.
        let saved = self.settings.save(&self.paths);
        let result = if self.autostart_enabled {
            spec.enable()
                .map(|path| format!("Autostart enabled: {}", path.display()))
        } else {
            spec.disable().map(|removed| {
                if removed {
                    "Autostart disabled".to_string()
                } else {
                    "Autostart already disabled".to_string()
                }
            })
        };
        self.status = match (result, saved) {
            (Ok(message), Ok(())) => message,
            (Ok(message), Err(exc)) => format!("{message} (settings not saved: {exc})"),
            (Err(exc), _) => exc,
        };
        self.refresh_launch_state(&spec);
    }

    fn install_launcher(&mut self) {
        let spec = self.entry_spec();
        self.status = match spec.install_launcher() {
            Ok(path) => {
                self.refresh_launch_state(&spec);
                format!(
                    "Launcher installed: {} (search for \"{}\" to open it)",
                    path.display(),
                    spec.app_name
                )
            }
            Err(exc) => exc,
        };
        self.refresh_launch_state(&spec);
    }

    fn remove_launcher(&mut self) {
        let spec = self.entry_spec();
        self.status = match spec.remove_launcher() {
            Ok(true) => "Launcher removed".to_string(),
            Ok(false) => "Launcher was not installed".to_string(),
            Err(exc) => exc,
        };
        self.refresh_launch_state(&spec);
    }

    fn save_settings(&mut self) {
        match self.settings.save(&self.paths) {
            Ok(()) => {
                self.status = "Settings saved".to_string();
                let spec = self.entry_spec();
                self.autostart_state = spec.state();
            }
            Err(exc) => self.status = exc,
        }
    }

    fn watchdog_log_tail(&self) -> String {
        runs::tail(&self.paths.watchdog_log(), 60).unwrap_or_default()
    }

    // ------------------------------------------------------------------ UI
    fn summary_stats(&self) -> Vec<SummaryStat> {
        let live_refs: Vec<_> = self.series.live.iter().collect();
        let demo_refs: Vec<_> = self.series.demo.iter().collect();
        let live_stats = SeriesStats::from_points(&live_refs);
        let demo_stats = SeriesStats::from_points(&demo_refs);
        let cfg = BrokerConfig::from_value(&self.config);
        let now = chrono::Local::now().naive_local();
        let next = self.watchdog.next_run(now);

        let mut stats = Vec::new();
        stats.push(SummaryStat {
            label: "Live portfolio",
            value: live_stats
                .as_ref()
                .map(|s| theme::euro(s.last))
                .unwrap_or_else(|| "—".to_string()),
            sub: match &live_stats {
                Some(s) => format!(
                    "{} · {} all time",
                    theme::euro_signed(s.change),
                    theme::percent(s.change_pct)
                ),
                None => "No live snapshots yet".to_string(),
            },
            sub_color: match &live_stats {
                Some(s) if s.change > 0.0 => theme::OK,
                Some(s) if s.change < 0.0 => theme::ERR,
                _ => theme::MUTED,
            },
        });
        stats.push(SummaryStat {
            label: "Demo portfolio",
            value: demo_stats
                .as_ref()
                .map(|s| theme::euro(s.last))
                .unwrap_or_else(|| "—".to_string()),
            sub: match &demo_stats {
                Some(s) => format!(
                    "{} · {} all time",
                    theme::euro_signed(s.change),
                    theme::percent(s.change_pct)
                ),
                None => "No demo snapshots yet".to_string(),
            },
            sub_color: match &demo_stats {
                Some(s) if s.change > 0.0 => theme::OK,
                Some(s) if s.change < 0.0 => theme::ERR,
                _ => theme::MUTED,
            },
        });
        stats.push(SummaryStat {
            label: "Next run",
            value: next
                .map(|n| n.format("%H:%M").to_string())
                .unwrap_or_else(|| "—".to_string()),
            sub: schedule::describe_next(next, now),
            sub_color: theme::MUTED,
        });
        stats.push(SummaryStat {
            label: "Broker environment",
            value: format!("{} · {}", cfg.environment, cfg.broker),
            sub: format!(
                "Max order {}",
                cfg.max_order_eur
                    .map(|v| format!("€{v:.0}"))
                    .unwrap_or_else(|| "default".into())
            ),
            sub_color: theme::MUTED,
        });
        stats
    }

    fn sidebar(&mut self, ui: &mut egui::Ui) {
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(34.0, 34.0), egui::Sense::hover());
            ui.painter().rect_filled(rect, 10.0, theme::ACCENT);
            ui.painter().text(
                rect.center(),
                Align2::CENTER_CENTER,
                "P",
                FontId::proportional(17.0),
                Color32::from_rgb(4, 18, 15),
            );
            ui.vertical(|ui| {
                ui.add_space(2.0);
                ui.label(
                    RichText::new("Portfolio Console")
                        .size(13.0)
                        .strong()
                        .color(theme::INK),
                );
                ui.label(
                    RichText::new("Trading212 AI Assistant")
                        .size(9.5)
                        .color(theme::MUTED),
                );
            });
        });
        ui.add_space(12.0);

        let groups: [(&str, &[Tab]); 3] = [
            (
                "Overview",
                &[Tab::Dashboard, Tab::Portfolio, Tab::Runs, Tab::News],
            ),
            ("Automation", &[Tab::Schedule, Tab::Tools]),
            ("Configuration", &[Tab::Config, Tab::System]),
        ];
        for (label, tabs) in groups {
            ui.add_space(8.0);
            ui.label(
                RichText::new(label.to_uppercase())
                    .size(9.0)
                    .strong()
                    .color(Color32::from_rgb(95, 116, 111)),
            );
            ui.add_space(2.0);
            for tab in tabs {
                if self.nav_item(ui, *tab) {
                    self.tab = *tab;
                }
            }
        }

        // Bottom status card pinned to the bottom of the rail.
        let remaining = ui.available_height();
        if remaining > 120.0 {
            ui.add_space(remaining - 110.0);
        }
        let pid = python::read_pid(&self.paths.watchdog_pid_file());
        let now = chrono::Local::now().naive_local();
        let next = schedule::describe_next(self.watchdog.next_run(now), now);
        let runs_count = self.watchdog.sorted_runs().len();
        let days = self.watchdog.active_days().len();
        theme::card_with_margin(ui, 10, |ui| {
            ui.horizontal(|ui| {
                let (color, text) = if pid.is_some() {
                    (theme::OK, "Watchdog running")
                } else {
                    (theme::MUTED, "Watchdog stopped")
                };
                let (dot, _) = ui.allocate_exact_size(egui::vec2(7.0, 7.0), egui::Sense::hover());
                ui.painter().circle_filled(dot.center(), 3.5, color);
                ui.label(
                    RichText::new(text)
                        .size(11.0)
                        .strong()
                        .color(theme::INK_SOFT),
                );
            });
            theme::hint(
                ui,
                &format!(
                    "PID {} · {}\n{} runs · {} active days",
                    pid.map(|p| p.to_string()).unwrap_or_else(|| "none".into()),
                    next,
                    runs_count,
                    days
                ),
            );
        });
        ui.add_space(8.0);
        ui.vertical_centered(|ui| {
            theme::hint(
                ui,
                &format!(
                    "Portfolio Console {} · native Rust",
                    env!("CARGO_PKG_VERSION")
                ),
            );
        });
    }

    fn nav_item(&mut self, ui: &mut egui::Ui, tab: Tab) -> bool {
        let (rect, response) =
            ui.allocate_exact_size(egui::vec2(ui.available_width(), 32.0), egui::Sense::click());
        let selected = self.tab == tab;
        let hovered = response.hovered();
        let painter = ui.painter();
        if selected {
            painter.rect(
                rect,
                9.0,
                theme::ACCENT_BG,
                egui::Stroke::new(1.0, theme::ACCENT.gamma_multiply(0.30)),
                egui::StrokeKind::Inside,
            );
        } else if hovered {
            painter.rect_filled(rect, 9.0, theme::SURFACE_ALT);
        }
        let color = if selected {
            theme::ACCENT
        } else if hovered {
            theme::INK
        } else {
            theme::INK_SOFT
        };
        let icon_rect = egui::Rect::from_min_size(
            egui::pos2(rect.left() + 10.0, rect.center().y - 8.0),
            egui::vec2(16.0, 16.0),
        );
        theme::paint_icon(painter, icon_rect, tab.icon(), color);
        painter.text(
            egui::pos2(rect.left() + 38.0, rect.center().y),
            Align2::LEFT_CENTER,
            tab.label(),
            FontId::proportional(12.5),
            color,
        );
        response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
    }

    fn topbar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(
                    RichText::new(self.tab.label())
                        .size(18.0)
                        .strong()
                        .color(theme::INK),
                );
                ui.label(
                    RichText::new(self.tab.subtitle())
                        .size(11.0)
                        .color(theme::MUTED),
                );
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if theme::secondary_button(ui, "Refresh").clicked() {
                    self.reload_config();
                    self.reload_watchdog();
                    self.reload_runs();
                    self.reload_series();
                    self.reload_news();
                    self.reload_secrets();
                    self.status = "Refreshed".to_string();
                }
                let pid = python::read_pid(&self.paths.watchdog_pid_file());
                if pid.is_some() {
                    theme::pill_dot(ui, "Watchdog running", theme::OK);
                    if theme::secondary_button(ui, "Stop").clicked() {
                        self.spawn_watchdog("stop", true);
                    }
                } else {
                    theme::pill_dot(ui, "Watchdog stopped", theme::MUTED);
                    if theme::secondary_button(ui, "Start").clicked() {
                        self.spawn_watchdog("start", false);
                    }
                }
            });
        });
    }

    fn dashboard(&mut self, ui: &mut egui::Ui) {
        if !self.paths.looks_like_repo() {
            theme::card_fill(ui, |ui| {
                ui.colored_label(
                    theme::ERR,
                    format!(
                        "Repository not found at {}. Start the app with --repo <path>.",
                        self.paths.root().display()
                    ),
                );
            });
            ui.add_space(10.0);
        }

        // Top summary strip.
        let stats = self.summary_stats();
        let columns = if ui.available_width() > 900.0 {
            4
        } else if ui.available_width() > 560.0 {
            2
        } else {
            1
        };
        for row in stats.chunks(columns) {
            ui.columns(columns, |cols| {
                for (index, stat) in row.iter().enumerate() {
                    theme::card_with_margin(&mut cols[index], 12, |ui| {
                        ui.set_min_height(68.0);
                        ui.label(
                            RichText::new(stat.label.to_uppercase())
                                .size(9.5)
                                .strong()
                                .color(theme::MUTED),
                        );
                        ui.add_space(2.0);
                        ui.label(
                            RichText::new(&stat.value)
                                .size(19.0)
                                .strong()
                                .color(theme::INK),
                        );
                        ui.label(RichText::new(&stat.sub).size(10.5).color(stat.sub_color));
                    });
                }
            });
            ui.add_space(10.0);
        }

        ui.horizontal(|ui| {
            ui.label(
                RichText::new("OVERVIEW WIDGETS")
                    .size(9.5)
                    .strong()
                    .color(theme::MUTED),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.menu_button("Widgets", |ui| {
                    for (id, label) in WIDGETS {
                        let mut shown = self.settings.widgets.iter().any(|w| w == id);
                        if ui.checkbox(&mut shown, *label).changed() {
                            if shown {
                                self.settings.widgets.push((*id).to_string());
                            } else {
                                self.settings.widgets.retain(|w| w != id);
                            }
                            self.save_settings();
                        }
                    }
                    ui.separator();
                    if ui.button("Reset layout").clicked() {
                        self.settings.widgets = default_widgets();
                        self.save_settings();
                    }
                });
                theme::hint(ui, "Drag ⠿ to reorder · × hides a widget");
            });
        });
        ui.add_space(6.0);

        let widgets = self.settings.widgets.clone();
        for (index, id) in widgets.iter().enumerate() {
            let (_, dropped) = ui.dnd_drop_zone::<String, _>(egui::Frame::new(), |ui| {
                self.widget_card(ui, id);
            });
            if let Some(payload) = dropped {
                self.move_widget(&payload, index);
            }
            ui.add_space(10.0);
        }
    }

    /// Move a dragged widget to `target` and persist the order.
    fn move_widget(&mut self, dragged: &str, target: usize) {
        let Some(from) = self.settings.widgets.iter().position(|w| w == dragged) else {
            return;
        };
        if from == target {
            return;
        }
        let item = self.settings.widgets.remove(from);
        let to = target.min(self.settings.widgets.len());
        self.settings.widgets.insert(to, item);
        self.save_settings();
    }

    fn widget_card(&mut self, ui: &mut egui::Ui, id: &str) {
        let title = widget_label(id);
        theme::card_fill(ui, |ui| {
            ui.horizontal(|ui| {
                ui.dnd_drag_source(
                    egui::Id::unique(("widget-drag", id)),
                    id.to_string(),
                    |ui| {
                        ui.label(RichText::new("⠿").size(14.0).color(theme::MUTED));
                    },
                );
                ui.label(RichText::new(title).size(13.5).strong().color(theme::INK));
                if id == "equity" {
                    theme::hint(ui, "hover for details");
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .button("×")
                        .on_hover_text("Hide widget (bring it back from the Widgets menu)")
                        .clicked()
                    {
                        self.settings.widgets.retain(|w| w != id);
                        self.save_settings();
                    }
                    if id == "equity" {
                        let mut range = self.equity_range;
                        if charts::range_picker(ui, &mut range) {
                            self.equity_range = range;
                            self.settings.equity_range = range.label().to_string();
                            self.save_settings();
                        }
                    }
                });
            });
            ui.add_space(4.0);
            match id {
                "equity" => {
                    charts::equity_charts(ui, &self.series, self.equity_range, 150.0);
                }
                "account" => self.widget_account(ui),
                "activity" => charts::draw_activity_chart(ui, &self.runs),
                "watchdog" => self.widget_watchdog(ui),
                "digest" => self.widget_digest(ui),
                "log" => theme::preview(ui, "watchdog-log", &self.watchdog_log_tail(), 170.0),
                _ => theme::hint(ui, "Unknown widget."),
            }
        });
    }

    fn widget_account(&mut self, ui: &mut egui::Ui) {
        let cfg = BrokerConfig::from_value(&self.config);
        let pid = python::read_pid(&self.paths.watchdog_pid_file());
        let now = chrono::Local::now().naive_local();
        let next_label = schedule::describe_next(self.watchdog.next_run(now), now);
        let tiles: [(&str, String, Option<String>); 6] = [
            ("Broker", cfg.broker.clone(), Some(cfg.environment.clone())),
            ("Demo account", cfg.demo_label().to_string(), None),
            ("Live account", cfg.live_label().to_string(), None),
            (
                "Max order",
                format!(
                    "{} EUR",
                    cfg.max_order_eur
                        .map(|v| v.to_string())
                        .unwrap_or_else(|| "50 default".into())
                ),
                None,
            ),
            (
                "Max sell",
                format!(
                    "{} EUR",
                    cfg.max_sell_eur
                        .map(|v| v.to_string())
                        .unwrap_or_else(|| "100 default".into())
                ),
                None,
            ),
            (
                "Watchdog",
                if pid.is_some() { "running" } else { "stopped" }.to_string(),
                Some(next_label),
            ),
        ];
        let columns = if ui.available_width() > 850.0 {
            3
        } else if ui.available_width() > 540.0 {
            2
        } else {
            1
        };
        for row in tiles.chunks(columns) {
            ui.columns(columns, |cols| {
                for (index, (label, value, hint)) in row.iter().enumerate() {
                    theme::panel(&mut cols[index], |ui| {
                        theme::stat(ui, label, value, hint.as_deref());
                    });
                }
            });
            ui.add_space(6.0);
        }
        if theme::secondary_button(ui, "Edit in Config →").clicked() {
            self.tab = Tab::Config;
        }
    }

    fn widget_watchdog(&mut self, ui: &mut egui::Ui) {
        let pid = python::read_pid(&self.paths.watchdog_pid_file());
        let now = chrono::Local::now().naive_local();
        ui.horizontal(|ui| {
            let (text, color) = match pid {
                Some(_) => ("running", theme::OK),
                None => ("stopped", theme::MUTED),
            };
            theme::pill(ui, text, color);
            theme::hint(
                ui,
                &format!(
                    "PID {}",
                    pid.map(|p| p.to_string()).unwrap_or_else(|| "none".into())
                ),
            );
        });
        ui.add_space(4.0);
        theme::kv(
            ui,
            "Next run",
            schedule::describe_next(self.watchdog.next_run(now), now),
        );
        theme::kv(
            ui,
            "Schedule",
            format!(
                "{} run times · {} active days",
                self.watchdog.sorted_runs().len(),
                self.watchdog.active_days().len()
            ),
        );
        theme::kv(ui, "Command", &self.watchdog.command);
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if theme::primary_button(ui, "Start").clicked() {
                self.spawn_watchdog("start", false);
            }
            if theme::secondary_button(ui, "Stop").clicked() {
                self.spawn_watchdog("stop", true);
            }
            if theme::secondary_button(ui, "Status").clicked() {
                self.spawn_watchdog("status", true);
            }
        });
    }

    fn widget_digest(&mut self, ui: &mut egui::Ui) {
        match runs::latest_digest(&self.paths.reports_dir()) {
            Some(path) => {
                theme::hint(
                    ui,
                    &path
                        .strip_prefix(self.paths.reports_dir())
                        .unwrap_or(&path)
                        .display()
                        .to_string(),
                );
                match runs::preview(&path, 8_000) {
                    Ok((text, truncated)) => {
                        let head: String = text.lines().take(16).collect::<Vec<_>>().join("\n");
                        theme::preview(ui, "digest-preview", &head, 180.0);
                        if truncated {
                            theme::hint(ui, "(truncated - open the Runs tab for the full file)");
                        }
                    }
                    Err(exc) => {
                        ui.colored_label(theme::ERR, exc);
                    }
                }
            }
            None => theme::hint(ui, "No digest yet."),
        }
    }

    // --------------------------------------------------------------- portfolio
    fn portfolio_tab(&mut self, ui: &mut egui::Ui) {
        theme::card_fill(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Portfolio value")
                        .size(13.5)
                        .strong()
                        .color(theme::INK),
                );
                theme::hint(ui, "hover for details");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let mut range = self.equity_range;
                    if charts::range_picker(ui, &mut range) {
                        self.equity_range = range;
                        self.settings.equity_range = range.label().to_string();
                        self.save_settings();
                    }
                });
            });
            ui.add_space(6.0);
            charts::equity_charts(ui, &self.series, self.equity_range, 190.0);
        });

        ui.add_space(12.0);
        theme::card_fill(ui, |ui| {
            theme::section_header(
                ui,
                "Snapshot history",
                Some(&format!(
                    "{} live · {} demo snapshots (newest first)",
                    self.series.live.len(),
                    self.series.demo.len()
                )),
            );
            let mut rows: std::collections::BTreeMap<i64, (Option<f64>, Option<f64>)> =
                std::collections::BTreeMap::new();
            for point in &self.series.live {
                let key = point.at.timestamp() / 60;
                rows.entry(key).or_default().0 = Some(point.equity);
            }
            for point in &self.series.demo {
                let key = point.at.timestamp() / 60;
                rows.entry(key).or_default().1 = Some(point.equity);
            }
            if rows.is_empty() {
                theme::hint(
                    ui,
                    "No portfolio snapshots yet - run the assistant to record one.",
                );
            } else {
                egui::ScrollArea::vertical()
                    .id_salt("snapshot-history")
                    .max_height(280.0)
                    .show(ui, |ui| {
                        for (key, (live, demo)) in rows.iter().rev().take(60) {
                            let at = chrono::DateTime::from_timestamp(key * 60, 0)
                                .map(|dt| dt.with_timezone(&chrono::Local))
                                .map(|dt| dt.format("%d %b %Y %H:%M").to_string())
                                .unwrap_or_default();
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(at).size(11.5).color(theme::MUTED));
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if let Some(value) = demo {
                                            ui.label(
                                                RichText::new(format!(
                                                    "Demo {}",
                                                    theme::euro(*value)
                                                ))
                                                .size(11.5)
                                                .color(theme::WARN),
                                            );
                                        }
                                        if let Some(value) = live {
                                            ui.label(
                                                RichText::new(format!(
                                                    "Live {}",
                                                    theme::euro(*value)
                                                ))
                                                .size(11.5)
                                                .strong()
                                                .color(theme::OK),
                                            );
                                        }
                                    },
                                );
                            });
                            theme::separator(ui);
                        }
                    });
            }
        });
    }

    // ------------------------------------------------------------------ config
    fn config_tab(&mut self, ui: &mut egui::Ui) {
        let wide = ui.available_width() > 860.0;
        if wide {
            ui.columns(2, |cols| {
                self.broker_card(&mut cols[0]);
                self.strategy_card(&mut cols[1]);
            });
        } else {
            self.broker_card(ui);
            ui.add_space(12.0);
            self.strategy_card(ui);
        }
        ui.add_space(12.0);
        self.api_keys_card(ui);
        ui.add_space(12.0);
        self.all_settings_card(ui);
    }

    fn broker_card(&mut self, ui: &mut egui::Ui) {
        let mut cfg = BrokerConfig::from_value(&self.config);
        let mut min_order = self.path_f64("settings.day_trader.execution.min_order_eur", 5.0);
        let mut max_daily = self.path_f64("settings.day_trader.execution.max_daily_orders", 1000.0);
        let mut max_sell_pct = self.path_f64(
            "settings.day_trader.execution.max_sell_pct_of_position",
            50.0,
        );
        let mut unfiltered_changed = false;

        theme::card_fill(ui, |ui| {
            theme::section_header(ui, "Broker & execution", Some("portfolio_config.json"));
            egui::Grid::new("broker-grid")
                .num_columns(2)
                .spacing([18.0, 10.0])
                .show(ui, |ui| {
                    ui.label(RichText::new("Broker").size(11.5).color(theme::MUTED));
                    unfiltered_changed |= ui
                        .add(
                            egui::TextEdit::singleline(&mut cfg.broker)
                                .desired_width(f32::INFINITY)
                                .background_color(theme::INPUT_BG),
                        )
                        .changed();
                    ui.end_row();

                    ui.label(RichText::new("Environment").size(11.5).color(theme::MUTED));
                    egui::ComboBox::from_id_salt("env-select")
                        .selected_text(&cfg.environment)
                        .show_ui(ui, |ui| {
                            for env in ["paper", "live"] {
                                unfiltered_changed |= ui
                                    .selectable_value(&mut cfg.environment, env.to_string(), env)
                                    .changed();
                            }
                        });
                    ui.end_row();

                    ui.label(
                        RichText::new("Max order EUR")
                            .size(11.5)
                            .color(theme::MUTED),
                    );
                    let mut cap = cfg.max_order_eur.unwrap_or(50.0);
                    if ui
                        .add(
                            egui::DragValue::new(&mut cap)
                                .range(0.0..=10_000_000.0)
                                .speed(5.0),
                        )
                        .changed()
                    {
                        cfg.max_order_eur = Some(cap);
                        unfiltered_changed = true;
                    }
                    ui.end_row();

                    ui.label(RichText::new("Max sell EUR").size(11.5).color(theme::MUTED));
                    let mut cap = cfg.max_sell_eur.unwrap_or(100.0);
                    if ui
                        .add(
                            egui::DragValue::new(&mut cap)
                                .range(0.0..=10_000_000.0)
                                .speed(5.0),
                        )
                        .changed()
                    {
                        cfg.max_sell_eur = Some(cap);
                        unfiltered_changed = true;
                    }
                    ui.end_row();

                    ui.label(
                        RichText::new("Min order EUR")
                            .size(11.5)
                            .color(theme::MUTED),
                    );
                    ui.add(
                        egui::DragValue::new(&mut min_order)
                            .range(0.0..=100_000.0)
                            .speed(1.0),
                    );
                    ui.end_row();

                    ui.label(
                        RichText::new("Max daily orders")
                            .size(11.5)
                            .color(theme::MUTED),
                    );
                    ui.add(
                        egui::DragValue::new(&mut max_daily)
                            .range(0..=100_000)
                            .speed(1.0),
                    );
                    ui.end_row();

                    ui.label(
                        RichText::new("Max sell % of position")
                            .size(11.5)
                            .color(theme::MUTED),
                    );
                    ui.add(
                        egui::DragValue::new(&mut max_sell_pct)
                            .range(0.0..=100.0)
                            .speed(1.0),
                    );
                    ui.end_row();
                });

            ui.add_space(6.0);
            let mut demo = cfg.demo_enabled.unwrap_or(true);
            if theme::toggle_row(
                ui,
                "Demo account enabled",
                "Paper branch runs and places demo orders",
                &mut demo,
            ) {
                cfg.demo_enabled = Some(demo);
                unfiltered_changed = true;
            }
            let mut live = cfg.live_enabled.unwrap_or(true);
            if theme::toggle_row(
                ui,
                "Live account enabled",
                "Opt-in live branch with its own caps",
                &mut live,
            ) {
                cfg.live_enabled = Some(live);
                unfiltered_changed = true;
            }

            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if theme::primary_button(ui, "Save broker").clicked() {
                    self.set_value(
                        "settings.day_trader.execution.min_order_eur",
                        serde_json::json!(min_order),
                    );
                    self.set_value(
                        "settings.day_trader.execution.max_daily_orders",
                        serde_json::json!(max_daily),
                    );
                    self.set_value(
                        "settings.day_trader.execution.max_sell_pct_of_position",
                        serde_json::json!(max_sell_pct),
                    );
                    self.save_config(&cfg);
                }
                if theme::secondary_button(ui, "Reload").clicked() {
                    self.reload_config();
                }
                if unfiltered_changed {
                    ui.colored_label(theme::WARN, "unsaved changes");
                }
            });
        });
    }

    fn strategy_card(&mut self, ui: &mut egui::Ui) {
        let mut execution_mode = self.path_string("settings.execution_mode");
        if execution_mode.is_empty() {
            execution_mode = "auto".to_string();
        }
        let mut provider = self.path_string("settings.provider");
        if provider.is_empty() {
            provider = "auto".to_string();
        }
        let mut model = self.path_string("settings.model");
        let mut fallback = self.path_string("settings.fallback_model");
        let mut model_for_finance = self.path_string("settings.finance_model");
        let mut language = self.path_string("settings.language");
        if language.is_empty() {
            language = "en".to_string();
        }
        let mut aggressiveness = self.path_string("settings.ai_aggressiveness");
        if aggressiveness.is_empty() {
            aggressiveness = "balanced".to_string();
        }
        let mut buy_threshold = self.path_f64("settings.buy_probability_threshold", 40.0);
        let mut sell_threshold = self.path_f64("settings.sell_probability_threshold", 65.0);
        let mut max_news_age = self.path_f64("settings.max_news_age_days", 2.0);
        let mut tickers = core_config::watchlist(&self.config);
        let mut remove_ticker: Option<String> = None;

        theme::card_fill(ui, |ui| {
            theme::section_header(ui, "Strategy & assistant", Some("frequently changed"));
            egui::Grid::new("strategy-grid")
                .num_columns(2)
                .spacing([18.0, 10.0])
                .show(ui, |ui| {
                    ui.label(
                        RichText::new("Execution mode")
                            .size(11.5)
                            .color(theme::MUTED),
                    );
                    egui::ComboBox::from_id_salt("exec-mode")
                        .selected_text(if execution_mode.is_empty() {
                            "auto"
                        } else {
                            execution_mode.as_str()
                        })
                        .show_ui(ui, |ui| {
                            for option in ["auto", "manual", "advisory"] {
                                ui.selectable_value(
                                    &mut execution_mode,
                                    option.to_string(),
                                    option,
                                );
                            }
                        });
                    ui.end_row();

                    ui.label(RichText::new("Provider").size(11.5).color(theme::MUTED));
                    egui::ComboBox::from_id_salt("provider-select")
                        .selected_text(if provider.is_empty() {
                            "auto"
                        } else {
                            provider.as_str()
                        })
                        .show_ui(ui, |ui| {
                            for option in [
                                "auto",
                                "lmstudio",
                                "ollama",
                                "unsloth",
                                "openrouter",
                                "gemini",
                                "groq",
                            ] {
                                ui.selectable_value(&mut provider, option.to_string(), option);
                            }
                        });
                    ui.end_row();

                    ui.label(RichText::new("AI model").size(11.5).color(theme::MUTED));
                    ui.add(
                        egui::TextEdit::singleline(&mut model)
                            .desired_width(f32::INFINITY)
                            .background_color(theme::INPUT_BG),
                    );
                    ui.end_row();

                    ui.label(
                        RichText::new("Fallback model")
                            .size(11.5)
                            .color(theme::MUTED),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut fallback)
                            .desired_width(f32::INFINITY)
                            .background_color(theme::INPUT_BG),
                    );
                    ui.end_row();

                    ui.label(
                        RichText::new("Finance model")
                            .size(11.5)
                            .color(theme::MUTED),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut model_for_finance)
                            .desired_width(f32::INFINITY)
                            .background_color(theme::INPUT_BG),
                    );
                    ui.end_row();

                    ui.label(RichText::new("Language").size(11.5).color(theme::MUTED));
                    egui::ComboBox::from_id_salt("language-select")
                        .selected_text(if language.is_empty() {
                            "en"
                        } else {
                            language.as_str()
                        })
                        .show_ui(ui, |ui| {
                            for option in ["en", "sk"] {
                                ui.selectable_value(&mut language, option.to_string(), option);
                            }
                        });
                    ui.end_row();

                    ui.label(
                        RichText::new("AI aggressiveness")
                            .size(11.5)
                            .color(theme::MUTED),
                    );
                    egui::ComboBox::from_id_salt("aggr-select")
                        .selected_text(if aggressiveness.is_empty() {
                            "balanced"
                        } else {
                            aggressiveness.as_str()
                        })
                        .show_ui(ui, |ui| {
                            for option in ["conservative", "balanced", "aggressive"] {
                                ui.selectable_value(
                                    &mut aggressiveness,
                                    option.to_string(),
                                    option,
                                );
                            }
                        });
                    ui.end_row();

                    ui.label(
                        RichText::new("Buy probability threshold")
                            .size(11.5)
                            .color(theme::MUTED),
                    );
                    ui.add(egui::DragValue::new(&mut buy_threshold).range(0.0..=100.0));
                    ui.end_row();

                    ui.label(
                        RichText::new("Sell probability threshold")
                            .size(11.5)
                            .color(theme::MUTED),
                    );
                    ui.add(egui::DragValue::new(&mut sell_threshold).range(0.0..=100.0));
                    ui.end_row();

                    ui.label(
                        RichText::new("Max news age (days)")
                            .size(11.5)
                            .color(theme::MUTED),
                    );
                    ui.add(egui::DragValue::new(&mut max_news_age).range(1.0..=30.0));
                    ui.end_row();
                });

            ui.add_space(10.0);
            ui.label(
                RichText::new("Watchlist")
                    .size(11.5)
                    .strong()
                    .color(theme::MUTED),
            );
            ui.horizontal_wrapped(|ui| {
                for ticker in &tickers {
                    if ui.button(format!("{ticker} ×")).clicked() {
                        remove_ticker = Some(ticker.clone());
                    }
                }
                if tickers.is_empty() {
                    theme::hint(ui, "(empty)");
                }
            });
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.new_ticker)
                        .hint_text("Add ticker (e.g. AAPL)")
                        .desired_width(170.0)
                        .background_color(theme::INPUT_BG),
                );
                if theme::secondary_button(ui, "Add").clicked() {
                    let ticker = self.new_ticker.trim().to_uppercase();
                    if !ticker.is_empty() && !tickers.contains(&ticker) {
                        tickers.push(ticker);
                        self.new_ticker.clear();
                    }
                }
            });
            if let Some(ticker) = remove_ticker {
                tickers.retain(|item| item != &ticker);
            }

            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if theme::primary_button(ui, "Save strategy").clicked() {
                    self.set_value(
                        "settings.execution_mode",
                        Value::String(execution_mode.clone()),
                    );
                    self.set_value("settings.provider", Value::String(provider.clone()));
                    self.set_value("settings.model", Value::String(model.clone()));
                    self.set_value("settings.fallback_model", Value::String(fallback.clone()));
                    self.set_value(
                        "settings.finance_model",
                        Value::String(model_for_finance.clone()),
                    );
                    self.set_value("settings.language", Value::String(language.clone()));
                    self.set_value(
                        "settings.ai_aggressiveness",
                        Value::String(aggressiveness.clone()),
                    );
                    self.set_value(
                        "settings.buy_probability_threshold",
                        serde_json::json!(buy_threshold),
                    );
                    self.set_value(
                        "settings.sell_probability_threshold",
                        serde_json::json!(sell_threshold),
                    );
                    self.set_value(
                        "settings.max_news_age_days",
                        serde_json::json!(max_news_age),
                    );
                    core_config::set_watchlist(&mut self.config, &tickers);
                    self.save_full_config();
                }
                if theme::secondary_button(ui, "Reload").clicked() {
                    self.reload_config();
                }
            });
        });
    }

    fn api_keys_card(&mut self, ui: &mut egui::Ui) {
        theme::card_fill(ui, |ui| {
            theme::section_header(
                ui,
                "API keys",
                Some("secrets file · values are never shown"),
            );
            theme::hint(ui, &format!("File: {}", self.secrets_path.display()));
            ui.add_space(6.0);
            egui::ScrollArea::vertical()
                .id_salt("secrets-scroll")
                .max_height(310.0)
                .show(ui, |ui| {
                    for entry in self.secrets_status.clone() {
                        ui.horizontal(|ui| {
                            ui.allocate_ui_with_layout(
                                egui::vec2(240.0, 36.0),
                                egui::Layout::top_down(egui::Align::LEFT),
                                |ui| {
                                    ui.label(
                                        RichText::new(&entry.label)
                                            .size(12.0)
                                            .color(theme::INK_SOFT),
                                    );
                                    ui.label(
                                        RichText::new(&entry.key).size(10.0).color(theme::MUTED),
                                    );
                                },
                            );
                            if entry.is_set {
                                theme::pill(ui, "set", theme::OK);
                            } else {
                                theme::pill(ui, "not set", theme::MUTED);
                            }
                            let input = self.secret_inputs.entry(entry.key.clone()).or_default();
                            ui.add(
                                egui::TextEdit::singleline(input)
                                    .password(true)
                                    .desired_width(240.0)
                                    .background_color(theme::INPUT_BG)
                                    .hint_text(if entry.is_set {
                                        "new value to replace"
                                    } else {
                                        "enter value"
                                    }),
                            );
                        });
                        theme::separator(ui);
                    }
                });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if theme::primary_button(ui, "Save keys").clicked() {
                    self.save_secrets();
                }
                if theme::secondary_button(ui, "Clear fields").clicked() {
                    for value in self.secret_inputs.values_mut() {
                        value.clear();
                    }
                }
                theme::hint(
                    ui,
                    "Only non-empty fields are written; existing values stay otherwise.",
                );
            });
        });
    }

    fn all_settings_card(&mut self, ui: &mut egui::Ui) {
        theme::card_fill(ui, |ui| {
            theme::section_header(
                ui,
                "All settings",
                Some("portfolio_config.json · searchable tree"),
            );
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.config_filter)
                        .hint_text("Filter settings")
                        .desired_width(220.0)
                        .background_color(theme::INPUT_BG),
                );
                if theme::primary_button(ui, "Save").clicked() {
                    self.save_full_config();
                }
                if theme::secondary_button(ui, "Reload").clicked() {
                    self.reload_config();
                }
                if self.config_dirty {
                    ui.colored_label(theme::WARN, "unsaved changes");
                }
            });
            ui.add_space(6.0);
            let filter = self.config_filter.trim().to_lowercase();
            let mut changed = false;
            if let Some(map) = self.config.as_object_mut() {
                let keys: Vec<String> = map.keys().cloned().collect();
                for key in keys {
                    if !filter.is_empty() {
                        let section = map.get(&key).cloned().unwrap_or(serde_json::Value::Null);
                        let haystack = format!("{} {}", key, section).to_lowercase();
                        if !haystack.contains(&filter) {
                            continue;
                        }
                    }
                    if let Some(value) = map.get_mut(&key) {
                        changed |= json_editor(ui, value, &key, 0);
                    }
                }
            }
            if changed {
                self.config_dirty = true;
            }
        });
    }

    /// Persist keys typed into the secrets form (values never leave this call).
    fn save_secrets(&mut self) {
        let pairs: Vec<(String, String)> = self
            .secret_inputs
            .iter()
            .filter(|(_, value)| !value.trim().is_empty())
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect();
        if pairs.is_empty() {
            self.status = "No new key values entered".to_string();
            return;
        }
        match secrets::update(&self.secrets_path, &pairs) {
            Ok(count) => {
                self.status = format!("Saved {count} API key(s)");
                for value in self.secret_inputs.values_mut() {
                    value.clear();
                }
                self.reload_secrets();
            }
            Err(exc) => self.status = format!("Saving keys failed: {exc}"),
        }
    }

    /// Validate and write the whole portfolio_config.json.
    fn save_full_config(&mut self) {
        match core_config::save_json(&self.paths.config_file(), &self.config) {
            Ok(()) => {
                self.config_dirty = false;
                self.status = "portfolio_config.json saved".to_string();
            }
            Err(exc) => self.status = format!("Saving config failed: {exc}"),
        }
    }

    fn runs_tab(&mut self, ui: &mut egui::Ui) {
        let mut clicked: Option<PathBuf> = None;
        theme::card_fill(ui, |ui| {
            ui.horizontal(|ui| {
                if theme::secondary_button(ui, "Refresh").clicked() {
                    self.reload_runs();
                }
                egui::ComboBox::from_id_salt("run-kind-filter")
                    .selected_text(self.kind_filter.map(RunKind::label).unwrap_or("all kinds"))
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.kind_filter, None, "all kinds");
                        for kind in RunKind::ALL {
                            ui.selectable_value(&mut self.kind_filter, Some(kind), kind.label());
                        }
                    });
                ui.add(
                    egui::TextEdit::singleline(&mut self.run_query)
                        .hint_text("Search path")
                        .desired_width(220.0)
                        .background_color(theme::INPUT_BG),
                );
                let filtered = runs::filter_entries(&self.runs, self.kind_filter, &self.run_query);
                theme::pill(
                    ui,
                    &format!("{} / {} artifacts", filtered.len(), self.runs.len()),
                    theme::ACCENT,
                );
            });
        });

        ui.add_space(10.0);

        theme::card_fill(ui, |ui| {
            theme::section_header(ui, "Artifacts", Some("newest first"));
            let filtered = runs::filter_entries(&self.runs, self.kind_filter, &self.run_query);
            egui::ScrollArea::vertical()
                .id_salt("runs-list")
                .max_height(240.0)
                .show(ui, |ui| {
                    if filtered.is_empty() {
                        theme::hint(ui, "No artifacts match the filter.");
                    }
                    for entry in &filtered {
                        let rel = entry.relative(&self.paths.reports_dir());
                        let label = format!(
                            "[{}]  {}  ({})",
                            entry.kind.label(),
                            rel,
                            entry.size_label()
                        );
                        let selected = self.selected_run.as_deref() == Some(entry.path.as_path());
                        if ui.selectable_label(selected, label).clicked() {
                            clicked = Some(entry.path.clone());
                        }
                    }
                });
        });

        if let Some(path) = clicked {
            self.open_preview(path);
        }
        self.preview_panel(ui);
    }

    /// Shared preview area for the Runs and News tabs.
    fn preview_panel(&mut self, ui: &mut egui::Ui) {
        ui.add_space(10.0);
        theme::card_fill(ui, |ui| {
            theme::section_header(ui, "Preview", None);
            if self.preview.is_empty() {
                theme::hint(ui, "Select an artifact to preview it.");
                return;
            }
            if let Some(path) = &self.selected_run {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(
                            path.strip_prefix(self.paths.reports_dir())
                                .unwrap_or(path)
                                .display()
                                .to_string(),
                        )
                        .size(11.5)
                        .strong()
                        .color(theme::INK),
                    );
                    if self.preview_truncated {
                        theme::pill(ui, "truncated", theme::WARN);
                    }
                });
                ui.add_space(4.0);
            }
            theme::panel(ui, |ui| {
                theme::preview(ui, "preview", &self.preview, 320.0);
            });
        });
    }

    fn news_tab(&mut self, ui: &mut egui::Ui) {
        let mut clicked: Option<PathBuf> = None;
        theme::card_fill(ui, |ui| {
            ui.horizontal(|ui| {
                if theme::secondary_button(ui, "Refresh").clicked() {
                    self.reload_news();
                }
                theme::pill(
                    ui,
                    &format!("{} news artifacts", self.news.len()),
                    theme::ACCENT,
                );
                theme::hint(ui, "newest first");
            });
        });

        ui.add_space(10.0);

        theme::card_fill(ui, |ui| {
            egui::ScrollArea::vertical()
                .id_salt("news-list")
                .max_height(240.0)
                .show(ui, |ui| {
                    if self.news.is_empty() {
                        theme::hint(
                            ui,
                            "No news artifacts under reports/ai_context or reports/current.",
                        );
                    }
                    for entry in &self.news {
                        let relative = entry.relative(&self.paths.reports_dir());
                        let label = format!("{}  ({})", relative, entry.size_label());
                        let selected = self.selected_run.as_deref() == Some(entry.path.as_path());
                        if ui.selectable_label(selected, label).clicked() {
                            clicked = Some(entry.path.clone());
                        }
                    }
                });
        });

        if let Some(path) = clicked {
            self.open_preview(path);
        }
        self.preview_panel(ui);
    }

    fn tools_tab(&mut self, ui: &mut egui::Ui) {
        let sections_height = (ui.available_height() - 190.0).max(160.0);
        egui::ScrollArea::vertical()
            .id_salt("tools-sections")
            .max_height(sections_height)
            .show(ui, |ui| {
                theme::card_fill(ui, |ui| self.rules_section(ui));
                ui.add_space(10.0);
                theme::card_fill(ui, |ui| self.training_section(ui));
                ui.add_space(10.0);
                theme::card_fill(ui, |ui| self.update_data_section(ui));
                ui.add_space(10.0);
                theme::card_fill(ui, |ui| self.key_status_section(ui));
            });
        ui.add_space(10.0);
        self.tool_output_section(ui);
    }

    fn key_status_section(&mut self, ui: &mut egui::Ui) {
        theme::section_header(
            ui,
            "API keys",
            Some("presence only - values are never shown"),
        );
        theme::hint(
            ui,
            "Add or replace keys in Config → API keys (masked fields, owner-only secrets file).",
        );
        if theme::secondary_button(ui, "Check key status").clicked() {
            let launcher = Launcher::parse(&self.settings.python_launcher);
            let script = self.paths.scripts_dir().join("secrets_cli.py");
            let command = launcher.script_command(&script, &["status"]);
            self.start_tool("key status", command);
        }
    }

    fn rules_section(&mut self, ui: &mut egui::Ui) {
        theme::section_header(
            ui,
            "Rules",
            Some("custom_rules.json · validated before write"),
        );
        ui.horizontal(|ui| {
            if theme::secondary_button(ui, "Reload").clicked() {
                self.reload_rules();
            }
            if theme::secondary_button(ui, "Validate JSON").clicked() {
                self.rules_status = match rules::validate(&self.rules_editor) {
                    Ok(_) => "JSON is valid".to_string(),
                    Err(exc) => exc,
                };
            }
            if theme::primary_button(ui, "Save").clicked() {
                self.rules_status =
                    match rules::save_text(&self.paths.custom_rules_file(), &self.rules_editor) {
                        Ok(()) => "Saved custom_rules.json".to_string(),
                        Err(exc) => exc,
                    };
            }
        });
        if !self.rules_status.is_empty() {
            let ok = self.rules_status.starts_with("JSON is valid")
                || self.rules_status.starts_with("Saved");
            let color = if ok { theme::OK } else { theme::ERR };
            ui.colored_label(color, &self.rules_status);
        }
        ui.add(
            egui::TextEdit::multiline(&mut self.rules_editor)
                .code_editor()
                .desired_rows(9)
                .desired_width(f32::INFINITY),
        );
    }

    fn training_section(&mut self, ui: &mut egui::Ui) {
        theme::section_header(
            ui,
            "Training data",
            Some("local packs · never leaves this PC"),
        );
        theme::hint(
            ui,
            &format!("Local packs in training_pack/ ({}):", self.packs.len()),
        );
        let mut merge: Option<PathBuf> = None;
        for pack in &self.packs {
            ui.horizontal(|ui| {
                ui.monospace(pack.label());
                if ui.button("Merge into DB").clicked() {
                    merge = Some(pack.path.clone());
                }
            });
        }
        if self.packs.is_empty() {
            theme::hint(ui, "(no packs yet - export one below)");
        }
        if let Some(path) = merge {
            let launcher = Launcher::parse(&self.settings.python_launcher);
            let script = self.paths.scripts_dir().join("import_training_pack.py");
            let command = training::import_command(&launcher, &script, &path);
            self.start_tool("merge training pack", command);
        }
        ui.horizontal(|ui| {
            if theme::secondary_button(ui, "Export pack").clicked() {
                let today = chrono::Local::now().format("%Y-%m-%d").to_string();
                let launcher = Launcher::parse(&self.settings.python_launcher);
                let script = self.paths.scripts_dir().join("export_training_pack.py");
                let out = format!("training_pack/v{today}");
                let command = training::export_command(&launcher, &script, Path::new(&out), &today);
                self.start_tool("export training pack", command);
            }
            theme::hint(ui, "Exports today's pack (v<today> folder + zip).");
        });
    }

    fn update_data_section(&mut self, ui: &mut egui::Ui) {
        theme::section_header(
            ui,
            "Update data",
            Some("backfill daily bars · never places orders"),
        );
        egui::Grid::new("backfill-grid")
            .num_columns(2)
            .spacing([16.0, 8.0])
            .show(ui, |ui| {
                ui.label(RichText::new("Start date").size(11.5).color(theme::MUTED));
                ui.add(
                    egui::TextEdit::singleline(&mut self.backfill_start)
                        .desired_width(110.0)
                        .background_color(theme::INPUT_BG)
                        .hint_text("YYYY-MM-DD"),
                );
                ui.end_row();
                ui.label(RichText::new("Symbols").size(11.5).color(theme::MUTED));
                ui.add(
                    egui::TextEdit::singleline(&mut self.backfill_symbols)
                        .desired_width(240.0)
                        .background_color(theme::INPUT_BG)
                        .hint_text("AAPL MSFT (optional)"),
                );
                ui.end_row();
                ui.label(RichText::new("Universe").size(11.5).color(theme::MUTED));
                ui.checkbox(&mut self.backfill_universe, "tracked universe");
                ui.end_row();
            });
        ui.add_space(6.0);
        if theme::primary_button(ui, "Backfill prices").clicked() {
            self.start_backfill();
        }
    }

    fn start_backfill(&mut self) {
        let start = self.backfill_start.trim().to_string();
        if chrono::NaiveDate::parse_from_str(&start, "%Y-%m-%d").is_err() {
            self.push_tool_output(&format!(
                "backfill: start date must be YYYY-MM-DD, got {start:?}"
            ));
            return;
        }
        let symbols: Vec<String> = self
            .backfill_symbols
            .split_whitespace()
            .map(str::to_string)
            .collect();
        if symbols.is_empty() && !self.backfill_universe {
            self.push_tool_output("backfill: enter symbols or enable the tracked universe");
            return;
        }
        let mut args: Vec<String> = vec!["--start".to_string(), start];
        if self.backfill_universe {
            args.push("--from-universe".to_string());
        }
        if !symbols.is_empty() {
            args.push("--symbols".to_string());
            args.extend(symbols);
        }
        let launcher = Launcher::parse(&self.settings.python_launcher);
        let script = self.paths.scripts_dir().join("backfill_prices.py");
        let command = launcher.script_command(&script, &args);
        self.start_tool("backfill prices", command);
    }

    fn tool_output_section(&mut self, ui: &mut egui::Ui) {
        theme::card_fill(ui, |ui| {
            ui.horizontal(|ui| {
                theme::section_header(ui, "Output", None);
                if let Some(job) = &self.tool_job {
                    theme::pill(ui, &format!("running: {}", job.label), theme::WARN);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Clear").clicked() {
                        self.tool_output.clear();
                    }
                });
            });
            egui::Frame::new()
                .fill(theme::TERMINAL_BG)
                .stroke(egui::Stroke::new(1.0, theme::BORDER))
                .corner_radius(egui::CornerRadius::same(theme::RADIUS_CTRL))
                .inner_margin(egui::Margin::same(11))
                .show(ui, |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt("tool-output")
                        .max_height(140.0)
                        .stick_to_bottom(true)
                        .show(ui, |ui| {
                            if self.tool_output.is_empty() {
                                ui.label(
                                    RichText::new("Command output appears here.")
                                        .size(11.0)
                                        .color(theme::MUTED),
                                );
                            } else {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(&self.tool_output)
                                            .monospace()
                                            .size(11.0)
                                            .color(theme::TERMINAL_INK),
                                    )
                                    .wrap_mode(egui::TextWrapMode::Extend),
                                );
                            }
                        });
                });
        });
    }

    fn schedule_tab(&mut self, ui: &mut egui::Ui) {
        theme::card_fill(ui, |ui| {
            theme::section_header(
                ui,
                "Watchdog schedule",
                Some("automatic runs while you are logged in"),
            );
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Add time (HH:MM)")
                        .size(11.5)
                        .color(theme::MUTED),
                );
                ui.add(
                    egui::TextEdit::singleline(&mut self.new_time)
                        .desired_width(72.0)
                        .background_color(theme::INPUT_BG),
                );
                if theme::primary_button(ui, "Add").clicked() {
                    match self.watchdog.add_run(&self.new_time) {
                        Ok(time) => {
                            self.status = format!("added {time}");
                            self.new_time.clear();
                        }
                        Err(exc) => self.status = exc,
                    }
                }
            });
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                let times = self.watchdog.sorted_runs();
                for time in times {
                    if ui.button(format!("{time}  ×")).clicked() {
                        self.watchdog.remove_run(&time);
                    }
                }
                if self.watchdog.sorted_runs().is_empty() {
                    theme::hint(ui, "(no runs configured)");
                }
            });

            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Days").size(11.5).color(theme::MUTED));
                let labels = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
                for (key, label) in DAY_KEYS.iter().zip(labels) {
                    let mut on = self.watchdog.day_enabled(key);
                    if theme::chip(ui, label, on).clicked() {
                        on = !on;
                        self.watchdog.set_day(key, on);
                    }
                }
            });

            ui.add_space(8.0);
            egui::Grid::new("schedule-grid")
                .num_columns(2)
                .spacing([24.0, 8.0])
                .show(ui, |ui| {
                    ui.label(RichText::new("Command").size(11.5).color(theme::MUTED));
                    ui.add(
                        egui::TextEdit::singleline(&mut self.watchdog.command)
                            .desired_width(360.0)
                            .background_color(theme::INPUT_BG),
                    );
                    ui.end_row();
                    ui.label(
                        RichText::new("Run timeout (s)")
                            .size(11.5)
                            .color(theme::MUTED),
                    );
                    ui.add(
                        egui::DragValue::new(&mut self.watchdog.run_timeout_seconds)
                            .range(30..=86_400),
                    );
                    ui.end_row();
                    ui.label(RichText::new("Timezone").size(11.5).color(theme::MUTED));
                    ui.add(
                        egui::TextEdit::singleline(&mut self.watchdog.timezone)
                            .desired_width(200.0)
                            .background_color(theme::INPUT_BG),
                    );
                    ui.end_row();
                });

            let mut catch_up = self.watchdog.catch_up;
            if theme::toggle_row(
                ui,
                "Catch up missed runs",
                "Run once at login if a scheduled slot was missed",
                &mut catch_up,
            ) {
                self.watchdog.catch_up = catch_up;
            }

            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if theme::primary_button(ui, "Save schedule").clicked() {
                    self.save_watchdog();
                }
                if theme::secondary_button(ui, "Reload").clicked() {
                    self.reload_watchdog();
                }
                if theme::secondary_button(ui, "Start watchdog").clicked() {
                    self.spawn_watchdog("start", false);
                }
                if theme::secondary_button(ui, "Stop watchdog").clicked() {
                    self.spawn_watchdog("stop", true);
                }
            });

            let now = chrono::Local::now().naive_local();
            ui.add_space(10.0);
            theme::kv(
                ui,
                "Next run",
                schedule::describe_next(self.watchdog.next_run(now), now),
            );
            theme::kv(
                ui,
                "Schedule file",
                self.paths.watchdog_file().display().to_string(),
            );
        });
    }

    // ----------------------------------------------------------------- system
    fn system_tab(&mut self, ui: &mut egui::Ui) {
        self.tray_banner(ui);
        ui.add_space(10.0);

        let wide = ui.available_width() > 860.0;
        if wide {
            ui.columns(2, |cols| {
                self.startup_card(&mut cols[0]);
                self.launcher_card(&mut cols[1]);
            });
        } else {
            self.startup_card(ui);
            ui.add_space(12.0);
            self.launcher_card(ui);
        }
        ui.add_space(12.0);
        self.console_card(ui);
    }

    fn tray_banner(&mut self, ui: &mut egui::Ui) {
        theme::card_fill(ui, |ui| {
            ui.horizontal(|ui| {
                let (color, text) = if self.tray.is_some() {
                    (theme::ACCENT, "Tray active")
                } else if !tray::supported() {
                    (theme::MUTED, "Tray unavailable")
                } else {
                    (theme::WARN, "Tray off")
                };
                theme::pill_dot(ui, text, color);
                if self.tray.is_some() {
                    theme::hint(
                        ui,
                        "Closing the window keeps Portfolio Console in the system tray",
                    );
                }
            });
            ui.add_space(4.0);
            if let Some(error) = &self.tray_error {
                theme::hint(ui, error);
            }
            let pid = python::read_pid(&self.paths.watchdog_pid_file());
            let now = chrono::Local::now().naive_local();
            theme::hint(
                ui,
                &format!(
                    "Tray menu: Open · Hide · Start/Stop watchdog · Open reports · Quit.  Watchdog: {} · next {}",
                    if pid.is_some() { "running" } else { "stopped" },
                    schedule::describe_next(self.watchdog.next_run(now), now)
                ),
            );
            if self.tray.is_some() {
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if theme::secondary_button(ui, "Hide to tray").clicked() {
                        self.hidden = true;
                        ui.ctx()
                            .send_viewport_cmd(egui::ViewportCommand::Visible(false));
                    }
                    if theme::secondary_button(ui, "Open reports folder").clicked() {
                        match tray::open_folder(&self.paths.reports_dir()) {
                            Ok(()) => self.status = "Opened reports folder".to_string(),
                            Err(exc) => self.status = exc,
                        }
                    }
                });
            }
        });
    }

    fn startup_card(&mut self, ui: &mut egui::Ui) {
        theme::card_fill(ui, |ui| {
            theme::section_header(ui, "Startup", Some("per-user · no admin"));
            ui.label(
                RichText::new("When the app starts")
                    .size(11.0)
                    .color(theme::MUTED),
            );
            ui.add_space(4.0);
            let current = self.settings.mode();
            let modes = StartupMode::ALL;
            for row in modes.chunks(2) {
                ui.columns(2, |cols| {
                    for (index, mode) in row.iter().enumerate() {
                        let selected = current == *mode;
                        let label = format!("{}\n{}", mode.label_title(), mode_description(*mode));
                        let text_color = if selected {
                            theme::ACCENT
                        } else {
                            theme::INK_SOFT
                        };
                        let fill = if selected {
                            theme::ACCENT_BG
                        } else {
                            theme::SURFACE_ALT
                        };
                        let stroke = if selected {
                            egui::Stroke::new(1.0, theme::ACCENT.gamma_multiply(0.5))
                        } else {
                            egui::Stroke::new(1.0, theme::BORDER)
                        };
                        let button = egui::Button::new(
                            RichText::new(label).size(11.0).color(text_color).strong(),
                        )
                        .fill(fill)
                        .stroke(stroke)
                        .min_size(egui::vec2(cols[index].available_width(), 54.0));
                        if cols[index].add(button).clicked() && !selected {
                            self.settings.startup_mode = mode.label().to_string();
                            self.startup_mode = *mode;
                            self.save_settings();
                        }
                    }
                });
                ui.add_space(4.0);
            }

            ui.add_space(6.0);
            let mut close_to_tray = self.settings.close_to_tray;
            if theme::toggle_row(
                ui,
                "Minimize to tray when closing",
                "Window hides instead of quitting; Quit from the tray menu",
                &mut close_to_tray,
            ) {
                self.settings.close_to_tray = close_to_tray;
                self.save_settings();
            }
            let mut show_tray = self.settings.show_tray_icon;
            let tray_toggle = theme::toggle_row(
                ui,
                "Show tray icon",
                if tray::supported() {
                    "Tray menu: Open, Watchdog, Reports, Quit"
                } else {
                    "Not available in this platform build"
                },
                &mut show_tray,
            );
            if tray_toggle && tray::supported() {
                self.settings.show_tray_icon = show_tray;
                self.save_settings();
                self.sync_tray(ui.ctx());
            }
            if !tray::supported() && self.settings.startup_mode == StartupMode::Tray.label() {
                theme::hint(
                    ui,
                    "Tray-only startup falls back to a minimized taskbar window on this platform.",
                );
            }

            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Start with system")
                        .size(12.0)
                        .strong()
                        .color(theme::INK_SOFT),
                );
                let (text, color) = entry_badge(self.autostart_state);
                theme::pill(ui, text, color);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.checkbox(&mut self.autostart_enabled, "enabled");
                });
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if theme::primary_button(ui, "Apply startup").clicked() {
                    self.apply_autostart();
                }
                theme::hint(
                    ui,
                    "Saves the mode and installs or removes the login entry.",
                );
            });
            ui.add_space(4.0);
            let spec = self.entry_spec();
            theme::kv(ui, "Entry file", spec.location().display().to_string());
            theme::kv(ui, "Startup command", spec.command_preview());
            if let Some(legacy) = spec.legacy_path_for(
                console_core::autostart::Platform::current(),
                &autostart_home(),
                autostart_appdata().as_deref(),
            ) {
                if legacy.is_file() {
                    theme::hint(
                        ui,
                        &format!(
                            "Old .cmd startup entry found at {} - Apply startup migrates it.",
                            legacy.display()
                        ),
                    );
                }
            }
        });
    }

    fn launcher_card(&mut self, ui: &mut egui::Ui) {
        theme::card_fill(ui, |ui| {
            let spec = self.entry_spec();
            ui.horizontal(|ui| {
                theme::section_header(ui, "App launcher & search", Some("per-user, no admin"));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let (text, color) = entry_badge(self.launcher_state);
                    theme::pill(ui, text, color);
                });
            });
            theme::kv(
                ui,
                "Launcher file",
                spec.launcher_location().display().to_string(),
            );
            theme::kv(ui, "Executable", spec.executable.display().to_string());
            theme::kv(ui, "Search for", spec.app_name.clone());
            theme::hint(
                ui,
                "Registers the app with the operating system so typing its name in Search, Spotlight or the app menu opens it.",
            );
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if theme::primary_button(ui, "Install launcher").clicked() {
                    self.install_launcher();
                }
                if ui
                    .add_enabled(
                        self.launcher_state != EntryState::Missing,
                        egui::Button::new(
                            RichText::new("Remove launcher")
                                .size(12.0)
                                .strong()
                                .color(theme::INK_SOFT),
                        )
                        .fill(theme::SURFACE_ALT)
                        .stroke(egui::Stroke::new(1.0, theme::BORDER)),
                    )
                    .clicked()
                {
                    self.remove_launcher();
                }
                if theme::secondary_button(ui, "Open repo folder").clicked() {
                    match tray::open_folder(self.paths.root()) {
                        Ok(()) => self.status = "Opened repository folder".to_string(),
                        Err(exc) => self.status = exc,
                    }
                }
            });
        });
    }

    fn console_card(&mut self, ui: &mut egui::Ui) {
        theme::card_fill(ui, |ui| {
            theme::section_header(ui, "Console settings", Some("local, gitignored"));
            egui::Grid::new("console-grid")
                .num_columns(2)
                .spacing([20.0, 8.0])
                .show(ui, |ui| {
                    ui.label(
                        RichText::new("Python launcher")
                            .size(11.5)
                            .color(theme::MUTED),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut self.settings.python_launcher)
                            .desired_width(240.0)
                            .background_color(theme::INPUT_BG),
                    );
                    ui.end_row();
                    ui.label(
                        RichText::new("Repository root")
                            .size(11.5)
                            .color(theme::MUTED),
                    );
                    ui.label(
                        RichText::new(self.paths.root().display().to_string())
                            .size(11.5)
                            .color(theme::INK_SOFT),
                    );
                    ui.end_row();
                });
            ui.add_space(6.0);
            if theme::primary_button(ui, "Save settings").clicked() {
                self.save_settings();
            }
            ui.add_space(8.0);
            theme::kv(ui, "Config", self.paths.config_file().display().to_string());
            theme::kv(
                ui,
                "Schedule",
                self.paths.watchdog_file().display().to_string(),
            );
            theme::kv(ui, "Secrets", self.secrets_path.display().to_string());
            theme::kv(
                ui,
                "Console settings",
                self.paths.console_settings().display().to_string(),
            );
            theme::kv(
                ui,
                "Training packs",
                self.paths.training_pack_dir().display().to_string(),
            );
        });
    }
}

fn entry_badge(state: EntryState) -> (&'static str, egui::Color32) {
    match state {
        EntryState::Current => ("installed", theme::OK),
        EntryState::Outdated => ("update needed", theme::WARN),
        EntryState::Missing => ("not installed", theme::MUTED),
    }
}

fn autostart_home() -> PathBuf {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

fn autostart_appdata() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(PathBuf::from)
}

fn snapshots_load(reports_dir: &Path) -> PortfolioSeries {
    console_core::snapshots::load_series(reports_dir, console_core::snapshots::DEFAULT_LIMIT)
}

trait StartupModeExt {
    fn label_title(self) -> &'static str;
}

impl StartupModeExt for StartupMode {
    fn label_title(self) -> &'static str {
        match self {
            StartupMode::Normal => "Normal",
            StartupMode::Maximized => "Maximized",
            StartupMode::Minimized => "Minimized",
            StartupMode::Tray => "Tray only",
        }
    }
}

impl eframe::App for ConsoleApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.poll_tool(&ctx);
        self.poll_tray(&ctx);

        if self.first_frame {
            self.first_frame = false;
            match self.startup_mode {
                StartupMode::Minimized => {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                }
                StartupMode::Tray => {
                    if self.tray.is_some() {
                        self.hidden = true;
                        // eframe makes the window visible after its first paint;
                        // this command is processed after that, keeping tray
                        // startup hidden until the user opens it.
                        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
                    } else {
                        self.show_window(&ctx);
                        self.status =
                            "System tray is unavailable - opened the main window".to_string();
                    }
                }
                _ => {}
            }
        }

        let close_requested = ctx.input(|input| input.viewport().close_requested());
        if close_requested
            && !self.allow_close
            && self.settings.close_to_tray
            && self.tray.is_some()
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.hide_window(&ctx);
        }

        if self.hidden {
            ctx.request_repaint_after(Duration::from_secs(30));
        }

        egui::Panel::left("sidebar")
            .exact_size(theme::SIDEBAR_WIDTH)
            .resizable(false)
            .frame(
                egui::Frame::new()
                    .fill(theme::SIDEBAR_BG)
                    .inner_margin(egui::Margin::symmetric(12, 12)),
            )
            .show(ui, |ui| self.sidebar(ui));

        egui::Panel::top("topbar")
            .frame(
                egui::Frame::new()
                    .fill(theme::BG)
                    .inner_margin(egui::Margin::symmetric(24, 14)),
            )
            .show(ui, |ui| self.topbar(ui));

        egui::Panel::bottom("statusbar")
            .frame(
                egui::Frame::new()
                    .fill(theme::BG)
                    .inner_margin(egui::Margin::symmetric(24, 6)),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(if self.status.is_empty() {
                            "Ready"
                        } else {
                            &self.status
                        })
                        .size(10.5)
                        .color(theme::INK_SOFT),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            RichText::new(self.paths.root().display().to_string())
                                .size(10.0)
                                .color(theme::MUTED),
                        );
                    });
                });
            });

        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(theme::BG)
                    .inner_margin(egui::Margin::symmetric(24, 18)),
            )
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt(self.tab.label())
                    .auto_shrink([false, false])
                    .show(ui, |ui| match self.tab {
                        Tab::Dashboard => self.dashboard(ui),
                        Tab::Portfolio => self.portfolio_tab(ui),
                        Tab::Runs => self.runs_tab(ui),
                        Tab::News => self.news_tab(ui),
                        Tab::Schedule => self.schedule_tab(ui),
                        Tab::Tools => self.tools_tab(ui),
                        Tab::Config => self.config_tab(ui),
                        Tab::System => self.system_tab(ui),
                    });
            });
    }
}
