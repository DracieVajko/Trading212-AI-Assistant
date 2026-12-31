//! The egui front end: sidebar navigation, dashboard widgets, portfolio
//! charts, runs/news browser, configuration, schedule, tools and system
//! settings (tray, startup, launcher).

mod cleanup;
mod overview;
mod reports;
mod settings;
mod system;
#[cfg(test)]
mod ui_tests;

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::Duration;

use console_core::autostart::{AutostartSpec, EntryState, StartupMode};
use console_core::config::{self as core_config, RepoPaths};
use console_core::holdings::{self, Holding};
use console_core::news::{self, Headline};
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
use crate::i18n::{tr, trf};
use crate::markdown;
use crate::theme;
use crate::tray::{self, Tray, TrayAction};
use settings::Trading;
use system::{PythonState, UpdateState};

pub const APP_NAME: &str = "Portfolio Console";
const PREVIEW_LIMIT_BYTES: u64 = 400_000;
const TOOL_OUTPUT_LIMIT: usize = 120_000;

/// Dashboard widgets: id and label. Order/visibility live in the settings file.
pub const WIDGETS: &[(&str, &str)] = &[
    ("equity", "Portfolio value"),
    ("holdings", "Largest positions"),
    ("digest", "Latest summary"),
    ("watchdog", "Automatic runs"),
    ("account", "Order limits"),
    ("activity", "Reports per day"),
    ("log", "Automatic run log"),
];

pub fn default_widgets() -> Vec<String> {
    ["equity", "holdings", "digest", "watchdog"]
        .map(str::to_string)
        .to_vec()
}

fn widget_label(id: &str) -> &'static str {
    WIDGETS
        .iter()
        .find(|(known, _)| *known == id)
        .map(|(_, label)| *label)
        .unwrap_or("Panel")
}

fn default_launcher() -> String {
    Launcher::default_for(python::Platform::current()).display()
}

fn default_mode_label() -> String {
    StartupMode::Normal.label().to_string()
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

/// Machine-local settings for the console itself (gitignored file).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub python_launcher: String,
    pub startup_mode: String,
    /// Dashboard widget order; hidden widgets are simply absent.
    pub widgets: Vec<String>,
    /// Hide the window to the tray instead of quitting on close.
    pub close_to_tray: bool,
    /// Show the system tray icon (takes effect when supported).
    pub show_tray_icon: bool,
    /// Last selected equity-chart range (1D / 1W / 1M / 6M / 1Y / YTD / MAX).
    pub equity_range: String,
    /// `system`, `light` or `dark`.
    pub theme: String,
    /// Id from [`theme::ACCENTS`].
    pub accent: String,
    /// `system`, `en` or `sk`.
    pub language: String,
    /// Interface size in percent.
    pub scale: String,
    pub reduce_motion: bool,
    /// Look for a new version once a day.
    pub auto_update_check: bool,
    /// Day of the last check, `YYYY-MM-DD`.
    pub last_update_check: String,
    /// Raised when stored settings need a one-time change.
    pub revision: u32,
    /// User confirmed they understand the risks (hides the startup banner).
    pub disclaimer_acknowledged: bool,
    /// Hide recurring disclaimer banners (manual/risk page still available).
    pub hide_disclaimers: bool,
    /// Keep the watchdog scheduler running (auto-restart when killed).
    pub watchdog_enabled: bool,
}

const SETTINGS_REVISION: u32 = 2;

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            python_launcher: default_launcher(),
            startup_mode: default_mode_label(),
            widgets: default_widgets(),
            close_to_tray: true,
            show_tray_icon: true,
            equity_range: default_range(),
            theme: "system".to_string(),
            accent: "emerald".to_string(),
            language: "system".to_string(),
            scale: "100".to_string(),
            reduce_motion: false,
            auto_update_check: false,
            last_update_check: String::new(),
            revision: 0,
            disclaimer_acknowledged: false,
            hide_disclaimers: false,
            watchdog_enabled: true,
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
        let mut settings: Self = serde_json::from_value(value).unwrap_or_default();
        if settings.revision < SETTINGS_REVISION {
            // Older layouts do not know the positions panel yet.
            if !settings.widgets.iter().any(|w| w == "holdings") {
                let at = settings.widgets.len().min(1);
                settings.widgets.insert(at, "holdings".to_string());
            }
            settings.revision = SETTINGS_REVISION;
        }
        settings
    }

    pub fn save(&self, paths: &RepoPaths) -> Result<(), String> {
        let value = serde_json::to_value(self).map_err(|exc| exc.to_string())?;
        core_config::save_json(&paths.console_settings(), &value)
    }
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
            Tab::Runs => "Reports",
            Tab::News => "News",
            Tab::Schedule => "Schedule",
            Tab::Tools => "Tools",
            Tab::Config => "Settings",
            Tab::System => "App",
        }
    }

    fn subtitle(self) -> &'static str {
        match self {
            Tab::Dashboard => "Your money and what the app is doing",
            Tab::Portfolio => "Value over time and open positions",
            Tab::Runs => "Everything the analysis has written",
            Tab::News => "Headlines used in the latest analysis",
            Tab::Schedule => "When the analysis runs by itself",
            Tab::Tools => "Rules, training data and price history",
            Tab::Config => "Orders, analysis, watchlist and keys",
            Tab::System => "Appearance, updates, startup and files",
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
    started: std::time::Instant,
}

/// Name of a background command in messages.
fn job_title(label: &str) -> &'static str {
    match label {
        "analysis" => "Analysis",
        "install" => "Installation",
        "backfill prices" => "Price history",
        _ => "Training data",
    }
}

/// What is shown while a background command runs.
fn job_name(label: &str) -> &'static str {
    match label {
        "analysis" => "Analysing",
        "install" => "Installing",
        _ => "Working",
    }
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
    #[cfg(target_os = "windows")]
    native: Option<crate::window::NativeWindow>,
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

    packs: Vec<TrainingPack>,
    rules_editor: String,
    rules_status: String,
    rules_ok: bool,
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

    holdings: Vec<Holding>,
    headlines: Vec<Headline>,
    news_query: String,
    /// Set while the settings file cannot be read; saving is locked then.
    config_error: Option<String>,
    /// Setting waiting for the "real money" confirmation.
    confirm_live: Option<String>,
    look_dark: bool,
    schedule_dirty: bool,
    python: PythonState,
    python_rx: Option<Receiver<PythonState>>,
    update: UpdateState,
    restart_needed: bool,
    last_watchdog_ensure: std::time::Instant,
    temp: cleanup::TempState,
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
        // The menu next to the clock is built once, so the language comes first.
        crate::i18n::select(&settings.language);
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
            #[cfg(target_os = "windows")]
            native: None,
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
            packs: Vec::new(),
            rules_editor: String::new(),
            rules_status: String::new(),
            rules_ok: true,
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
            holdings: Vec::new(),
            headlines: Vec::new(),
            news_query: String::new(),
            config_error: None,
            confirm_live: None,
            look_dark: true,
            schedule_dirty: false,
            python: PythonState::Checking,
            python_rx: None,
            update: UpdateState::Idle,
            restart_needed: false,
            last_watchdog_ensure: std::time::Instant::now() - Duration::from_secs(120),
            temp: cleanup::TempState::default(),
        };
        app.apply_look(&cc.egui_ctx);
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
        // Screen tests render fixed states; they must not start processes.
        if !cfg!(test) {
            console_core::update::clean_old(&python::current_exe());
            cleanup::clean_at_start(app.paths.root());
            app.recheck_python();
            let today = chrono::Local::now().format("%Y-%m-%d").to_string();
            if app.settings.auto_update_check && app.settings.last_update_check != today {
                app.check_for_update();
            }
        }
        app
    }

    // ------------------------------------------------------------ data loads
    fn reload_config(&mut self) {
        match core_config::load_json(&self.paths.config_file()) {
            Ok(value) => {
                self.config = value;
                self.config_dirty = false;
                self.config_error = None;
            }
            Err(exc) => self.config_error = Some(exc),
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
        self.headlines = news::load_headlines(&self.paths.reports_dir());
        self.holdings = holdings::load(&self.paths.reports_dir(), false);
        if self.holdings.is_empty() {
            self.holdings = holdings::load(&self.paths.reports_dir(), true);
        }
    }

    fn reload_rules(&mut self) {
        match rules::load_text(&self.paths.custom_rules_file()) {
            Ok(text) => {
                self.rules_editor = text;
                self.rules_status.clear();
            }
            Err(exc) => {
                self.rules_ok = false;
                self.rules_status = exc;
            }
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

    fn save_watchdog(&mut self) {
        match self.watchdog.save(&self.paths.watchdog_file()) {
            Ok(()) => self.status = tr("Schedule saved").to_string(),
            Err(exc) => self.status = exc,
        }
    }

    // ------------------------------------------------------ process control
    fn ensure_watchdog(&mut self) {
        if !self.settings.watchdog_enabled {
            return;
        }
        if self.watchdog.sorted_runs().is_empty() {
            return;
        }
        if self.automation_running() {
            return;
        }
        self.spawn_watchdog("ensure", false);
    }

    fn spawn_watchdog(&mut self, action: &str, wait: bool) {
        let launcher = Launcher::parse(&self.settings.python_launcher);
        let command = launcher.watchdog_command(&self.paths.watchdog_script(), action);
        let (program, args) = command.split_first().expect("launcher command");
        let mut process = hidden_command(program);
        process.args(args).current_dir(self.paths.root());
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
            let mut process = hidden_command(program);
            process.args(args).current_dir(root);
            // Nothing started by a button may place real orders, whatever the
            // environment or api.env says. Automatic runs are started elsewhere.
            for broker in ["T212", "ALPACA", "IBKR", "SAXO"] {
                process.env(format!("{broker}_LIVE_ORDER_ENABLED"), "0");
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

        self.tool_job = Some(ToolJob {
            label: label.to_string(),
            rx,
            started: std::time::Instant::now(),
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
        let failed = match &result {
            Ok(text) => text.contains("\n[exit code "),
            Err(_) => true,
        };
        match result {
            Ok(text) => self.push_tool_output(&text),
            Err(exc) => self.push_tool_output(&exc),
        }
        self.push_tool_output(&format!("[{} finished]", job.label));
        self.status = trf(
            if failed {
                "{}: failed, see Tools"
            } else {
                "{}: done"
            },
            &[tr(job_title(&job.label))],
        );
        self.reload_packs();
        self.reload_all();
        if job.label == "install" {
            self.recheck_python();
        }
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
        #[cfg(target_os = "windows")]
        if let Some(window) = self.native {
            window.show();
        }
    }

    /// Learn the real state: a second launch shows the window from outside.
    fn sync_hidden(&mut self, frame: &eframe::Frame) {
        #[cfg(target_os = "windows")]
        {
            self.native = crate::window::NativeWindow::of(frame);
            if let Some(window) = self.native {
                self.hidden = !window.is_visible();
            }
        }
        #[cfg(not(target_os = "windows"))]
        let _ = frame;
    }

    fn hide_window(&mut self, ctx: &egui::Context) {
        if self.tray.is_some() {
            self.hidden = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            #[cfg(target_os = "windows")]
            if let Some(window) = self.native {
                window.hide();
            }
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
    fn reload_all(&mut self) {
        if !self.config_dirty {
            self.reload_config();
        }
        self.reload_watchdog();
        self.reload_runs();
        self.reload_series();
        self.reload_news();
        self.reload_secrets();
    }

    fn automation_running(&self) -> bool {
        python::read_pid(&self.paths.watchdog_pid_file()).is_some()
    }

    fn open_reports_folder(&mut self) {
        if let Err(exc) = tray::open_folder(&self.paths.reports_dir()) {
            self.status = exc;
        }
    }

    /// Full analysis without the order-placing part of the automatic run.
    fn run_analysis(&mut self) {
        let script = self.paths.scripts_dir().join("run_cli.py");
        let command =
            Launcher::parse(&self.settings.python_launcher).script_command(&script, &["full"]);
        self.start_tool("analysis", command);
    }

    fn sidebar(&mut self, ui: &mut egui::Ui) {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            theme::app_mark(ui);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.label(theme::title("Portfolio", crate::theme::FS_SM));
                ui.label(
                    RichText::new("Console")
                        .size(crate::theme::FS_XS)
                        .color(theme::muted()),
                );
            });
        });
        ui.add_space(14.0);
        ui.spacing_mut().item_spacing.y = 3.0;
        for (index, group) in [
            &[Tab::Dashboard, Tab::Portfolio, Tab::Runs, Tab::News][..],
            &[Tab::Schedule, Tab::Tools][..],
            &[Tab::Config, Tab::System][..],
        ]
        .into_iter()
        .enumerate()
        {
            if index > 0 {
                ui.add_space(14.0);
            }
            for tab in group {
                if self.nav_item(ui, *tab) {
                    self.tab = *tab;
                }
            }
        }
        ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
            let now = chrono::Local::now().naive_local();
            let running = self.automation_running();
            let note = if running {
                describe_next(self.watchdog.next_run(now), now)
            } else {
                tr("Start them on the Schedule page").to_string()
            };
            theme::hint(ui, &note);
            let (color, text) = if running {
                (theme::ok(), "Automatic runs are on")
            } else {
                (theme::muted(), "Automatic runs are off")
            };
            ui.horizontal(|ui| {
                let (dot, _) = ui.allocate_exact_size(egui::vec2(8.0, 18.0), egui::Sense::hover());
                ui.painter().circle_filled(dot.center(), 4.0, color);
                ui.label(RichText::new(tr(text)).size(crate::theme::FS_SM));
            });
        });
    }

    fn topbar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.label(theme::title(tr(self.tab.label()), crate::theme::FS_XL));
                theme::hint(ui, self.tab.subtitle());
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if let Some(job) = &self.tool_job {
                    let seconds = job.started.elapsed().as_secs();
                    let clock = format!("{}:{:02}", seconds / 60, seconds % 60);
                    theme::pill(
                        ui,
                        &format!("{} {clock}", tr(job_name(&job.label))),
                        theme::accent(),
                    );
                    ui.spinner();
                } else {
                    let ready = self.python != PythonState::Missing
                        && self.python != PythonState::NoPackages
                        && self.paths.config_file().is_file();
                    ui.add_enabled_ui(ready, |ui| {
                        let run = theme::primary_button(ui, "Run analysis").on_hover_text(tr(
                            "Reads your account and writes a new report. It never places orders.",
                        ));
                        if run.clicked() {
                            self.run_analysis();
                        }
                    });
                }
                if theme::icon_button(ui, theme::IconKind::Refresh, "Load the newest data")
                    .clicked()
                {
                    self.reload_all();
                    self.status = tr("Up to date").to_string();
                }
            });
        });
        if self.config_dirty {
            ui.add_space(6.0);
            self.unsaved_bar(ui);
        }
    }

    fn nav_item(&mut self, ui: &mut egui::Ui, tab: Tab) -> bool {
        let (rect, response) =
            ui.allocate_exact_size(egui::vec2(ui.available_width(), 36.0), egui::Sense::click());
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::Button, true, self.tab == tab, tr(tab.label()))
        });
        let selected = self.tab == tab;
        let hovered = response.hovered() || response.has_focus();
        let lit = ui.ctx().animate_bool(response.id, selected);
        let painter = ui.painter();
        if lit > 0.0 {
            let fill = theme::mix(theme::sidebar_bg(), theme::accent_bg(), lit);
            painter.rect_filled(rect, 8.0, fill);
            let bar = egui::Rect::from_center_size(
                egui::pos2(rect.left() + 2.0, rect.center().y),
                egui::vec2(3.0, 18.0 * lit),
            );
            painter.rect_filled(bar, 2.0, theme::accent());
        } else if hovered {
            painter.rect_filled(rect, 8.0, theme::surface_hover());
        }
        let color = if selected || hovered {
            theme::ink()
        } else {
            theme::ink_soft()
        };
        let icon_rect = egui::Rect::from_min_size(
            egui::pos2(rect.left() + 10.0, rect.center().y - 8.0),
            egui::vec2(16.0, 16.0),
        );
        theme::paint_icon(painter, icon_rect, tab.icon(), color);
        painter.text(
            egui::pos2(rect.left() + 38.0, rect.center().y),
            Align2::LEFT_CENTER,
            tr(tab.label()),
            FontId::proportional(crate::theme::FS_SM),
            color,
        );
        response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
    }

    // --------------------------------------------------------------- portfolio

    // ------------------------------------------------------------------ config

    fn tools_tab(&mut self, ui: &mut egui::Ui) {
        if !self.tool_output.is_empty() {
            self.tool_output_section(ui);
            ui.add_space(12.0);
        }
        theme::card_fill(ui, |ui| self.update_data_section(ui));
        ui.add_space(12.0);
        theme::card_fill(ui, |ui| self.training_section(ui));
        ui.add_space(12.0);
        theme::card_fill(ui, |ui| self.rules_section(ui));
    }

    fn rules_section(&mut self, ui: &mut egui::Ui) {
        theme::section_header(ui, "Own rules", Some("custom_rules.json"));
        ui.add(
            egui::TextEdit::multiline(&mut self.rules_editor)
                .code_editor()
                .desired_rows(9)
                .desired_width(f32::INFINITY),
        );
        ui.horizontal(|ui| {
            if theme::primary_button(ui, "Save").clicked() {
                let file = self.paths.custom_rules_file();
                let saved = rules::save_text(&file, &self.rules_editor);
                self.rules_ok = saved.is_ok();
                self.rules_status = saved.err().unwrap_or("Rules saved.".to_string());
            }
            if theme::secondary_button(ui, "Check").clicked() {
                let checked = rules::validate(&self.rules_editor);
                self.rules_ok = checked.is_ok();
                self.rules_status = checked.err().unwrap_or("The rules are valid.".to_string());
            }
            if theme::secondary_button(ui, "Reload").clicked() {
                self.reload_rules();
            }
        });
        if self.rules_ok {
            theme::hint(ui, &self.rules_status);
        } else if !self.rules_status.is_empty() {
            theme::error(ui, &self.rules_status);
        }
    }

    fn training_section(&mut self, ui: &mut egui::Ui) {
        theme::section_header(ui, "Training data", Some("stays on this computer"));
        let mut merge: Option<PathBuf> = None;
        for pack in &self.packs {
            ui.horizontal(|ui| {
                ui.label(pack.label());
                if theme::secondary_button(ui, "Add to database").clicked() {
                    merge = Some(pack.path.clone());
                }
            });
        }
        if self.packs.is_empty() {
            theme::hint(ui, "No packs yet.");
        }
        let launcher = Launcher::parse(&self.settings.python_launcher);
        if let Some(path) = merge {
            let script = self.paths.scripts_dir().join("import_training_pack.py");
            let command = training::import_command(&launcher, &script, &path);
            self.start_tool("merge training pack", command);
        }
        if theme::secondary_button(ui, "Export today's data").clicked() {
            let today = chrono::Local::now().format("%Y-%m-%d").to_string();
            let script = self.paths.scripts_dir().join("export_training_pack.py");
            let out = format!("training_pack/v{today}");
            let command = training::export_command(&launcher, &script, Path::new(&out), &today);
            self.start_tool("export training pack", command);
        }
    }

    fn update_data_section(&mut self, ui: &mut egui::Ui) {
        theme::section_header(
            ui,
            "Price history",
            Some("downloads daily prices, never places orders"),
        );
        theme::field(ui, "From");
        ui.add(
            egui::TextEdit::singleline(&mut self.backfill_start)
                .desired_width(120.0)
                .background_color(theme::input_bg())
                .hint_text("2026-01-31"),
        );
        theme::field(ui, "Symbols");
        ui.add(
            egui::TextEdit::singleline(&mut self.backfill_symbols)
                .desired_width(280.0)
                .background_color(theme::input_bg())
                .hint_text(tr("AAPL MSFT (optional)")),
        );
        theme::toggle_row(
            ui,
            "Include all tracked symbols",
            "",
            &mut self.backfill_universe,
        );
        if theme::primary_button(ui, "Download prices").clicked() {
            self.start_backfill();
        }
    }

    fn start_backfill(&mut self) {
        let start = self.backfill_start.trim().to_string();
        if chrono::NaiveDate::parse_from_str(&start, "%Y-%m-%d").is_err() {
            self.status = tr("Enter the date as YYYY-MM-DD.").to_string();
            return;
        }
        let symbols: Vec<String> = self
            .backfill_symbols
            .split_whitespace()
            .map(str::to_string)
            .collect();
        if symbols.is_empty() && !self.backfill_universe {
            self.status = tr("Enter symbols or include all tracked ones.").to_string();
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
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if theme::secondary_button(ui, "Clear").clicked() {
                        self.tool_output.clear();
                    }
                });
            });
            egui::Frame::new()
                .fill(theme::terminal_bg())
                .stroke(egui::Stroke::new(1.0, theme::border()))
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
                                        .size(crate::theme::FS_XS)
                                        .color(theme::muted()),
                                );
                            } else {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(&self.tool_output)
                                            .monospace()
                                            .size(crate::theme::FS_XS)
                                            .color(theme::terminal_ink()),
                                    )
                                    .wrap_mode(egui::TextWrapMode::Extend),
                                );
                            }
                        });
                });
        });
    }

    fn schedule_tab(&mut self, ui: &mut egui::Ui) {
        let now = chrono::Local::now().naive_local();
        let running = self.automation_running();
        let trading = Trading::read(&self.config);
        theme::card_fill(ui, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.label(theme::title(
                        tr(if running {
                            "Automatic runs are on"
                        } else {
                            "Automatic runs are off"
                        }),
                        16.0,
                    ));
                    let next = describe_next(self.watchdog.next_run(now), now);
                    theme::hint(ui, &trf("Next: {}", &[&next]));
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if running {
                        if theme::secondary_button(ui, "Stop").clicked() {
                            self.spawn_watchdog("stop", true);
                        }
                    } else if theme::primary_button(ui, "Start").clicked() {
                        self.spawn_watchdog("start", false);
                    }
                });
            });
            if trading.live() {
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    theme::pill_dot(ui, "Real money", theme::warn());
                    theme::hint(ui, "Automatic runs may buy and sell on your live account.");
                });
            }
        });
        ui.add_space(12.0);

        let before = self.watchdog.clone();
        theme::card_fill(ui, |ui| {
            theme::section_header(ui, "Times", Some("click a time to remove it"));
            ui.horizontal_wrapped(|ui| {
                for time in self.watchdog.sorted_runs() {
                    if ui
                        .button(format!("{time}  ×"))
                        .on_hover_text(tr("Remove"))
                        .clicked()
                    {
                        self.watchdog.remove_run(&time);
                    }
                }
                let edit = ui.add(
                    egui::TextEdit::singleline(&mut self.new_time)
                        .desired_width(64.0)
                        .hint_text("08:00")
                        .background_color(theme::input_bg()),
                );
                let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if (theme::secondary_button(ui, "Add").clicked() || enter)
                    && !self.new_time.trim().is_empty()
                {
                    match self.watchdog.add_run(&self.new_time) {
                        Ok(_) => self.new_time.clear(),
                        Err(_) => {
                            self.status = tr("Enter a time such as 08:00.").to_string();
                        }
                    }
                }
            });
            ui.add_space(8.0);
            theme::field(ui, "Days");
            ui.horizontal_wrapped(|ui| {
                for (key, label) in DAY_KEYS.iter().zip(WEEKDAYS) {
                    let on = self.watchdog.day_enabled(key);
                    if theme::chip(ui, label, on).clicked() {
                        self.watchdog.set_day(key, !on);
                    }
                }
            });
            ui.add_space(8.0);
            theme::toggle_row(
                ui,
                "Catch up a missed run",
                "Runs once after sign-in when the computer was off at the set time",
                &mut self.watchdog.catch_up,
            );
            egui::CollapsingHeader::new(tr("Advanced"))
                .id_salt("schedule-advanced")
                .show(ui, |ui| {
                    theme::field(ui, "Command");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.watchdog.command)
                            .desired_width(360.0)
                            .background_color(theme::input_bg()),
                    );
                    theme::field(ui, "Longest run (seconds)");
                    ui.add(
                        egui::DragValue::new(&mut self.watchdog.run_timeout_seconds)
                            .range(30..=86_400),
                    );
                    theme::field(ui, "Time zone");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.watchdog.timezone)
                            .desired_width(200.0)
                            .background_color(theme::input_bg()),
                    );
                });
        });
        ui.add_space(12.0);
        theme::card_fill(ui, |ui| {
            theme::section_header(
                ui,
                "Recommended for market hours",
                Some("local time (Europe/Bratislava); click Add to schedule"),
            );
            for (time, why) in schedule::schedule_recommendations() {
                let already = self
                    .watchdog
                    .sorted_runs()
                    .iter()
                    .any(|existing| existing == time);
                ui.horizontal(|ui| {
                    ui.label(format!("{time}  {why}"));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if already {
                            ui.label("scheduled");
                        } else if theme::secondary_button(ui, "Add").clicked() {
                            let _ = self.watchdog.add_run(time);
                        }
                    });
                });
            }
            theme::hint(
                ui,
                "US times shift by an hour for a few weeks around DST changes (US and EU switch on different dates).",
            );
        });
        // Text fields save when they lose focus, everything else at once.
        self.schedule_dirty |= self.watchdog != before;
        if self.schedule_dirty && ui.memory(|m| m.focused().is_none()) {
            self.schedule_dirty = false;
            self.save_watchdog();
        }
    }

    // ----------------------------------------------------------------- system
}

/// A child process without a console window.
fn hidden_command(program: impl AsRef<std::ffi::OsStr>) -> Command {
    #[cfg_attr(not(windows), allow(unused_mut))]
    let mut process = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        process.creation_flags(CREATE_NO_WINDOW);
    }
    process
}

/// Next run in words, e.g. `Mon 28. 12. 09:00 (in 1 h 5 min)`.
fn describe_next(next: Option<chrono::NaiveDateTime>, now: chrono::NaiveDateTime) -> String {
    use chrono::Datelike;
    let Some(next) = next else {
        return tr("No times are set").to_string();
    };
    let day = WEEKDAYS[next.weekday().num_days_from_monday() as usize];
    let minutes = (next - now).num_minutes().max(0);
    let wait = match (minutes / 1440, minutes / 60 % 24, minutes % 60) {
        (0, 0, m) => format!("{m} min"),
        (0, h, m) => format!("{h} h {m} min"),
        (d, h, _) => format!("{d} d {h} h"),
    };
    let date = format!("{} {}", tr(day), next.format("%d. %m. %H:%M"));
    trf("{} (in {})", &[&date, &wait])
}

const WEEKDAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

fn snapshots_load(reports_dir: &Path) -> PortfolioSeries {
    console_core::snapshots::load_series(reports_dir)
}

impl eframe::App for ConsoleApp {
    /// Runs before every frame and also while the window is hidden or
    /// minimized, when `ui` is not called: tray clicks and closing belong here.
    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.poll_tool(ctx);
        self.sync_hidden(frame);
        self.poll_tray(ctx);
        self.poll_update(ctx);
        self.follow_system_theme(ctx);
        if self.last_watchdog_ensure.elapsed() >= Duration::from_secs(60) {
            self.last_watchdog_ensure = std::time::Instant::now();
            self.ensure_watchdog();
        }
        if let Some(rx) = &self.python_rx {
            match rx.try_recv() {
                Ok(state) => {
                    self.python = state;
                    self.python_rx = None;
                }
                Err(TryRecvError::Empty) => ctx.request_repaint_after(Duration::from_millis(200)),
                Err(TryRecvError::Disconnected) => self.python_rx = None,
            }
        }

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
                        self.show_window(ctx);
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
            self.hide_window(ctx);
        }

        if self.hidden {
            ctx.request_repaint_after(Duration::from_secs(30));
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        egui::Panel::left("sidebar")
            .exact_size(theme::SIDEBAR_WIDTH)
            .resizable(false)
            .frame(
                egui::Frame::new()
                    .fill(theme::sidebar_bg())
                    .inner_margin(egui::Margin::symmetric(12, 12)),
            )
            .show(ui, |ui| self.sidebar(ui));

        egui::Panel::top("topbar")
            .frame(
                egui::Frame::new()
                    .fill(theme::bg())
                    .inner_margin(egui::Margin::symmetric(24, 14)),
            )
            .show(ui, |ui| self.topbar(ui));

        if !self.status.is_empty() {
            egui::Panel::bottom("statusbar")
                .frame(
                    egui::Frame::new()
                        .fill(theme::surface())
                        .inner_margin(egui::Margin::symmetric(24, 6)),
                )
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let close =
                                theme::icon_button(ui, theme::IconKind::Close, "Hide this message");
                            if close.clicked() {
                                self.status.clear();
                            }
                            ui.with_layout(
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    theme::hint(ui, &self.status);
                                },
                            );
                        });
                    });
                });
        }

        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(theme::bg())
                    .inner_margin(egui::Margin::symmetric(24, 18)),
            )
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt(("page", self.tab.label()))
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
