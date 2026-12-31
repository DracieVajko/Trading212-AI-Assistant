//! Reports browser and news headlines.

use super::*;
use crate::i18n::tr;

/// Friendly name of a known report file; other files keep their own name.
fn report_title(name: &str) -> String {
    let known = match name {
        "portfolio_decision_brief.md" => "Decision brief",
        "portfolio_intelligence_brief.md" => "Portfolio overview",
        "portfolio_deep_dive.md" => "Detailed analysis",
        "t212_portfolio_snapshot.md" => "Broker snapshot",
        "day_trader_brief.md" => "Day trading brief",
        "research_watchlist.md" => "Watchlist research",
        "portfolio_analysis.json" => "Analysis data",
        "failed_tickers.md" => "Symbols without data",
        _ => return name.to_string(),
    };
    tr(known).to_string()
}

impl ConsoleApp {
    fn last_run_summary(&self, mode: &str) -> Option<(String, String, Color32)> {
        let path = self
            .paths
            .root()
            .join("data/day_trader/trader")
            .join(format!("last_{}_run.json", mode));
        let text = std::fs::read_to_string(path).ok()?;
        let v: serde_json::Value = serde_json::from_str(&text).ok()?;
        let when = v.get("generated_at").and_then(|x| x.as_str()).unwrap_or("");
        let plan = v
            .get("plan")
            .and_then(|p| p.get("plan_status"))
            .and_then(|x| x.as_str())
            .or_else(|| v.get("plan_status").and_then(|x| x.as_str()))
            .unwrap_or("no plan");
        let sym = v
            .get("plan")
            .and_then(|p| p.get("plan_symbol"))
            .and_then(|x| x.as_str())
            .or_else(|| v.get("plan_symbol").and_then(|x| x.as_str()))
            .unwrap_or("-");
        let results = v.get("results").and_then(|x| x.as_array());
        let (status, color) = if let Some(arr) = results {
            let placed = arr
                .iter()
                .filter(|r| {
                    r.get("result")
                        .and_then(|x| x.get("status"))
                        .and_then(|s| s.as_str())
                        == Some("PLACED")
                })
                .count();
            let blocked = arr
                .iter()
                .filter(|r| {
                    r.get("result")
                        .and_then(|x| x.get("status"))
                        .and_then(|s| s.as_str())
                        == Some("BLOCKED")
                })
                .count();
            if placed > 0 {
                (format!("{placed} placed, {blocked} blocked"), theme::ok())
            } else if blocked > 0 {
                (format!("0 placed, {blocked} blocked"), theme::warn())
            } else {
                ("no orders".to_string(), theme::muted())
            }
        } else {
            ("no orders".to_string(), theme::muted())
        };
        let short_when = when.get(0..16).unwrap_or(when).replace('T', " ");
        Some((
            format!("{} � {} � {}", short_when, sym, plan),
            status,
            color,
        ))
    }

    fn last_runs_card(&self, ui: &mut egui::Ui) {
        theme::card_fill(ui, |ui| {
            theme::section_header(ui, "Last day-trader runs", Some("demo / live"));
            ui.horizontal_wrapped(|ui| {
                for mode in ["demo", "live"] {
                    ui.group(|ui| {
                        ui.set_min_width(260.0);
                        ui.label(theme::title(
                            if mode == "demo" {
                                tr("Demo")
                            } else {
                                tr("Live")
                            },
                            13.0,
                        ));
                        if let Some((detail, status, color)) = self.last_run_summary(mode) {
                            ui.label(
                                egui::RichText::new(detail)
                                    .size(crate::theme::FS_XS)
                                    .color(theme::ink_soft()),
                            );
                            ui.label(
                                egui::RichText::new(status)
                                    .size(crate::theme::FS_XS)
                                    .color(color),
                            );
                        } else {
                            theme::hint(ui, "No run saved yet.");
                        }
                    });
                }
            });
        });
    }

    pub(super) fn runs_tab(&mut self, ui: &mut egui::Ui) {
        self.last_runs_card(ui);
        ui.add_space(8.0);
        let filtered = runs::filter_entries(&self.runs, self.kind_filter, &self.run_query);
        ui.horizontal_wrapped(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.run_query)
                    .hint_text(tr("Search reports"))
                    .desired_width(220.0)
                    .background_color(theme::input_bg()),
            );
            egui::ComboBox::from_id_salt("run-kind-filter")
                .selected_text(tr(self
                    .kind_filter
                    .map(RunKind::label)
                    .unwrap_or("All types")))
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.kind_filter, None, tr("All types"));
                    for kind in RunKind::ALL {
                        ui.selectable_value(&mut self.kind_filter, Some(kind), tr(kind.label()));
                    }
                });
            if theme::secondary_button(ui, "Open folder").clicked() {
                self.open_reports_folder();
            }
        });
        ui.add_space(8.0);

        let height = (ui.available_height() - 4.0).max(320.0);
        if ui.available_width() > 720.0 {
            ui.horizontal_top(|ui| {
                let down = egui::Layout::top_down(egui::Align::LEFT);
                ui.allocate_ui_with_layout(egui::vec2(290.0, height), down, |ui| {
                    theme::card_with_margin(ui, 10, |ui| {
                        self.report_list(ui, &filtered, height - 24.0);
                    });
                });
                ui.vertical(|ui| {
                    theme::card_fill(ui, |ui| self.report_view(ui, height - 36.0));
                });
            });
        } else {
            theme::card_with_margin(ui, 10, |ui| self.report_list(ui, &filtered, 200.0));
            ui.add_space(8.0);
            theme::card_fill(ui, |ui| self.report_view(ui, (height - 260.0).max(260.0)));
        }
    }

    fn report_list(&mut self, ui: &mut egui::Ui, entries: &[RunEntry], height: f32) {
        let mut clicked = None;
        egui::ScrollArea::vertical()
            .id_salt("runs-list")
            .max_height(height)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if entries.is_empty() {
                    theme::hint(
                        ui,
                        if self.runs.is_empty() {
                            "No report yet. Press Run analysis to create one."
                        } else {
                            "No report matches the search."
                        },
                    );
                }
                for entry in entries {
                    let name = entry
                        .path
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    let selected = self.selected_run.as_deref() == Some(entry.path.as_path());
                    let when = runs::format_epoch_s(entry.modified_epoch_s);
                    let response = theme::list_item(
                        ui,
                        &report_title(&name),
                        &format!("{when} · {}", tr(entry.kind.label())),
                        selected,
                    )
                    .on_hover_text_at_pointer(entry.relative(&self.paths.reports_dir()));
                    if response.clicked() {
                        clicked = Some(entry.path.clone());
                    }
                }
            });
        if let Some(path) = clicked {
            self.open_preview(path);
        }
    }

    fn report_view(&mut self, ui: &mut egui::Ui, height: f32) {
        let Some(path) = self.selected_run.clone() else {
            ui.set_min_height(height);
            theme::hint(ui, "Choose a report on the left.");
            return;
        };
        let is_markdown = path.extension().is_some_and(|ext| ext == "md");
        ui.horizontal(|ui| {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            ui.label(theme::title(report_title(&name), crate::theme::FS_MD));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if theme::secondary_button(ui, "Copy").clicked() {
                    ui.ctx().copy_text(self.preview.clone());
                    self.status = tr("Copied").to_string();
                }
            });
        });
        if self.preview_truncated {
            theme::hint(
                ui,
                "Only the beginning is shown. Open the folder for the whole file.",
            );
        }
        ui.add_space(4.0);
        if is_markdown {
            egui::ScrollArea::vertical()
                .id_salt(&path)
                .max_height(height - 44.0)
                .auto_shrink([false, false])
                .show(ui, |ui| markdown::show(ui, "report", &self.preview));
        } else {
            theme::preview(ui, "preview", &self.preview, height - 66.0);
        }
    }

    pub(super) fn news_tab(&mut self, ui: &mut egui::Ui) {
        if self.headlines.is_empty() {
            theme::card_fill(ui, |ui| {
                theme::hint(ui, "No news yet. They arrive with the next analysis.");
            });
            return;
        }
        ui.add(
            egui::TextEdit::singleline(&mut self.news_query)
                .hint_text(tr("Search news"))
                .desired_width(260.0)
                .background_color(theme::input_bg()),
        );
        ui.add_space(8.0);
        let query = self.news_query.trim().to_lowercase();
        theme::card_fill(ui, |ui| {
            let mut shown = 0;
            for item in &self.headlines {
                let haystack = format!("{} {} {}", item.title, item.source, item.topic);
                if !haystack.to_lowercase().contains(&query) {
                    continue;
                }
                if shown > 0 {
                    theme::separator(ui);
                }
                shown += 1;
                let when = chrono::DateTime::parse_from_rfc3339(&item.published)
                    .map(|at| {
                        at.with_timezone(&chrono::Local)
                            .format("%d. %m. %H:%M")
                            .to_string()
                    })
                    .unwrap_or_default();
                let text = theme::title(&item.title, theme::FS_SM);
                if item.url.is_empty() {
                    ui.add(egui::Label::new(text).wrap_mode(egui::TextWrapMode::Wrap));
                } else {
                    let link = ui
                        .add(
                            egui::Label::new(text)
                                .wrap_mode(egui::TextWrapMode::Wrap)
                                .sense(egui::Sense::click()),
                        )
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text(&item.url);
                    if link.clicked() {
                        ui.ctx().open_url(egui::OpenUrl::new_tab(&item.url));
                    }
                }
                let topic = match item.topic.as_str() {
                    "RSS FALLBACK" => tr("Markets").to_string(),
                    "SLOVAK" => tr("Slovakia").to_string(),
                    other => other.to_string(),
                };
                let details: Vec<String> = [when, item.source.clone(), topic]
                    .into_iter()
                    .filter(|part| !part.is_empty())
                    .collect();
                ui.label(
                    RichText::new(details.join(" · "))
                        .size(crate::theme::FS_XS)
                        .color(theme::muted()),
                );
            }
            if shown == 0 {
                theme::hint(ui, "No news matches the search.");
            }
        });
    }
}
