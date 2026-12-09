//! The egui front end: dashboard, config, runs, schedule, settings.

use std::path::PathBuf;
use std::process::Command;

use console_core::autostart::{AutostartSpec, StartupMode};
use console_core::config::{self as core_config, BrokerConfig, RepoPaths};
use console_core::python::{self, Launcher};
use console_core::runs::{self, RunEntry, RunKind};
use console_core::schedule::{self, WatchdogConfig, DAY_KEYS};
use eframe::egui;
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const APP_NAME: &str = "Portfolio Console";
const PREVIEW_LIMIT_BYTES: u64 = 400_000;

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tab {
    Dashboard,
    Config,
    Runs,
    Schedule,
    Settings,
}

impl Tab {
    const ALL: [Tab; 5] = [
        Tab::Dashboard,
        Tab::Config,
        Tab::Runs,
        Tab::Schedule,
        Tab::Settings,
    ];

    fn label(self) -> &'static str {
        match self {
            Tab::Dashboard => "Dashboard",
            Tab::Config => "Config",
            Tab::Runs => "Runs",
            Tab::Schedule => "Schedule",
            Tab::Settings => "Settings",
        }
    }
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
        };
        app.reload_config();
        app.reload_watchdog();
        app.reload_runs();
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
            Tab::Schedule => self.schedule_tab(ui),
            Tab::Settings => self.settings_tab(ui),
        });
    }
}
