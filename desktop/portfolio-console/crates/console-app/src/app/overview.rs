//! Dashboard and Portfolio: values, positions, automation state.

use console_core::holdings::Holding;
use console_core::snapshots::{has_jump, since_reset};

use super::*;
use crate::i18n::{tr, trf};

struct Tile {
    label: &'static str,
    value: String,
    note: String,
    color: Color32,
}

/// Space the seven period buttons need in one row.
const RANGE_WIDTH: f32 = 380.0;

impl ConsoleApp {
    pub(super) fn disclaimer_banner(&mut self, ui: &mut egui::Ui) {
        if self.settings.hide_disclaimers || self.settings.disclaimer_acknowledged {
            return;
        }
        theme::card_fill(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(tr("Risk warning"))
                        .size(crate::theme::FS_SM)
                        .color(theme::warn())
                        .strong(),
                );
            });
            ui.add_space(4.0);
            ui.add(
                egui::Label::new(
                    egui::RichText::new(tr(
                        "Personal research tool, not investment advice. Trading can lose real money. Live orders, automation, bad data, fees/FX and bugs can cause unintended losses. You are responsible for every setting and order. No warranty, no liability for damages (see docs/DISCLAIMER.md).",
                    ))
                    .size(crate::theme::FS_XS)
                    .color(theme::muted()),
                )
                .wrap(),
            );
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                if theme::primary_button(ui, "I understand").clicked() {
                    self.settings.disclaimer_acknowledged = true;
                    self.save_settings();
                }
                if theme::secondary_button(ui, "Hide warnings").clicked() {
                    self.settings.hide_disclaimers = true;
                    self.save_settings();
                }
                ui.label(
                    egui::RichText::new(tr("You can re-enable in App > Risks & manual."))
                        .size(crate::theme::FS_XS)
                        .color(theme::muted()),
                );
            });
        });
        ui.add_space(10.0);
    }

    fn account_tile(&self, demo: bool) -> Tile {
        let (points, label) = if demo {
            (&self.series.demo, "Demo account")
        } else {
            (&self.series.live, "Live account")
        };
        let mut visible = self.equity_range.filter(points);
        if demo {
            visible = since_reset(visible).0;
        }
        match (points.last(), SeriesStats::from_points(&visible)) {
            (Some(last), Some(stats)) => Tile {
                label,
                value: theme::euro(last.equity),
                note: format!(
                    "{}{} {}",
                    theme::euro_signed(stats.change),
                    // A percentage across a deposit would not be a result.
                    if has_jump(&visible) {
                        String::new()
                    } else {
                        format!(" · {}", theme::percent(stats.change_pct))
                    },
                    visible
                        .first()
                        .map(|p| trf("since {}", &[&p.at.format("%d. %m.").to_string()]))
                        .unwrap_or_default()
                ),
                color: theme::change(stats.change),
            },
            (Some(last), None) => Tile {
                label,
                value: theme::euro(last.equity),
                note: trf(
                    "last report {}",
                    &[&last.at.format("%d. %m. %H:%M").to_string()],
                ),
                color: theme::muted(),
            },
            _ => Tile {
                label,
                value: "—".to_string(),
                note: tr("No report yet").to_string(),
                color: theme::muted(),
            },
        }
    }

    /// The owner's own money in the live account and what became of it.
    fn paid_tile(&self) -> Option<Tile> {
        let last = self.series.latest_live()?;
        let paid = last.paid?;
        let result = last.result();
        Some(Tile {
            label: "Your own money paid in",
            value: theme::euro(paid.net),
            note: result
                .map(|(euro, pct)| {
                    let text = format!("{} · {}", theme::euro_signed(euro), theme::percent(pct));
                    trf("result {}", &[&text])
                })
                .unwrap_or_default(),
            color: theme::change(result.map(|(euro, _)| euro).unwrap_or(0.0)),
        })
    }

    fn tiles(&self) -> Vec<Tile> {
        let now = chrono::Local::now().naive_local();
        let next = self.watchdog.next_run(now);
        let running = self.automation_running();
        let trading = Trading::read(&self.config);
        let mut tiles = vec![self.account_tile(false)];
        tiles.extend(self.paid_tile());
        tiles.extend([
            self.account_tile(true),
            Tile {
                label: "Next automatic run",
                value: match next {
                    Some(at) if running => at.format("%H:%M").to_string(),
                    _ => tr("Off").to_string(),
                },
                note: if running {
                    describe_next(next, now)
                } else {
                    tr("Automatic runs are stopped").to_string()
                },
                color: theme::muted(),
            },
            Tile {
                label: "Automatic orders",
                value: tr(trading.headline()).to_string(),
                note: trading.limits(),
                color: if trading.live() {
                    theme::warn()
                } else {
                    theme::muted()
                },
            },
        ]);
        tiles
    }

    pub(super) fn dashboard(&mut self, ui: &mut egui::Ui) {
        self.setup_card(ui);
        self.disclaimer_banner(ui);

        let tiles = self.tiles();
        let columns = match ui.available_width() {
            w if w > 1000.0 => tiles.len(),
            w if w > 720.0 => 3,
            w if w > 460.0 => 2,
            _ => 1,
        };
        for row in tiles.chunks(columns) {
            ui.columns(columns, |cols| {
                for (col, tile) in cols.iter_mut().zip(row) {
                    theme::card_with_margin(col, 14, |ui| {
                        ui.set_min_height(74.0);
                        ui.spacing_mut().item_spacing.y = 4.0;
                        ui.label(
                            RichText::new(tr(tile.label))
                                .size(crate::theme::FS_SM)
                                .color(theme::muted()),
                        );
                        ui.label(theme::title(&tile.value, crate::theme::FS_XL));
                        ui.add(
                            egui::Label::new(
                                RichText::new(&tile.note)
                                    .size(crate::theme::FS_XS)
                                    .color(tile.color),
                            )
                            .wrap_mode(egui::TextWrapMode::Wrap),
                        );
                    });
                }
            });
            ui.add_space(8.0);
        }

        let widgets = self.settings.widgets.clone();
        for (index, id) in widgets.iter().enumerate() {
            let zone = ui.scope(|ui| self.widget_card(ui, id)).response;
            if zone
                .dnd_hover_payload::<String>()
                .is_some_and(|p| *p != *id)
            {
                ui.painter().rect_stroke(
                    zone.rect,
                    theme::RADIUS_CARD,
                    egui::Stroke::new(2.0, theme::accent()),
                    egui::StrokeKind::Inside,
                );
            }
            if let Some(payload) = zone.dnd_release_payload::<String>() {
                self.move_widget(&payload, index);
            }
            ui.add_space(8.0);
        }

        ui.horizontal(|ui| {
            ui.menu_button(tr("Choose panels"), |ui| {
                for (id, label) in WIDGETS {
                    let mut shown = self.settings.widgets.iter().any(|w| w == id);
                    if ui.checkbox(&mut shown, tr(label)).changed() {
                        if shown {
                            self.settings.widgets.push((*id).to_string());
                        } else {
                            self.settings.widgets.retain(|w| w != id);
                        }
                        self.save_settings();
                    }
                }
                ui.separator();
                if ui.button(tr("Reset layout")).clicked() {
                    self.settings.widgets = default_widgets();
                    self.save_settings();
                }
            });
            theme::hint(ui, "Drag a panel by its handle to change the order.");
        });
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
        theme::card_fill(ui, |ui| {
            let one_row = ui.available_width() > RANGE_WIDTH + 200.0;
            ui.horizontal(|ui| {
                ui.dnd_drag_source(
                    egui::Id::unique(("widget-drag", id)),
                    id.to_string(),
                    theme::drag_handle,
                );
                ui.label(theme::title(tr(widget_label(id)), crate::theme::FS_MD));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if theme::icon_button(ui, theme::IconKind::Close, "Hide this panel").clicked() {
                        self.settings.widgets.retain(|w| w != id);
                        self.save_settings();
                    }
                    if id == "equity" && one_row {
                        self.range_control(ui);
                    }
                });
            });
            if id == "equity" && !one_row {
                self.range_control(ui);
            }
            ui.add_space(4.0);
            match id {
                "equity" => charts::equity_charts(ui, &self.series, self.equity_range, 170.0),
                "holdings" => {
                    holdings_table(ui, &self.holdings, Some(6));
                    if self.holdings.len() > 6
                        && theme::secondary_button(ui, "Show all positions").clicked()
                    {
                        self.tab = Tab::Portfolio;
                    }
                }
                "account" => self.widget_account(ui),
                "activity" => charts::draw_activity_chart(ui, &self.runs),
                "watchdog" => self.widget_watchdog(ui),
                "digest" => self.widget_digest(ui),
                "log" => theme::preview(ui, "watchdog-log", &self.watchdog_log_tail(), 170.0),
                _ => theme::hint(ui, "Unknown panel."),
            }
        });
    }

    fn range_control(&mut self, ui: &mut egui::Ui) {
        let mut range = self.equity_range;
        // The parent row may be right-to-left; keep the ranges in reading order.
        let width = RANGE_WIDTH.min(ui.available_width());
        ui.allocate_ui_with_layout(
            egui::vec2(width, 28.0),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                if charts::range_picker(ui, &mut range) {
                    self.equity_range = range;
                    self.settings.equity_range = range.label().to_string();
                    self.save_settings();
                }
            },
        );
    }

    fn widget_account(&mut self, ui: &mut egui::Ui) {
        let trading = Trading::read(&self.config);
        for (label, value) in trading.rows() {
            theme::kv(ui, label, value);
        }
        ui.add_space(4.0);
        if theme::secondary_button(ui, "Change limits").clicked() {
            self.tab = Tab::Config;
        }
    }

    fn widget_watchdog(&mut self, ui: &mut egui::Ui) {
        let now = chrono::Local::now().naive_local();
        let running = self.automation_running();
        ui.horizontal(|ui| {
            if running {
                theme::pill_dot(ui, "Running", theme::ok());
            } else {
                theme::pill_dot(ui, "Stopped", theme::muted());
            }
            if running {
                if theme::secondary_button(ui, "Stop").clicked() {
                    self.spawn_watchdog("stop", true);
                }
            } else if theme::primary_button(ui, "Start").clicked() {
                self.spawn_watchdog("start", false);
            }
            if theme::secondary_button(ui, "Edit schedule").clicked() {
                self.tab = Tab::Schedule;
            }
        });
        ui.add_space(4.0);
        theme::kv(
            ui,
            "Next run",
            describe_next(self.watchdog.next_run(now), now),
        );
        theme::kv(ui, "Times", self.watchdog.sorted_runs().join("  "));
        theme::kv(ui, "Command", &self.watchdog.command);
    }

    fn widget_digest(&mut self, ui: &mut egui::Ui) {
        let Some(path) = runs::latest_digest(&self.paths.reports_dir()) else {
            theme::hint(ui, "No report yet. Press Run analysis to create one.");
            return;
        };
        match runs::preview(&path, 60_000) {
            Ok((text, _)) => {
                egui::ScrollArea::vertical()
                    .id_salt("digest")
                    .max_height(260.0)
                    .show(ui, |ui| markdown::show(ui, "digest", &text));
                ui.add_space(4.0);
                if theme::secondary_button(ui, "Open in Reports").clicked() {
                    self.open_preview(path);
                    self.tab = Tab::Runs;
                }
            }
            Err(exc) => theme::error(ui, &exc),
        }
    }

    pub(super) fn portfolio_tab(&mut self, ui: &mut egui::Ui) {
        theme::card_fill(ui, |ui| {
            let one_row = ui.available_width() > RANGE_WIDTH + 200.0;
            ui.horizontal(|ui| {
                ui.label(theme::title(tr("Portfolio value"), crate::theme::FS_MD));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if one_row {
                        self.range_control(ui);
                    }
                });
            });
            if !one_row {
                self.range_control(ui);
            }
            ui.add_space(4.0);
            charts::equity_charts(ui, &self.series, self.equity_range, 210.0);
        });
        self.paid_card(ui);
        ui.add_space(12.0);
        theme::card_fill(ui, |ui| {
            theme::section_header(
                ui,
                "Positions",
                Some(&trf(
                    "{} open, from the latest report",
                    &[&self.holdings.len().to_string()],
                )),
            );
            holdings_table(ui, &self.holdings, None);
        });
        ui.add_space(12.0);
        theme::card_fill(ui, |ui| {
            theme::section_header(ui, "History", Some("account value in each report"));
            self.history_table(ui);
        });
    }

    fn paid_card(&self, ui: &mut egui::Ui) {
        let Some((last, paid)) = self
            .series
            .latest_live()
            .and_then(|last| Some((last, last.paid?)))
        else {
            return;
        };
        ui.add_space(12.0);
        theme::card_fill(ui, |ui| {
            theme::section_header(
                ui,
                "Your own money",
                Some("live account since it was opened, from the broker's transactions"),
            );
            if let Some(value) = paid.deposits {
                theme::kv(ui, "Paid in", theme::euro(value));
            }
            if let Some(value) = paid.withdrawals {
                theme::kv(ui, "Withdrawn", theme::euro(value));
            }
            theme::kv(ui, "Still in the account", theme::euro(paid.net));
            theme::kv(ui, "Account value now", theme::euro(last.equity));
            if let Some((euro, pct)) = last.result() {
                let text = format!("{} · {}", theme::euro_signed(euro), theme::percent(pct));
                theme::kv(ui, "Profit or loss", text);
            }
        });
    }

    fn history_table(&mut self, ui: &mut egui::Ui) {
        let mut rows: std::collections::BTreeMap<i64, (Option<f64>, Option<f64>)> =
            std::collections::BTreeMap::new();
        for point in &self.series.live {
            rows.entry(point.at.timestamp() / 60).or_default().0 = Some(point.equity);
        }
        for point in &self.series.demo {
            rows.entry(point.at.timestamp() / 60).or_default().1 = Some(point.equity);
        }
        if rows.is_empty() {
            theme::hint(ui, "No report yet. Press Run analysis to create one.");
            return;
        }
        egui::ScrollArea::vertical()
            .id_salt("snapshot-history")
            .max_height(300.0)
            .show(ui, |ui| {
                theme::table(ui, "history", &["Time", "Live", "Demo"], &[1, 2], |ui| {
                    for (key, (live, demo)) in rows.iter().rev().take(100) {
                        let at = chrono::DateTime::from_timestamp(key * 60, 0)
                            .map(|dt| dt.with_timezone(&chrono::Local))
                            .map(|dt| dt.format("%d. %m. %Y %H:%M").to_string())
                            .unwrap_or_default();
                        theme::cell(ui, &at, theme::ink_soft());
                        for value in [live, demo] {
                            let text = value.map(theme::euro).unwrap_or_else(|| "—".into());
                            theme::number_cell(ui, &text, theme::ink());
                        }
                        ui.end_row();
                    }
                });
            });
    }
}

/// Positions as a table; `limit` shortens it for the dashboard.
fn holdings_table(ui: &mut egui::Ui, holdings: &[Holding], limit: Option<usize>) {
    if holdings.is_empty() {
        theme::hint(
            ui,
            "No positions yet. They appear after the first analysis with a connected broker.",
        );
        return;
    }
    let wide = ui.available_width() > 620.0;
    // The name column takes what the figures leave, so rows span the panel.
    let name_width = (ui.available_width() - if wide { 455.0 } else { 290.0 }).max(90.0);
    let largest = holdings
        .iter()
        .filter_map(|h| h.value)
        .fold(0.0_f64, f64::max);
    let mut heads = vec!["Position", "Value", "Profit / loss"];
    let mut right = vec![1, 2];
    if wide {
        heads.extend(["Share", "Signal"]);
        right.push(3);
    }
    egui::ScrollArea::horizontal()
        .id_salt(("positions", limit))
        .show(ui, |ui| {
            theme::table(ui, "positions", &heads, &right, |ui| {
                for item in holdings.iter().take(limit.unwrap_or(usize::MAX)) {
                    ui.horizontal(|ui| {
                        ui.set_min_width(name_width);
                        ui.label(theme::title(&item.ticker, crate::theme::FS_SM));
                        if wide {
                            let name: String = item.company.chars().take(34).collect();
                            ui.label(
                                RichText::new(name)
                                    .size(crate::theme::FS_SM)
                                    .color(theme::muted()),
                            );
                        }
                    });
                    let money = |v: Option<f64>| v.map(theme::euro).unwrap_or_else(|| "—".into());
                    theme::number_cell(ui, &money(item.value), theme::ink());
                    let profit = item.profit.unwrap_or(0.0);
                    let text = match (item.profit, item.profit_pct) {
                        (Some(p), Some(pct)) => {
                            format!("{}  ({})", theme::euro_signed(p), theme::percent(pct))
                        }
                        (Some(p), None) => theme::euro_signed(p),
                        _ => "—".to_string(),
                    };
                    theme::number_cell(ui, &text, theme::change(profit));
                    if wide {
                        let share = item.weight.unwrap_or(0.0);
                        let fill = item.value.unwrap_or(0.0) / largest.max(1.0);
                        theme::share_cell(ui, share, fill as f32);
                        theme::cell(ui, &item.signal, theme::ink_soft());
                    }
                    ui.end_row();
                }
            });
        });
}
