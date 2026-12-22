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

/// 14-day bar chart of report files per day, drawn with the egui painter.
fn draw_runs_chart(ui: &mut egui::Ui, entries: &[RunEntry]) {
    let today = chrono::Local::now().date_naive();
    let days = runs::runs_per_day(entries, today, 14);
    let max = days.iter().map(|day| day.count).max().unwrap_or(0).max(1);
    let width = ui.available_width().min(560.0);
    let (response, painter) = ui.allocate_painter(egui::vec2(width, 78.0), egui::Sense::hover());
    let rect = response.rect.shrink2(egui::vec2(2.0, 10.0));
    let slot = rect.width() / days.len().max(1) as f32;
    let bar_color = egui::Color32::from_rgb(90, 150, 220);
    for (index, day) in days.iter().enumerate() {
        if day.count == 0 {
            continue;
        }
        let height = (day.count as f32 / max as f32) * rect.height();
        let left = rect.left() + index as f32 * slot + slot * 0.18;
        let right = rect.left() + (index + 1) as f32 * slot - slot * 0.18;
        let bar = egui::Rect::from_min_max(
            egui::pos2(left, rect.bottom() - height),
            egui::pos2(right, rect.bottom()),
        );
        painter.rect_filled(bar, egui::CornerRadius::same(2), bar_color);
        painter.text(
            egui::pos2((left + right) / 2.0, bar.top() - 2.0),
            egui::Align2::CENTER_BOTTOM,
            day.count.to_string(),
            egui::FontId::monospace(9.0),
            egui::Color32::from_gray(200),
        );
    }
    painter.line_segment(
        [rect.left_bottom(), rect.right_bottom()],
        egui::Stroke::new(1.0, egui::Color32::from_gray(90)),
    );
    if let (Some(first), Some(last)) = (days.first(), days.last()) {
        let font = egui::FontId::monospace(9.0);
        let color = egui::Color32::from_gray(140);
        painter.text(
            rect.left_bottom() + egui::vec2(0.0, 2.0),
            egui::Align2::LEFT_TOP,
            first.date.format("%m-%d").to_string(),
            font.clone(),
            color,
        );
        painter.text(
            rect.right_bottom() + egui::vec2(0.0, 2.0),
            egui::Align2::RIGHT_TOP,
            last.date.format("%m-%d").to_string(),
            font,
            color,
        );
    }
    let total: usize = days.iter().map(|day| day.count).sum();
    ui.label(format!(
        "Runs per day, last 14 days ({total} report files)."
    ));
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
        let mut visuals = egui::Visuals::dark();
        visuals.panel_fill = egui::Color32::from_rgb(18, 20, 24);
        visuals.window_fill = egui::Color32::from_rgb(24, 27, 33);
        visuals.widgets.inactive.corner_radius = egui::CornerRadius::same(6);
        visuals.widgets.hovered.corner_radius = egui::CornerRadius::same(6);
        visuals.widgets.active.corner_radius = egui::CornerRadius::same(6);
        cc.egui_ctx.set_visuals(visuals);
        let mut style = (*cc.egui_ctx.style_of(egui::Theme::Dark)).clone();
        style.spacing.item_spacing = egui::vec2(10.0, 8.0);
        style.spacing.button_padding = egui::vec2(10.0, 5.0);
        cc.egui_ctx.set_style_of(egui::Theme::Dark, style);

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
        if !self.paths.looks_like_repo() {
            ui.colored_label(
                egui::Color32::from_rgb(235, 110, 110),
                format!(
                    "Repository not found at {}. Start the app with --repo <path>.",
                    self.paths.root().display()
                ),
            );
            ui.separator();
        }
        let cfg = BrokerConfig::from_value(&self.config);
        ui.heading("Account");
        egui::Grid::new("dashboard-grid")
            .num_columns(2)
            .spacing([24.0, 6.0])
            .show(ui, |ui| {
                ui.label("Broker");
                ui.strong(&cfg.broker);
                ui.end_row();
                ui.label("Environment");
                ui.strong(&cfg.environment);
                ui.end_row();
                ui.label("Demo account");
                ui.label(cfg.demo_label());
                ui.end_row();
                ui.label("Live account");
                ui.label(cfg.live_label());
                ui.end_row();
                ui.label("Max order / sell");
                ui.label(format!(
                    "{} / {} EUR",
                    cfg.max_order_eur
                        .map(|v| v.to_string())
                        .unwrap_or_else(|| "default 50".into()),
                    cfg.max_sell_eur
                        .map(|v| v.to_string())
                        .unwrap_or_else(|| "default 100".into()),
                ));
                ui.end_row();
            });

        ui.separator();
        ui.heading("Activity");
        draw_runs_chart(ui, &self.runs);

        ui.separator();
        ui.heading("Watchdog");
        let pid = python::read_pid(&self.paths.watchdog_pid_file());
        ui.label(match pid {
            Some(pid) => format!("PID file: {pid}"),
            None => "PID file: none (not running?)".to_string(),
        });
        let now = chrono::Local::now().naive_local();
        ui.label(format!(
            "Next run: {}",
            schedule::describe_next(self.watchdog.next_run(now), now)
        ));
        ui.horizontal(|ui| {
            if ui.button("Start").clicked() {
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
        ui.separator();
        ui.heading("Watchdog log (tail)");
        egui::ScrollArea::vertical()
            .id_salt("watchdog-log")
            .max_height(180.0)
            .show(ui, |ui| {
                ui.monospace(self.watchdog_log_tail());
            });

        ui.separator();
        ui.heading("Latest digest");
        match runs::latest_digest(&self.paths.reports_dir()) {
            Some(path) => {
                ui.label(
                    path.strip_prefix(self.paths.reports_dir())
                        .unwrap_or(&path)
                        .display()
                        .to_string(),
                );
                match runs::preview(&path, 8_000) {
                    Ok((text, truncated)) => {
                        let head: String = text.lines().take(14).collect::<Vec<_>>().join("\n");
                        ui.monospace(head);
                        if truncated {
                            ui.label("… (open the Runs tab for the full file)");
                        }
                    }
                    Err(exc) => {
                        ui.colored_label(egui::Color32::from_rgb(235, 110, 110), exc);
                    }
                }
            }
            None => {
                ui.label("(no digest yet)");
            }
        }
    }

    fn config_tab(&mut self, ui: &mut egui::Ui) {
        let mut cfg = BrokerConfig::from_value(&self.config);
        let mut changed = false;

        ui.heading("Broker and execution");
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

        ui.horizontal(|ui| {
            if ui.button("Save config").clicked() {
                self.save_config(&cfg);
                self.reload_config();
            }
            if ui.button("Reload").clicked() {
                self.reload_config();
            }
            if changed {
                ui.colored_label(egui::Color32::from_rgb(230, 180, 80), "unsaved changes");
            }
        });

        ui.separator();
        egui::CollapsingHeader::new("Raw portfolio_config.json (read-only)")
            .id_salt("raw-config")
            .show(ui, |ui| {
                let text = serde_json::to_string_pretty(&self.config).unwrap_or_default();
                egui::ScrollArea::vertical()
                    .id_salt("raw-config-scroll")
                    .max_height(320.0)
                    .show(ui, |ui| {
                        ui.monospace(text);
                    });
            });
    }

    fn runs_tab(&mut self, ui: &mut egui::Ui) {
        let mut clicked: Option<PathBuf> = None;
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
            ui.label(format!(
                "{} / {} artifacts",
                filtered.len(),
                self.runs.len()
            ));
        });
        ui.separator();
        let filtered = runs::filter_entries(&self.runs, self.kind_filter, &self.run_query);
        egui::ScrollArea::vertical()
            .id_salt("runs-list")
            .max_height(220.0)
            .show(ui, |ui| {
                if filtered.is_empty() {
                    ui.label("No artifacts match the filter.");
                }
                for entry in &filtered {
                    let rel = entry.relative(&self.paths.reports_dir());
                    let label =
                        format!("[{}] {}  ({})", entry.kind.label(), rel, entry.size_label());
                    let selected = self.selected_run.as_deref() == Some(entry.path.as_path());
                    if ui.selectable_label(selected, label).clicked() {
                        clicked = Some(entry.path.clone());
                    }
                }
            });
        if let Some(path) = clicked {
            self.open_preview(path);
        }
        self.preview_panel(ui);
    }

    /// Shared preview area for the Runs and News tabs.
    fn preview_panel(&mut self, ui: &mut egui::Ui) {
        ui.separator();
        if self.preview.is_empty() {
            ui.label("Select an artifact to preview it.");
            return;
        }
        if let Some(path) = &self.selected_run {
            ui.horizontal(|ui| {
                ui.strong(
                    path.strip_prefix(self.paths.reports_dir())
                        .unwrap_or(path)
                        .display()
                        .to_string(),
                );
                if self.preview_truncated {
                    ui.colored_label(egui::Color32::from_rgb(230, 180, 80), "(truncated preview)");
                }
            });
        }
        egui::ScrollArea::both()
            .id_salt("preview")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.monospace(&self.preview);
            });
    }

    fn news_tab(&mut self, ui: &mut egui::Ui) {
        let mut clicked: Option<PathBuf> = None;
        ui.horizontal(|ui| {
            if ui.button("Refresh").clicked() {
                self.reload_news();
            }
            ui.label(format!("{} news artifacts (newest first)", self.news.len()));
        });
        ui.separator();
        egui::ScrollArea::vertical()
            .id_salt("news-list")
            .max_height(220.0)
            .show(ui, |ui| {
                if self.news.is_empty() {
                    ui.label("No news artifacts under reports/ai_context or reports/current.");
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
                self.api_keys_section(ui);
                ui.separator();
                self.rules_section(ui);
                ui.separator();
                self.training_section(ui);
                ui.separator();
                self.update_data_section(ui);
            });
        ui.separator();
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
        ui.horizontal(|ui| {
            ui.strong("Output");
            if let Some(job) = &self.tool_job {
                ui.colored_label(
                    egui::Color32::from_rgb(230, 180, 80),
                    format!("running: {}", job.label),
                );
            }
            if ui.button("Clear").clicked() {
                self.tool_output.clear();
            }
        });
        egui::ScrollArea::vertical()
            .id_salt("tool-output")
            .max_height(140.0)
            .stick_to_bottom(true)
            .show(ui, |ui| {
                if self.tool_output.is_empty() {
                    ui.label("Command output appears here.");
                } else {
                    ui.monospace(&self.tool_output);
                }
            });
    }

    fn schedule_tab(&mut self, ui: &mut egui::Ui) {
        ui.heading("Watchdog schedule");
        ui.horizontal(|ui| {
            ui.label("Add time (HH:MM)");
            ui.add(egui::TextEdit::singleline(&mut self.new_time).desired_width(70.0));
            if ui.button("Add").clicked() {
                match self.watchdog.add_run(&self.new_time) {
                    Ok(time) => {
                        self.status = format!("added {time}");
                        self.new_time.clear();
                    }
                    Err(exc) => self.status = exc,
                }
            }
        });

        ui.horizontal_wrapped(|ui| {
            let times = self.watchdog.sorted_runs();
            for time in times {
                if ui.button(format!("{time}  x")).clicked() {
                    self.watchdog.remove_run(&time);
                }
            }
            if self.watchdog.sorted_runs().is_empty() {
                ui.label("(no runs configured)");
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
                ui.add(egui::TextEdit::singleline(&mut self.watchdog.command).desired_width(360.0));
                ui.end_row();
                ui.label("Run timeout (s)");
                ui.add(
                    egui::DragValue::new(&mut self.watchdog.run_timeout_seconds).range(30..=86_400),
                );
                ui.end_row();
                ui.label("Timezone");
                ui.label(&self.watchdog.timezone);
                ui.end_row();
            });

        ui.horizontal(|ui| {
            if ui.button("Save schedule").clicked() {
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
        ui.separator();
        ui.label(format!(
            "Next run: {}",
            schedule::describe_next(self.watchdog.next_run(now), now)
        ));
        ui.label(format!(
            "Schedule file: {}",
            self.paths.watchdog_file().display()
        ));
    }

    fn settings_tab(&mut self, ui: &mut egui::Ui) {
        ui.heading("Console settings");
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

        ui.horizontal(|ui| {
            if ui.button("Apply autostart").clicked() {
                self.apply_autostart();
            }
            if ui.button("Save settings").clicked() {
                self.save_settings();
            }
        });

        let spec = AutostartSpec::new(APP_NAME, python::current_exe(), self.settings.mode());
        ui.separator();
        ui.label(format!("Autostart file: {}", spec.location().display()));
        ui.label(format!(
            "Console settings file: {}",
            self.paths.console_settings().display()
        ));
        ui.label(format!("Executable: {}", python::current_exe().display()));
        ui.separator();
        ui.label(
            "The app starts with --minimized or --maximized according to the startup window setting.",
        );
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
            ui.horizontal(|ui| {
                ui.heading("Portfolio Console");
                ui.add_space(16.0);
                for tab in Tab::ALL {
                    if ui.selectable_label(self.tab == tab, tab.label()).clicked() {
                        self.tab = tab;
                    }
                }
            });
            ui.add_space(2.0);
        });

        egui::Panel::bottom("status").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(&self.status);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(self.paths.root().display().to_string());
                });
            });
        });

        egui::CentralPanel::default().show(ui, |ui| match self.tab {
            Tab::Dashboard => self.dashboard(ui),
            Tab::Config => self.config_tab(ui),
            Tab::Runs => self.runs_tab(ui),
            Tab::News => self.news_tab(ui),
            Tab::Tools => self.tools_tab(ui),
            Tab::Schedule => self.schedule_tab(ui),
            Tab::Settings => self.settings_tab(ui),
        });
    }
}
