//! "Remove temporary files": size first, confirm, then clean on a thread.

use console_core::tempclean::{self, Report};

use super::*;
use crate::i18n::{tr, trf};

#[derive(Default)]
pub(super) struct TempState {
    /// Last measured size; `None` until the card is first shown.
    size: Option<Report>,
    confirm: bool,
    job: Option<Receiver<Report>>,
    freed: Option<Report>,
}

fn targets(root: &Path) -> Vec<tempclean::Target> {
    tempclean::targets(root, &std::env::temp_dir(), &python::current_exe())
}

/// Remove the app's own leftovers older than a day, off the UI thread.
pub(super) fn clean_at_start(root: &Path) {
    let root = root.to_path_buf();
    std::thread::spawn(move || {
        tempclean::clean(&targets(&root), Some(tempclean::STARTUP_AGE));
    });
}

impl ConsoleApp {
    fn task_running(&self) -> bool {
        self.tool_job.is_some() || matches!(self.update, UpdateState::Busy(_))
    }

    pub(super) fn temp_card(&mut self, ui: &mut egui::Ui) {
        if let Some(rx) = &self.temp.job {
            match rx.try_recv() {
                Ok(report) => {
                    self.temp.freed = Some(report);
                    self.temp.job = None;
                    self.temp.size = None;
                }
                Err(TryRecvError::Empty) => ui.ctx().request_repaint(),
                Err(TryRecvError::Disconnected) => self.temp.job = None,
            }
        }
        // Screen tests must not look at the real temp folder.
        if self.temp.size.is_none() && self.temp.job.is_none() {
            self.temp.size = Some(if cfg!(test) {
                Report::default()
            } else {
                tempclean::measure(&targets(self.paths.root()))
            });
        }
        let size = self.temp.size.unwrap_or_default();
        let busy = self.task_running() || self.temp.job.is_some();
        theme::card_fill(ui, |ui| {
            theme::section_header(ui, "Remove temporary files", None);
            theme::hint(
                ui,
                "Removes only this app's temporary and cache files. Reports, history, databases, settings, keys and models stay.",
            );
            ui.add_space(4.0);
            theme::kv(ui, "Temporary files", tempclean::size_label(size.bytes));
            if let Some(freed) = self.temp.freed {
                ui.label(
                    RichText::new(trf("Freed {}", &[&tempclean::size_label(freed.bytes)]))
                        .size(theme::FS_XS)
                        .color(theme::ok()),
                );
                if freed.skipped > 0 {
                    ui.label(
                        RichText::new(trf(
                            "{} items are in use or too new and were kept",
                            &[&freed.skipped.to_string()],
                        ))
                        .size(theme::FS_XS)
                        .color(theme::muted()),
                    );
                }
            }
            if self.task_running() {
                theme::hint(ui, "Available when the running task ends.");
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.add_enabled_ui(!busy, |ui| {
                    if theme::secondary_button(ui, "Check size").clicked() {
                        self.temp.size = None;
                    }
                    if theme::danger_button(ui, "Remove temporary files").clicked() {
                        self.temp.confirm = true;
                    }
                });
                if self.temp.job.is_some() {
                    ui.spinner();
                }
            });
        });
        self.temp_dialog(ui.ctx(), size);
    }

    fn temp_dialog(&mut self, ctx: &egui::Context, size: Report) {
        if !self.temp.confirm {
            return;
        }
        let answer = egui::Modal::new(egui::Id::unique("confirm-temp")).show(ctx, |ui| {
            ui.set_max_width(420.0);
            ui.label(theme::title(tr("Remove temporary files?"), theme::FS_LG));
            ui.add_space(4.0);
            ui.label(
                RichText::new(trf(
                    "{} will be freed. Files newer than an hour are kept.",
                    &[&tempclean::size_label(size.bytes)],
                ))
                .size(theme::FS_SM),
            );
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if theme::secondary_button(ui, "Cancel").clicked() {
                    return Some(false);
                }
                if theme::danger_button(ui, "Remove").clicked() {
                    return Some(true);
                }
                None
            })
            .inner
        });
        if answer.inner == Some(true) && !self.task_running() {
            let root = self.paths.root().to_path_buf();
            let (tx, rx) = mpsc::channel();
            std::thread::spawn(move || {
                let _ = tx.send(tempclean::clean(
                    &targets(&root),
                    Some(tempclean::MANUAL_AGE),
                ));
            });
            self.temp.job = Some(rx);
            self.temp.freed = None;
        }
        if answer.inner.is_some() || answer.should_close() {
            self.temp.confirm = false;
        }
    }
}
