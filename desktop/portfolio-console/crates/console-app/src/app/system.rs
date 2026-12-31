//! App page: appearance, updates, startup, search entry and file locations;
//! plus the first-run setup card shown on the dashboard.

use console_core::update::{self, InstallKind, Release};

use super::*;
use crate::i18n::{self, tr, trf};

/// What still has to be done before the first analysis can run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PythonState {
    Checking,
    Missing,
    NoPackages,
    Ready,
}

pub(super) enum UpdateState {
    Idle,
    Busy(Receiver<UpdateAnswer>),
    Found(Release),
    Message(String, bool),
}

pub(super) enum UpdateAnswer {
    Checked(Result<Release, String>),
    Installed(Result<String, String>),
}

/// Ask Python whether the two core packages can be imported.
pub(super) fn check_python(launcher: &str) -> Receiver<PythonState> {
    let launcher = Launcher::parse(launcher);
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut command = hidden_command(&launcher.program);
        command.args(&launcher.args);
        command.args(["-c", "import pandas, requests, yfinance"]);
        let state = match command.output() {
            Ok(output) if output.status.success() => PythonState::Ready,
            // The Windows launcher itself reports a missing version this way.
            Ok(output)
                if String::from_utf8_lossy(&output.stderr).contains("ModuleNotFoundError")
                    || String::from_utf8_lossy(&output.stderr).contains("ImportError") =>
            {
                PythonState::NoPackages
            }
            _ => PythonState::Missing,
        };
        let _ = tx.send(state);
    });
    rx
}

impl ConsoleApp {
    pub(super) fn setup_card(&mut self, ui: &mut egui::Ui) {
        if !self.paths.looks_like_repo() && !self.paths.scripts_dir().is_dir() {
            theme::card_fill(ui, |ui| {
                theme::section_header(ui, "The program folder was not found", None);
                theme::hint(
                    ui,
                    "Keep Portfolio Console inside the unpacked PortfolioAI folder and start it from there.",
                );
            });
            ui.add_space(10.0);
            return;
        }
        let has_config = self.paths.config_file().is_file();
        let has_key = self.secrets_status.iter().any(|entry| entry.is_set);
        let python_ok = matches!(self.python, PythonState::Ready | PythonState::Checking);
        if has_config && has_key && python_ok {
            return;
        }
        theme::card_fill(ui, |ui| {
            theme::section_header(ui, "Finish the setup", None);
            let busy = self.tool_job.is_some();
            step(
                ui,
                self.python != PythonState::Missing,
                "Python 3.12",
                |ui| {
                    if theme::secondary_button(ui, "Download Python").clicked() {
                        ui.ctx()
                            .open_url(egui::OpenUrl::new_tab("https://www.python.org/downloads/"));
                    }
                    if theme::secondary_button(ui, "Check again").clicked() {
                        self.recheck_python();
                    }
                },
            );
            step(ui, python_ok, "Analysis components", |ui| {
                ui.add_enabled_ui(!busy && self.python == PythonState::NoPackages, |ui| {
                    if theme::primary_button(ui, "Install").clicked() {
                        let script = self.paths.scripts_dir().join("settings_cli.py");
                        let command = Launcher::parse(&self.settings.python_launcher)
                            .script_command(&script, &["install"]);
                        self.start_tool("install", command);
                    }
                });
                if busy {
                    ui.spinner();
                }
            });
            step(ui, has_config, "Settings file", |ui| {
                if theme::secondary_button(ui, "Create").clicked() {
                    self.create_config();
                }
            });
            step(ui, has_key, "Broker and AI keys", |ui| {
                if theme::secondary_button(ui, "Add keys").clicked() {
                    self.tab = Tab::Config;
                }
            });
        });
        ui.add_space(10.0);
    }

    pub(super) fn recheck_python(&mut self) {
        self.python = PythonState::Checking;
        self.python_rx = Some(check_python(&self.settings.python_launcher));
    }

    /// Copy the published templates; existing files are never replaced.
    fn create_config(&mut self) {
        for name in ["portfolio_config", "investment_policy"] {
            let target = self.paths.root().join(format!("{name}.json"));
            let example = self.paths.root().join(format!("{name}.example.json"));
            if !target.exists() && example.is_file() {
                if let Err(exc) = std::fs::copy(&example, &target) {
                    self.status = exc.to_string();
                    return;
                }
            }
        }
        self.reload_config();
        self.status = tr("Settings file created").to_string();
    }

    pub(super) fn system_tab(&mut self, ui: &mut egui::Ui) {
        if ui.available_width() > 820.0 {
            ui.columns(2, |cols| {
                self.appearance_card(&mut cols[0]);
                cols[0].add_space(12.0);
                self.update_card(&mut cols[0]);
                self.startup_card(&mut cols[1]);
                cols[1].add_space(12.0);
                self.launcher_card(&mut cols[1]);
            });
        } else {
            self.appearance_card(ui);
            ui.add_space(12.0);
            self.update_card(ui);
            ui.add_space(12.0);
            self.startup_card(ui);
            ui.add_space(12.0);
            self.launcher_card(ui);
        }
        ui.add_space(12.0);
        self.temp_card(ui);
        ui.add_space(12.0);
        self.console_card(ui);
        ui.add_space(12.0);
        self.risks_manual_card(ui);
    }

    fn appearance_card(&mut self, ui: &mut egui::Ui) {
        let before = self.settings.clone();
        theme::card_fill(ui, |ui| {
            theme::section_header(ui, "Appearance", None);
            theme::field(ui, "Theme");
            theme::segmented(
                ui,
                &mut self.settings.theme,
                &[("system", "System"), ("light", "Light"), ("dark", "Dark")],
            );
            ui.add_space(6.0);
            theme::field(ui, "Accent colour");
            ui.horizontal_wrapped(|ui| {
                for (id, name, ..) in theme::ACCENTS {
                    if theme::swatch(ui, id, name, self.settings.accent == *id).clicked() {
                        self.settings.accent = (*id).to_string();
                    }
                }
            });
            ui.add_space(6.0);
            theme::field(ui, "Text size");
            theme::segmented(
                ui,
                &mut self.settings.scale,
                &[
                    ("90", "90 %"),
                    ("100", "100 %"),
                    ("115", "115 %"),
                    ("130", "130 %"),
                    ("150", "150 %"),
                ],
            );
            ui.add_space(6.0);
            theme::field(ui, "Language");
            // Language names stay in their own language, so they skip tr().
            let languages = i18n::extra::LANGUAGES;
            let shown = languages
                .iter()
                .find(|(code, _)| *code == self.settings.language)
                .map_or_else(|| tr("System").to_string(), |(_, name)| name.to_string());
            egui::ComboBox::from_id_salt("ui-language")
                .selected_text(shown)
                .show_ui(ui, |ui| {
                    ui.selectable_value(
                        &mut self.settings.language,
                        "system".to_string(),
                        tr("System"),
                    );
                    for (code, name) in languages {
                        ui.selectable_value(&mut self.settings.language, code.to_string(), *name);
                    }
                });
            ui.add_space(6.0);
            theme::toggle_row(
                ui,
                "Reduce motion",
                "Changes appear without animation",
                &mut self.settings.reduce_motion,
            );
        });
        if self.settings != before {
            self.apply_look(ui.ctx());
            self.save_settings();
        }
    }

    /// Bring theme, language and scale in line with the settings.
    pub(super) fn apply_look(&mut self, ctx: &egui::Context) {
        let dark = match self.settings.theme.as_str() {
            "light" => false,
            "dark" => true,
            _ => ctx.system_theme().unwrap_or(egui::Theme::Dark) == egui::Theme::Dark,
        };
        i18n::select(&self.settings.language);
        theme::select(dark, &self.settings.accent, self.settings.reduce_motion);
        theme::apply(ctx);
        let scale = self.settings.scale.parse::<f32>().unwrap_or(100.0) / 100.0;
        ctx.set_zoom_factor(scale.clamp(0.8, 2.0));
        self.look_dark = dark;
    }

    /// Follow the system theme while the app is open.
    pub(super) fn follow_system_theme(&mut self, ctx: &egui::Context) {
        if self.settings.theme == "system" {
            if let Some(system) = ctx.system_theme() {
                if (system == egui::Theme::Dark) != self.look_dark {
                    self.apply_look(ctx);
                }
            }
        }
    }

    fn start_update_job(&mut self, job: impl FnOnce() -> UpdateAnswer + Send + 'static) {
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(job());
        });
        self.update = UpdateState::Busy(rx);
    }

    pub(super) fn check_for_update(&mut self) {
        self.settings.last_update_check = chrono::Local::now().format("%Y-%m-%d").to_string();
        let _ = self.settings.save(&self.paths);
        self.start_update_job(|| UpdateAnswer::Checked(update::check()));
    }

    pub(super) fn poll_update(&mut self, ctx: &egui::Context) {
        let UpdateState::Busy(rx) = &self.update else {
            return;
        };
        let answer = match rx.try_recv() {
            Ok(answer) => answer,
            Err(TryRecvError::Empty) => {
                ctx.request_repaint_after(Duration::from_millis(200));
                return;
            }
            Err(TryRecvError::Disconnected) => {
                self.update = UpdateState::Idle;
                return;
            }
        };
        self.update = match answer {
            UpdateAnswer::Checked(Ok(release))
                if update::is_newer(&release.version, env!("CARGO_PKG_VERSION")) =>
            {
                UpdateState::Found(release)
            }
            UpdateAnswer::Checked(Ok(_)) => {
                UpdateState::Message(tr("You have the latest version.").to_string(), true)
            }
            UpdateAnswer::Installed(Ok(message)) => {
                self.restart_needed = true;
                UpdateState::Message(message, true)
            }
            UpdateAnswer::Checked(Err(error)) | UpdateAnswer::Installed(Err(error)) => {
                UpdateState::Message(tr(&error).to_string(), false)
            }
        };
    }

    fn update_card(&mut self, ui: &mut egui::Ui) {
        let kind = update::install_kind(self.paths.root());
        let mut check = false;
        let mut install = None;
        theme::card_fill(ui, |ui| {
            theme::section_header(ui, "Updates", None);
            theme::kv(ui, "Installed version", env!("CARGO_PKG_VERSION"));
            match &self.update {
                UpdateState::Busy(_) => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        theme::hint(ui, "Working…");
                    });
                }
                UpdateState::Found(release) => {
                    ui.label(theme::title(
                        trf("Version {} is available", &[&release.version]),
                        15.0,
                    ));
                    if !release.notes.trim().is_empty() {
                        egui::ScrollArea::vertical()
                            .id_salt("notes")
                            .max_height(140.0)
                            .show(ui, |ui| markdown::show(ui, "notes", &release.notes));
                    }
                    ui.horizontal(|ui| {
                        let ready = kind == InstallKind::Release && !release.archive_url.is_empty();
                        if (ready || kind == InstallKind::Git)
                            && theme::primary_button(ui, "Update now").clicked()
                        {
                            install = Some(release.clone());
                        }
                        if theme::secondary_button(ui, "Open download page").clicked() {
                            ui.ctx().open_url(egui::OpenUrl::new_tab(&release.page));
                        }
                    });
                    theme::hint(
                        ui,
                        "Your settings, keys, reports and history stay as they are.",
                    );
                }
                UpdateState::Message(text, good) => {
                    if *good {
                        theme::hint(ui, text);
                    } else {
                        theme::error(ui, text);
                    }
                }
                UpdateState::Idle => {}
            }
            if self.restart_needed {
                if ui
                    .horizontal(|ui| theme::primary_button(ui, "Restart now"))
                    .inner
                    .clicked()
                {
                    self.restart(ui.ctx());
                }
            } else if !matches!(self.update, UpdateState::Busy(_) | UpdateState::Found(_)) {
                check = ui
                    .horizontal(|ui| theme::secondary_button(ui, "Check for updates"))
                    .inner
                    .clicked();
            }
            if theme::toggle_row(
                ui,
                "Check once a day",
                "Asks GitHub for the version number, nothing is sent",
                &mut self.settings.auto_update_check,
            ) {
                self.save_settings();
            }
        });
        if check {
            self.check_for_update();
        }
        if let Some(release) = install {
            let root = self.paths.root().to_path_buf();
            self.start_update_job(move || {
                UpdateAnswer::Installed(if kind == InstallKind::Git {
                    update::git_pull(&root)
                } else {
                    update::install(&release, &root)
                })
            });
        }
    }

    fn restart(&mut self, ctx: &egui::Context) {
        let started = Command::new(python::current_exe())
            .args(["--after-update", "--repo"])
            .arg(self.paths.root())
            .spawn();
        match started {
            Ok(_) => {
                self.allow_close = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            Err(exc) => self.status = exc.to_string(),
        }
    }

    fn startup_card(&mut self, ui: &mut egui::Ui) {
        theme::card_fill(ui, |ui| {
            theme::section_header(ui, "Startup and window", None);
            let mut login = self.autostart_state.is_installed();
            if theme::toggle_row(
                ui,
                "Start when I sign in",
                "Opens Portfolio Console after you sign in to the computer",
                &mut login,
            ) {
                self.autostart_enabled = login;
                self.apply_autostart();
            }
            theme::field(ui, "Open as");
            let mut mode = self.settings.mode().label().to_string();
            let options: Vec<(&str, &str)> = StartupMode::ALL
                .iter()
                .filter(|m| **m != StartupMode::Tray || tray::supported())
                .map(|m| (m.label(), mode_title(*m)))
                .collect();
            theme::segmented(ui, &mut mode, &options);
            if mode != self.settings.startup_mode {
                self.settings.startup_mode = mode;
                self.startup_mode = self.settings.mode();
                if self.autostart_state.is_installed() {
                    self.autostart_enabled = true;
                    self.apply_autostart();
                } else {
                    self.save_settings();
                }
            }
            ui.add_space(6.0);
            if tray::supported() {
                if theme::toggle_row(
                    ui,
                    "Icon next to the clock",
                    "Quick access to reports and automatic runs",
                    &mut self.settings.show_tray_icon,
                ) {
                    self.save_settings();
                    self.sync_tray(ui.ctx());
                }
                if theme::toggle_row(
                    ui,
                    "Keep running when the window is closed",
                    "Quit from the icon next to the clock",
                    &mut self.settings.close_to_tray,
                ) {
                    self.save_settings();
                }
                if let Some(error) = &self.tray_error {
                    theme::error(ui, error);
                }
            } else {
                theme::hint(ui, "The icon next to the clock is not available on Linux.");
            }
            if self.autostart_state == EntryState::Outdated {
                theme::hint(ui, "The sign-in entry points to an older location.");
                if ui
                    .horizontal(|ui| theme::secondary_button(ui, "Repair"))
                    .inner
                    .clicked()
                {
                    self.autostart_enabled = true;
                    self.apply_autostart();
                }
            }
        });
    }

    fn launcher_card(&mut self, ui: &mut egui::Ui) {
        theme::card_fill(ui, |ui| {
            theme::section_header(ui, "Find the app in system search", None);
            match self.launcher_state {
                EntryState::Current => {
                    theme::hint(ui, "Search for “Portfolio Console” to open the app.");
                    if ui
                        .horizontal(|ui| theme::secondary_button(ui, "Remove from search"))
                        .inner
                        .clicked()
                    {
                        self.remove_launcher();
                    }
                }
                EntryState::Outdated => {
                    theme::hint(ui, "The search entry points to an older location.");
                    if ui
                        .horizontal(|ui| theme::primary_button(ui, "Repair"))
                        .inner
                        .clicked()
                    {
                        self.install_launcher();
                    }
                }
                EntryState::Missing => {
                    theme::hint(ui, "The app is not in the system search yet.");
                    if ui
                        .horizontal(|ui| theme::primary_button(ui, "Add to search"))
                        .inner
                        .clicked()
                    {
                        self.install_launcher();
                    }
                }
            }
        });
    }

    fn risks_manual_card(&mut self, ui: &mut egui::Ui) {
        let before = self.settings.clone();
        theme::card_fill(ui, |ui| {
            theme::section_header(
                ui,
                "Risks & manual",
                Some("Read before enabling live trading or automation"),
            );
            theme::toggle_row(
                ui,
                "Hide disclaimer banners",
                "Hides warning banners (this page stays available). You remain responsible for all trades.",
                &mut self.settings.hide_disclaimers,
            );
            if self.settings.hide_disclaimers
                && theme::secondary_button(ui, "Show warnings again").clicked()
            {
                self.settings.hide_disclaimers = false;
                self.settings.disclaimer_acknowledged = false;
            }
            ui.add_space(8.0);
            for line in [
                "Not investment advice. Reports, signals, AI text and plans can be wrong.",
                "Trading can lose real money. Live orders are hazardous (bugs, bad data, slippage, fees/FX, outages).",
                "Backtests/simulations do not predict future results.",
                "You are responsible for settings, caps, keys and every order. No warranty; no liability for losses (LICENSE, docs/DISCLAIMER.md).",
            ] {
                ui.label(egui::RichText::new(tr(line)).size(crate::theme::FS_XS).color(theme::muted()));
                ui.add_space(2.0);
            }
            ui.add_space(6.0);
            let disclaimer = self.paths.root().join("docs").join("DISCLAIMER.md");
            let manual = self.paths.root().join("docs").join("MANUAL.md");
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    egui::RichText::new(trf("Disclaimer: {}", &[&disclaimer.to_string_lossy()]))
                        .size(crate::theme::FS_XS)
                        .color(theme::muted()),
                );
            });
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    egui::RichText::new(trf("Manual: {}", &[&manual.to_string_lossy()]))
                        .size(crate::theme::FS_XS)
                        .color(theme::muted()),
                );
            });
        });
        if self.settings != before {
            self.save_settings();
        }
    }

    fn console_card(&mut self, ui: &mut egui::Ui) {
        theme::card_fill(ui, |ui| {
            theme::section_header(ui, "Files", None);
            theme::field(ui, "Python command");
            ui.horizontal(|ui| {
                let edit = ui.add(
                    egui::TextEdit::singleline(&mut self.settings.python_launcher)
                        .desired_width(240.0)
                        .background_color(theme::input_bg()),
                );
                if edit.lost_focus() {
                    if self.settings.python_launcher.trim().is_empty() {
                        self.settings.python_launcher = default_launcher();
                    }
                    self.save_settings();
                    self.recheck_python();
                }
                match self.python {
                    PythonState::Ready => theme::pill_dot(ui, "Works", theme::ok()),
                    PythonState::Checking => {
                        ui.spinner();
                    }
                    PythonState::NoPackages => {
                        theme::pill_dot(ui, "Components missing", theme::warn());
                    }
                    PythonState::Missing => theme::pill_dot(ui, "Not found", theme::err()),
                }
            });
            ui.add_space(6.0);
            for (label, path) in [
                ("Program folder", self.paths.root().to_path_buf()),
                ("Settings", self.paths.config_file()),
                ("Schedule", self.paths.watchdog_file()),
                ("Keys", self.secrets_path.clone()),
            ] {
                theme::kv(ui, label, path.display().to_string());
            }
            if theme::secondary_button(ui, "Open program folder").clicked() {
                if let Err(exc) = tray::open_folder(self.paths.root()) {
                    self.status = exc;
                }
            }
        });
    }
}

fn step(ui: &mut egui::Ui, done: bool, label: &str, action: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal(|ui| {
        theme::check_mark(ui, done);
        ui.label(tr(label));
        if !done {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), action);
        }
    });
}

fn mode_title(mode: StartupMode) -> &'static str {
    match mode {
        StartupMode::Normal => "Window",
        StartupMode::Maximized => "Full window",
        StartupMode::Minimized => "Taskbar",
        StartupMode::Tray => "Hidden",
    }
}
