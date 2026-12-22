//! The egui front end: dashboard, config, runs, news, tools, schedule, settings.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::Duration;

use console_core::autostart::{AutostartSpec, StartupMode};
use console_core::config::{self as core_config, BrokerConfig, RepoPaths};
use console_core::news;
use console_core::python::{self, Launcher};
use console_core::rules;
use console_core::runs::{self, RunEntry, RunKind};
use console_core::schedule::{self, WatchdogConfig, DAY_KEYS};
use console_core::training::{self, TrainingPack};
use eframe::egui;
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const APP_NAME: &str = "Portfolio Console";
const PREVIEW_LIMIT_BYTES: u64 = 400_000;
const TOOL_OUTPUT_LIMIT: usize = 120_000;

fn default_launcher() -> String {
    Launcher::default_for(python::Platform::current()).display()
}

fn default_mode_label() -> String {
    StartupMode::Normal.label().to_string()
}

/// Machine-local settings for the console itself (gitignored file).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AppSettings {
    #[serde(default = "default_launcher")]
    pub python_launcher: String,
    #[serde(default = "default_mode_label")]
    pub startup_mode: String,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            python_launcher: default_launcher(),
            startup_mode: default_mode_label(),
        }
    }
}

impl AppSettings {
    pub fn mode(&self) -> StartupMode {
        StartupMode::from_label(&self.startup_mode).unwrap_or(StartupMode::Normal)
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

/// 14-day activity chart: grid, rounded bars, hover tooltip and a summary.
fn draw_runs_chart(ui: &mut egui::Ui, entries: &[RunEntry]) {
    use crate::theme;

    let today = chrono::Local::now().date_naive();
    let days = runs::runs_per_day(entries, today, 14);
    let max = days.iter().map(|day| day.count).max().unwrap_or(0).max(1);
    let width = ui.available_width().min(900.0);
    let (response, painter) = ui.allocate_painter(egui::vec2(width, 120.0), egui::Sense::hover());
    let rect = response.rect;
    let label_height = 16.0;
    let plot = egui::Rect::from_min_max(
        egui::pos2(rect.left() + 30.0, rect.top() + 14.0),
        egui::pos2(rect.right() - 4.0, rect.bottom() - label_height),
    );

    // Horizontal grid + y labels at 0, half and max.
    for (fraction, value) in [(0.0, 0), (0.5, max / 2), (1.0, max)] {
        let y = plot.bottom() - plot.height() * fraction;
        painter.line_segment(
            [egui::pos2(plot.left(), y), egui::pos2(plot.right(), y)],
            egui::Stroke::new(1.0, theme::BORDER.gamma_multiply(0.7)),
        );
        painter.text(
            egui::pos2(plot.left() - 6.0, y),
            egui::Align2::RIGHT_CENTER,
            value.to_string(),
            egui::FontId::monospace(9.0),
            theme::MUTED,
        );
    }

    let slot = plot.width() / days.len().max(1) as f32;
    let hovered = response
        .hover_pos()
        .filter(|pos| plot.contains(*pos))
        .map(|pos| (((pos.x - plot.left()) / slot).floor() as usize).min(days.len() - 1));

    for (index, day) in days.iter().enumerate() {
        let left = plot.left() + index as f32 * slot + slot * 0.22;
        let right = plot.left() + (index + 1) as f32 * slot - slot * 0.22;
        let is_hovered = hovered == Some(index);
        if day.count > 0 {
            let height = (day.count as f32 / max as f32) * plot.height();
            let bar = egui::Rect::from_min_max(
                egui::pos2(left, plot.bottom() - height),
                egui::pos2(right, plot.bottom()),
            );
            let color = if is_hovered {
                theme::INK
            } else if index + 1 == days.len() {
                theme::ACCENT
            } else {
                theme::ACCENT.gamma_multiply(0.55)
            };
            painter.rect_filled(
                bar,
                egui::CornerRadius {
                    nw: 3,
                    ne: 3,
                    sw: 0,
                    se: 0,
                },
                color,
            );
        } else if is_hovered {
            painter.rect_filled(
                egui::Rect::from_min_max(
                    egui::pos2(left, plot.bottom() - 2.0),
                    egui::pos2(right, plot.bottom()),
                ),
                egui::CornerRadius::same(1),
                theme::BORDER_STRONG,
            );
        }
        // Weekday initial under every other bar keeps the axis readable.
        if index % 2 == 0 {
            painter.text(
                egui::pos2((left + right) / 2.0, plot.bottom() + 2.0),
                egui::Align2::CENTER_TOP,
                day.date.format("%d").to_string(),
                egui::FontId::monospace(9.0),
                theme::MUTED,
            );
        }
    }

    if let Some(index) = hovered {
        if let Some(day) = days.get(index) {
            painter.text(
                egui::pos2(plot.left(), rect.top()),
                egui::Align2::LEFT_TOP,
                format!(
                    "{}  ·  {} report{}",
                    day.date.format("%a %d %b"),
                    day.count,
                    if day.count == 1 { "" } else { "s" }
                ),
                egui::FontId::proportional(11.0),
                theme::INK,
            );
        }
    }

    let total: usize = days.iter().map(|day| day.count).sum();
    let active = days.iter().filter(|day| day.count > 0).count();
    let busiest = days.iter().map(|day| day.count).max().unwrap_or(0);
    ui.horizontal(|ui| {
        theme::hint(
            ui,
            &format!(
                "{total} report files in 14 days · {active} active days · busiest day {busiest}"
            ),
        );
    });
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tab {
    Dashboard,
    Config,
    Runs,
    News,
    Tools,
    Schedule,
    Settings,
}

impl Tab {
    const ALL: [Tab; 7] = [
        Tab::Dashboard,
        Tab::Config,
        Tab::Runs,
        Tab::News,
        Tab::Tools,
        Tab::Schedule,
        Tab::Settings,
    ];

    fn label(self) -> &'static str {
        match self {
            Tab::Dashboard => "Dashboard",
            Tab::Config => "Config",
            Tab::Runs => "Runs",
            Tab::News => "News",
            Tab::Tools => "Tools",
            Tab::Schedule => "Schedule",
            Tab::Settings => "Settings",
        }
    }
}

/// One background command whose captured output arrives over a channel.
struct ToolJob {
    label: String,
    rx: Receiver<Result<String, String>>,
}

pub struct ConsoleApp {
    paths: RepoPaths,
    settings: AppSettings,
    startup_mode: StartupMode,
    tab: Tab,
    first_frame: bool,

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
}

impl ConsoleApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        paths: RepoPaths,
        settings: AppSettings,
        startup_mode: StartupMode,
    ) -> Self {
        crate::theme::install(&cc.egui_ctx);

        let autostart_enabled =
            AutostartSpec::new(APP_NAME, python::current_exe(), settings.mode()).is_enabled();

        let backfill_start = (chrono::Local::now().date_naive() - chrono::Duration::days(30))
            .format("%Y-%m-%d")
            .to_string();

        let mut app = Self {
            paths,
            settings,
            startup_mode,
            tab: Tab::Dashboard,
            first_frame: true,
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
        };
        app.reload_config();
        app.reload_watchdog();
        app.reload_runs();
        app.reload_packs();
        app.reload_news();
        app.reload_rules();
        app.status = format!("Repository: {}", app.paths.root().display());
        app
    }

    // ------------------------------------------------------------ data loads
    fn reload_config(&mut self) {
        match core_config::load_json(&self.paths.config_file()) {
            Ok(value) => self.config = value,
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
        match core_config::save_json(&self.paths.config_file(), &value) {
            Ok(()) => {
                self.config = value;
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

    fn save_settings(&mut self) {
        match self.settings.save(&self.paths) {
            Ok(()) => self.status = "Settings saved".to_string(),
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

    fn apply_autostart(&mut self) {
        let spec = AutostartSpec::new(APP_NAME, python::current_exe(), self.settings.mode());
        let result = if self.autostart_enabled {
            spec.enable()
                .map(|path| format!("Autostart enabled: {}", path.display()))
        } else {
            spec.disable().map(|_| "Autostart disabled".to_string())
        };
        self.status = match result {
            Ok(message) => message,
            Err(exc) => exc,
        };
        self.autostart_enabled = spec.is_enabled();
    }

    fn watchdog_log_tail(&self) -> String {
        runs::tail(&self.paths.watchdog_log(), 24).unwrap_or_default()
    }

    // ------------------------------------------------------------------ UI
    fn dashboard(&mut self, ui: &mut egui::Ui) {
        use crate::theme;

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
            ui.add_space(8.0);
        }

        let cfg = BrokerConfig::from_value(&self.config);
        let pid = python::read_pid(&self.paths.watchdog_pid_file());
        let now = chrono::Local::now().naive_local();
        let next_label = schedule::describe_next(self.watchdog.next_run(now), now);

        // KPI tiles -----------------------------------------------------
        // Explicit column rows instead of a wrapping flex row: a tile never
        // overflows when its text is long.
        let watchdog_value = if pid.is_some() { "running" } else { "stopped" };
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
                watchdog_value.to_string(),
                Some(next_label.clone()),
            ),
        ];
        let columns = if ui.available_width() > 900.0 {
            3
        } else if ui.available_width() > 600.0 {
            2
        } else {
            1
        };
        for row in tiles.chunks(columns) {
            ui.columns(columns, |cols| {
                for (index, (label, value, hint)) in row.iter().enumerate() {
                    theme::card_fill(&mut cols[index], |ui| {
                        theme::stat(ui, label, value, hint.as_deref());
                    });
                }
            });
            ui.add_space(8.0);
        }

        ui.add_space(10.0);

        // Activity ------------------------------------------------------
        theme::card_fill(ui, |ui| {
            theme::section_header(ui, "Activity", Some("report files per day, last 14 days"));
            draw_runs_chart(ui, &self.runs);
        });

        ui.add_space(10.0);

        // Watchdog ------------------------------------------------------
        theme::card_fill(ui, |ui| {
            ui.horizontal(|ui| {
                theme::section_header(ui, "Watchdog", Some("background scheduler"));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let (text, color) = match pid {
                        Some(_) => ("running", theme::OK),
                        None => ("stopped", theme::MUTED),
                    };
                    theme::pill(ui, text, color);
                });
            });
            theme::kv(
                ui,
                "PID",
                pid.map(|p| p.to_string()).unwrap_or_else(|| "none".into()),
            );
            theme::kv(ui, "Next run", &next_label);
            theme::kv(
                ui,
                "Schedule",
                format!(
                    "{} run times · {} active days",
                    self.watchdog.sorted_runs().len(),
                    self.watchdog.active_days().len()
                ),
            );
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui
                    .add(egui::Button::new("Start").fill(theme::ACCENT_DIM))
                    .clicked()
                {
                    self.spawn_watchdog("start", false);
                }
                if ui.button("Stop").clicked() {
                    self.spawn_watchdog("stop", true);
                }
                if ui.button("Status").clicked() {
                    self.spawn_watchdog("status", true);
                }
                if ui.button("Refresh").clicked() {
                    self.reload_config();
                    self.reload_watchdog();
                    self.reload_runs();
                }
            });
        });

        ui.add_space(10.0);

        // Preview + log -------------------------------------------------
        let log_tail = self.watchdog_log_tail();
        let digest = runs::latest_digest(&self.paths.reports_dir());
        let digest_preview = digest
            .as_ref()
            .and_then(|path| runs::preview(path, 8_000).ok());
        let digest_name = digest
            .as_ref()
            .map(|path| {
                path.strip_prefix(self.paths.reports_dir())
                    .unwrap_or(path)
                    .display()
                    .to_string()
            })
            .unwrap_or_default();

        if ui.available_width() > 760.0 {
            ui.columns(2, |columns| {
                theme::card_fill(&mut columns[0], |ui| {
                    theme::section_header(ui, "Latest digest", Some("preview"));
                    match &digest_preview {
                        Some((text, truncated)) => {
                            theme::hint(ui, &digest_name);
                            let head: String = text.lines().take(18).collect::<Vec<_>>().join("\n");
                            theme::preview(ui, "digest-preview", &head, 220.0);
                            if *truncated {
                                theme::hint(
                                    ui,
                                    "(truncated - open the Runs tab for the full file)",
                                );
                            }
                        }
                        None => theme::hint(ui, "No digest yet."),
                    }
                });
                theme::card_fill(&mut columns[1], |ui| {
                    theme::section_header(ui, "Watchdog log", Some("tail"));
                    theme::preview(ui, "watchdog-log", &log_tail, 220.0);
                });
            });
        } else {
            theme::card_fill(ui, |ui| {
                theme::section_header(ui, "Latest digest", Some("preview"));
                match &digest_preview {
                    Some((text, _)) => {
                        theme::hint(ui, &digest_name);
                        let head: String = text.lines().take(14).collect::<Vec<_>>().join("\n");
                        theme::preview(ui, "digest-preview", &head, 180.0);
                    }
                    None => theme::hint(ui, "No digest yet."),
                }
            });
            ui.add_space(10.0);
            theme::card_fill(ui, |ui| {
                theme::section_header(ui, "Watchdog log", Some("tail"));
                theme::preview(ui, "watchdog-log", &log_tail, 180.0);
            });
        }
    }

    fn config_tab(&mut self, ui: &mut egui::Ui) {
        use crate::theme;

        let mut cfg = BrokerConfig::from_value(&self.config);
        let mut changed = false;

        theme::card_fill(ui, |ui| {
            theme::section_header(ui, "Broker and execution", Some("non-secret settings only"));
            egui::Grid::new("config-grid")
                .num_columns(2)
                .spacing([24.0, 10.0])
                .show(ui, |ui| {
                    ui.label("Broker");
                    changed |= ui.text_edit_singleline(&mut cfg.broker).changed();
                    ui.end_row();

                    ui.label("Environment");
                    egui::ComboBox::from_id_salt("env-select")
                        .selected_text(&cfg.environment)
                        .show_ui(ui, |ui| {
                            for env in ["paper", "live"] {
                                changed |= ui
                                    .selectable_value(&mut cfg.environment, env.to_string(), env)
                                    .changed();
                            }
                        });
                    ui.end_row();

                    ui.label("Demo account");
                    let mut demo = cfg.demo_enabled.unwrap_or(true);
                    if ui.checkbox(&mut demo, "enabled").changed() {
                        cfg.demo_enabled = Some(demo);
                        changed = true;
                    }
                    ui.end_row();

                    ui.label("Live account");
                    let mut live = cfg.live_enabled.unwrap_or(true);
                    if ui.checkbox(&mut live, "enabled").changed() {
                        cfg.live_enabled = Some(live);
                        changed = true;
                    }
                    ui.end_row();

                    ui.label("Max order EUR");
                    let mut cap = cfg.max_order_eur.unwrap_or(50.0);
                    if ui
                        .add(
                            egui::DragValue::new(&mut cap)
                                .range(0.0..=1_000_000.0)
                                .speed(5.0),
                        )
                        .changed()
                    {
                        cfg.max_order_eur = Some(cap);
                        changed = true;
                    }
                    ui.end_row();

                    ui.label("Max sell EUR");
                    let mut cap = cfg.max_sell_eur.unwrap_or(100.0);
                    if ui
                        .add(
                            egui::DragValue::new(&mut cap)
                                .range(0.0..=1_000_000.0)
                                .speed(5.0),
                        )
                        .changed()
                    {
                        cfg.max_sell_eur = Some(cap);
                        changed = true;
                    }
                    ui.end_row();
                });

            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui
                    .add(egui::Button::new("Save config").fill(theme::ACCENT_DIM))
                    .clicked()
                {
                    self.save_config(&cfg);
                    self.reload_config();
                }
                if ui.button("Reload").clicked() {
                    self.reload_config();
                }
                if changed {
                    ui.colored_label(theme::WARN, "unsaved changes");
                }
            });
        });

        ui.add_space(10.0);

        theme::card_fill(ui, |ui| {
            egui::CollapsingHeader::new("Raw portfolio_config.json (read-only)")
                .id_salt("raw-config")
                .show(ui, |ui| {
                    let text = serde_json::to_string_pretty(&self.config).unwrap_or_default();
                    theme::preview(ui, "raw-config-scroll", &text, 320.0);
                });
        });
    }

    fn runs_tab(&mut self, ui: &mut egui::Ui) {
        use crate::theme;

        let mut clicked: Option<PathBuf> = None;
        theme::card_fill(ui, |ui| {
            ui.horizontal(|ui| {
                if ui.button("Refresh").clicked() {
                    self.reload_runs();
                }
                ui.label("Filter");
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
                        .hint_text("search path")
                        .desired_width(220.0),
                );
                let filtered = runs::filter_entries(&self.runs, self.kind_filter, &self.run_query);
                theme::pill(
                    ui,
                    &format!("{} / {} artifacts", filtered.len(), self.runs.len()),
                    theme::ACCENT,
                );
            });
        });

        ui.add_space(8.0);

        theme::card_fill(ui, |ui| {
            theme::section_header(ui, "Artifacts", Some("newest first"));
            let filtered = runs::filter_entries(&self.runs, self.kind_filter, &self.run_query);
            egui::ScrollArea::vertical()
                .id_salt("runs-list")
                .max_height(220.0)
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
        use crate::theme;

        ui.add_space(8.0);
        theme::card_fill(ui, |ui| {
            theme::section_header(ui, "Preview", None);
            if self.preview.is_empty() {
                theme::hint(ui, "Select an artifact to preview it.");
                return;
            }
            if let Some(path) = &self.selected_run {
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(
                            path.strip_prefix(self.paths.reports_dir())
                                .unwrap_or(path)
                                .display()
                                .to_string(),
                        )
                        .size(12.0)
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
        use crate::theme;

        let mut clicked: Option<PathBuf> = None;
        theme::card_fill(ui, |ui| {
            ui.horizontal(|ui| {
                if ui.button("Refresh").clicked() {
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

        ui.add_space(8.0);

        theme::card_fill(ui, |ui| {
            egui::ScrollArea::vertical()
                .id_salt("news-list")
                .max_height(220.0)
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
        use crate::theme;

        let sections_height = (ui.available_height() - 190.0).max(160.0);
        egui::ScrollArea::vertical()
            .id_salt("tools-sections")
            .max_height(sections_height)
            .show(ui, |ui| {
                theme::card_fill(ui, |ui| self.api_keys_section(ui));
                ui.add_space(8.0);
                theme::card_fill(ui, |ui| self.rules_section(ui));
                ui.add_space(8.0);
                theme::card_fill(ui, |ui| self.training_section(ui));
                ui.add_space(8.0);
                theme::card_fill(ui, |ui| self.update_data_section(ui));
            });
        ui.add_space(8.0);
        self.tool_output_section(ui);
    }

    fn api_keys_section(&mut self, ui: &mut egui::Ui) {
        ui.heading("API keys");
        ui.label("Which keys are set - names only, never values.");
        if ui.button("Check key status").clicked() {
            let launcher = Launcher::parse(&self.settings.python_launcher);
            let script = self.paths.scripts_dir().join("secrets_cli.py");
            let command = launcher.script_command(&script, &["status"]);
            self.start_tool("key status", command);
        }
        ui.label(
            "Enter keys with settings.bat -> secrets menu (hidden prompt). Never type a key in this app.",
        );
    }

    fn rules_section(&mut self, ui: &mut egui::Ui) {
        ui.heading("Rules");
        ui.label("custom_rules.json - validated before it is written.");
        ui.horizontal(|ui| {
            if ui.button("Reload").clicked() {
                self.reload_rules();
            }
            if ui.button("Validate JSON").clicked() {
                self.rules_status = match rules::validate(&self.rules_editor) {
                    Ok(_) => "JSON is valid".to_string(),
                    Err(exc) => exc,
                };
            }
            if ui.button("Save").clicked() {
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
            let color = if ok {
                egui::Color32::from_rgb(120, 200, 120)
            } else {
                egui::Color32::from_rgb(235, 110, 110)
            };
            ui.colored_label(color, &self.rules_status);
        }
        ui.add(
            egui::TextEdit::multiline(&mut self.rules_editor)
                .code_editor()
                .desired_rows(10)
                .desired_width(f32::INFINITY),
        );
    }

    fn training_section(&mut self, ui: &mut egui::Ui) {
        ui.heading("Training data");
        ui.label(format!(
            "Local packs in training_pack/ ({}):",
            self.packs.len()
        ));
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
            ui.label("(no packs yet - export one below)");
        }
        if let Some(path) = merge {
            let launcher = Launcher::parse(&self.settings.python_launcher);
            let script = self.paths.scripts_dir().join("import_training_pack.py");
            let command = training::import_command(&launcher, &script, &path);
            self.start_tool("merge training pack", command);
        }
        ui.horizontal(|ui| {
            if ui.button("Export pack").clicked() {
                let today = chrono::Local::now().format("%Y-%m-%d").to_string();
                let launcher = Launcher::parse(&self.settings.python_launcher);
                let script = self.paths.scripts_dir().join("export_training_pack.py");
                let out = format!("training_pack/v{today}");
                let command = training::export_command(&launcher, &script, Path::new(&out), &today);
                self.start_tool("export training pack", command);
            }
            ui.label("Exports today's pack (v<today> folder + zip).");
        });
    }

    fn update_data_section(&mut self, ui: &mut egui::Ui) {
        ui.heading("Update data");
        ui.label("Backfill daily bars into the local price store (never places orders).");
        egui::Grid::new("backfill-grid")
            .num_columns(2)
            .spacing([16.0, 6.0])
            .show(ui, |ui| {
                ui.label("Start date");
                ui.add(
                    egui::TextEdit::singleline(&mut self.backfill_start)
                        .desired_width(90.0)
                        .hint_text("YYYY-MM-DD"),
                );
                ui.end_row();
                ui.label("Symbols");
                ui.add(
                    egui::TextEdit::singleline(&mut self.backfill_symbols)
                        .desired_width(240.0)
                        .hint_text("AAPL MSFT (optional)"),
                );
                ui.end_row();
                ui.label("Universe");
                ui.checkbox(&mut self.backfill_universe, "tracked universe");
                ui.end_row();
            });
        if ui.button("Backfill prices").clicked() {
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
        use crate::theme;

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
            egui::ScrollArea::vertical()
                .id_salt("tool-output")
                .max_height(140.0)
                .stick_to_bottom(true)
                .show(ui, |ui| {
                    if self.tool_output.is_empty() {
                        theme::hint(ui, "Command output appears here.");
                    } else {
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(&self.tool_output)
                                    .monospace()
                                    .size(11.5)
                                    .color(theme::INK_SOFT),
                            )
                            .wrap_mode(egui::TextWrapMode::Extend),
                        );
                    }
                });
        });
    }

    fn schedule_tab(&mut self, ui: &mut egui::Ui) {
        use crate::theme;

        theme::card_fill(ui, |ui| {
            theme::section_header(
                ui,
                "Watchdog schedule",
                Some("automatic runs while you are logged in"),
            );
            ui.horizontal(|ui| {
                ui.label("Add time (HH:MM)");
                ui.add(egui::TextEdit::singleline(&mut self.new_time).desired_width(70.0));
                if ui
                    .add(egui::Button::new("Add").fill(theme::ACCENT_DIM))
                    .clicked()
                {
                    match self.watchdog.add_run(&self.new_time) {
                        Ok(time) => {
                            self.status = format!("added {time}");
                            self.new_time.clear();
                        }
                        Err(exc) => self.status = exc,
                    }
                }
            });

            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                let times = self.watchdog.sorted_runs();
                for time in times {
                    if ui.button(format!("{time}  x")).clicked() {
                        self.watchdog.remove_run(&time);
                    }
                }
                if self.watchdog.sorted_runs().is_empty() {
                    theme::hint(ui, "(no runs configured)");
                }
            });

            ui.horizontal(|ui| {
                ui.label("Days");
                for day in DAY_KEYS {
                    let mut on = self.watchdog.day_enabled(day);
                    if ui.checkbox(&mut on, day).changed() {
                        self.watchdog.set_day(day, on);
                    }
                }
            });

            egui::Grid::new("schedule-grid")
                .num_columns(2)
                .spacing([24.0, 8.0])
                .show(ui, |ui| {
                    ui.label("Command");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.watchdog.command).desired_width(360.0),
                    );
                    ui.end_row();
                    ui.label("Run timeout (s)");
                    ui.add(
                        egui::DragValue::new(&mut self.watchdog.run_timeout_seconds)
                            .range(30..=86_400),
                    );
                    ui.end_row();
                    ui.label("Timezone");
                    ui.label(&self.watchdog.timezone);
                    ui.end_row();
                });

            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui
                    .add(egui::Button::new("Save schedule").fill(theme::ACCENT_DIM))
                    .clicked()
                {
                    self.save_watchdog();
                }
                if ui.button("Reload").clicked() {
                    self.reload_watchdog();
                }
                if ui.button("Start watchdog").clicked() {
                    self.spawn_watchdog("start", false);
                }
                if ui.button("Stop watchdog").clicked() {
                    self.spawn_watchdog("stop", true);
                }
            });

            let now = chrono::Local::now().naive_local();
            ui.add_space(8.0);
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

    fn settings_tab(&mut self, ui: &mut egui::Ui) {
        use crate::theme;

        theme::card_fill(ui, |ui| {
            theme::section_header(ui, "Console settings", Some("local, gitignored"));
            egui::Grid::new("settings-grid")
                .num_columns(2)
                .spacing([24.0, 10.0])
                .show(ui, |ui| {
                    ui.label("Python launcher");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.settings.python_launcher)
                            .desired_width(240.0),
                    );
                    ui.end_row();

                    ui.label("Startup window");
                    egui::ComboBox::from_id_salt("startup-mode")
                        .selected_text(self.settings.mode().label())
                        .show_ui(ui, |ui| {
                            for mode in StartupMode::ALL {
                                let mut selected = self.settings.mode();
                                if ui
                                    .selectable_value(&mut selected, mode, mode.label())
                                    .changed()
                                {
                                    self.settings.startup_mode = mode.label().to_string();
                                }
                            }
                        });
                    ui.end_row();

                    ui.label("Autostart at login");
                    ui.checkbox(&mut self.autostart_enabled, "enabled");
                    ui.end_row();
                });

            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui
                    .add(egui::Button::new("Apply autostart").fill(theme::ACCENT_DIM))
                    .clicked()
                {
                    self.apply_autostart();
                }
                if ui.button("Save settings").clicked() {
                    self.save_settings();
                }
            });

            let spec = AutostartSpec::new(APP_NAME, python::current_exe(), self.settings.mode());
            ui.add_space(10.0);
            theme::kv(ui, "Autostart file", spec.location().display().to_string());
            theme::kv(
                ui,
                "Console settings",
                self.paths.console_settings().display().to_string(),
            );
            theme::kv(
                ui,
                "Executable",
                python::current_exe().display().to_string(),
            );
            theme::hint(ui, "The app starts with --minimized or --maximized according to the startup window setting.");
        });
    }
}

impl eframe::App for ConsoleApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.poll_tool(&ctx);
        if self.first_frame {
            self.first_frame = false;
            if self.startup_mode == StartupMode::Minimized {
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            }
        }

        egui::Panel::top("tabs").show(ui, |ui| {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new("Portfolio Console")
                        .size(17.0)
                        .strong()
                        .color(crate::theme::INK),
                );
                crate::theme::pill(ui, "desktop", crate::theme::ACCENT);
            });
            ui.add_space(8.0);
            egui::Frame::new()
                .fill(crate::theme::SURFACE)
                .stroke(egui::Stroke::new(1.0, crate::theme::BORDER))
                .corner_radius(egui::CornerRadius::same(10))
                .inner_margin(egui::Margin::same(3))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        for tab in Tab::ALL {
                            let selected = self.tab == tab;
                            let text = egui::RichText::new(tab.label()).size(12.5).strong().color(
                                if selected {
                                    crate::theme::INK
                                } else {
                                    crate::theme::MUTED
                                },
                            );
                            let button = egui::Button::new(text)
                                .fill(if selected {
                                    crate::theme::SURFACE_HOVER
                                } else {
                                    egui::Color32::TRANSPARENT
                                })
                                .stroke(if selected {
                                    egui::Stroke::new(1.0, crate::theme::BORDER_STRONG)
                                } else {
                                    egui::Stroke::NONE
                                });
                            if ui.add(button).clicked() {
                                self.tab = tab;
                            }
                        }
                    });
                });
            ui.add_space(6.0);
        });

        egui::Panel::bottom("status").show(ui, |ui| {
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(&self.status)
                        .size(11.5)
                        .color(crate::theme::INK_SOFT),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        egui::RichText::new(self.paths.root().display().to_string())
                            .size(11.0)
                            .color(crate::theme::MUTED),
                    );
                });
            });
            ui.add_space(2.0);
        });

        egui::CentralPanel::default().show(ui, |ui| {
            egui::ScrollArea::vertical()
                .id_salt(self.tab.label())
                .auto_shrink([false, false])
                .show(ui, |ui| match self.tab {
                    Tab::Dashboard => self.dashboard(ui),
                    Tab::Config => self.config_tab(ui),
                    Tab::Runs => self.runs_tab(ui),
                    Tab::News => self.news_tab(ui),
                    Tab::Tools => self.tools_tab(ui),
                    Tab::Schedule => self.schedule_tab(ui),
                    Tab::Settings => self.settings_tab(ui),
                });
        });
    }
}
