//! Charts drawn directly with egui's painter: equity history (live + demo,
//! range picker, hover readout) and the 14-day run activity histogram.

use chrono::{DateTime, Local};
use console_core::runs::{self, RunEntry};
use console_core::snapshots::{
    has_jump, since_reset, EquityPoint, EquityRange, PortfolioSeries, SeriesStats,
};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Vec2,
};

use crate::i18n::{tr, trf};
use crate::theme;

/// Shared range picker (1D / 1W / 1M / 6M / 1Y / YTD / MAX). Returns true
/// when the selected range changed.
pub fn range_picker(ui: &mut egui::Ui, range: &mut EquityRange) -> bool {
    let mut changed = false;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for option in EquityRange::ALL {
            let selected = *range == option;
            if theme::chip(ui, option.label(), selected)
                .on_hover_text(tr(option.description()))
                .clicked()
                && !selected
            {
                *range = option;
                changed = true;
            }
        }
    });
    changed
}

/// Two independent equity charts (live and demo each keep their own scale).
pub fn equity_charts(ui: &mut egui::Ui, series: &PortfolioSeries, range: EquityRange, height: f32) {
    let live = range.filter(&series.live);
    let (demo, reset) = since_reset(range.filter(&series.demo));
    if live.is_empty() && demo.is_empty() {
        theme::hint(ui, "No report yet. Press Run analysis to create one.");
        return;
    }
    if let Some(first) = series
        .live
        .first()
        .filter(|_| range.is_longer_than(&series.live))
    {
        theme::hint(
            ui,
            &trf(
                "History is saved only from {} ({} points). Longer ranges show the same because older snapshots do not exist yet. Keep daily runs enabled to build history.",
                &[&first.at.format("%d. %m. %Y").to_string(), &series.live.len().to_string()],
            ),
        );
    }

    if let Some(first) = demo.first().filter(|_| reset) {
        theme::hint(
            ui,
            &trf(
                "Demo account was reset on {} (demo line starts there; live history is separate).",
                &[&first.at.format("%d. %m. %Y").to_string()],
            ),
        );
    }

    if ui.available_width() > 720.0 {
        ui.spacing_mut().item_spacing.x = 28.0;
        ui.columns(2, |columns| {
            for column in columns.iter_mut() {
                column.spacing_mut().item_spacing.x = 8.0;
            }
            series_chart(
                &mut columns[0],
                "equity-live",
                &live,
                theme::accent(),
                "Live account",
                range,
                height,
            );
            series_chart(
                &mut columns[1],
                "equity-demo",
                &demo,
                theme::warn(),
                "Demo account",
                range,
                height,
            );
        });
    } else {
        series_chart(
            ui,
            "equity-live",
            &live,
            theme::accent(),
            "Live account",
            range,
            height,
        );
        ui.add_space(10.0);
        series_chart(
            ui,
            "equity-demo",
            &demo,
            theme::warn(),
            "Demo account",
            range,
            height,
        );
    }
}

/// One labelled equity chart with its own scale, hover readout and stats.
pub fn series_chart(
    ui: &mut egui::Ui,
    _id: &str,
    points: &[&EquityPoint],
    color: Color32,
    label: &str,
    range: EquityRange,
    height: f32,
) {
    ui.horizontal(|ui| {
        let (dot, _) = ui.allocate_exact_size(Vec2::new(8.0, 8.0), Sense::hover());
        ui.painter().circle_filled(dot.center(), 4.0, color);
        ui.label(
            egui::RichText::new(tr(label))
                .size(crate::theme::FS_SM)
                .strong()
                .color(color),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if let Some(last) = points.last() {
                ui.label(
                    egui::RichText::new(theme::euro(last.equity))
                        .size(crate::theme::FS_LG)
                        .strong()
                        .color(theme::ink()),
                );
            }
        });
    });

    let stats = SeriesStats::from_points(points);
    if let Some(stats) = &stats {
        ui.horizontal_wrapped(|ui| {
            let positive = stats.change > 0.0;
            let negative = stats.change < 0.0;
            let delta_color = if positive {
                theme::ok()
            } else if negative {
                theme::err()
            } else {
                theme::muted()
            };
            let jump = has_jump(points);
            let text = if jump {
                theme::euro_signed(stats.change)
            } else {
                format!(
                    "{} · {}",
                    theme::euro_signed(stats.change),
                    theme::percent(stats.change_pct)
                )
            };
            theme::pill(ui, &text, delta_color);
            if jump {
                theme::hint(ui, "includes a deposit or an account reset");
            }
            if let Some(added) = stats.added.filter(|added| added.abs() >= 0.01) {
                let text = if added > 0.0 {
                    "without {} paid in"
                } else {
                    "without {} withdrawn"
                };
                theme::hint(ui, &trf(text, &[&theme::euro(added.abs())]));
            }
            if let (Some(first), Some(last)) = (points.first(), points.last()) {
                let format = if range == EquityRange::Day {
                    "%d. %m. %H:%M"
                } else {
                    "%d. %m."
                };
                theme::hint(
                    ui,
                    &trf(
                        "{} to {}",
                        &[
                            &first.at.format(format).to_string(),
                            &last.at.format(format).to_string(),
                        ],
                    ),
                );
            }
        });
    }

    if points.is_empty() {
        theme::hint(ui, "No report yet. Press Run analysis to create one.");
        return;
    }
    // The paid-in line would flatten the small moves of a day or a week.
    let paid: Vec<(i64, f64)> = if matches!(range, EquityRange::Day | EquityRange::Week) {
        Vec::new()
    } else {
        points
            .iter()
            .filter_map(|p| Some((p.at.timestamp(), p.paid?.net)))
            .collect()
    };
    if !paid.is_empty() {
        theme::hint(ui, "Dashed line: your own money paid in");
    }

    let (response, painter) = ui.allocate_painter(
        Vec2::new(ui.available_width(), height.max(100.0)),
        Sense::hover(),
    );
    let rect = response.rect;
    let plot = Rect::from_min_max(
        egui::pos2(rect.left() + 46.0, rect.top() + 8.0),
        egui::pos2(rect.right() - 8.0, rect.bottom() - 18.0),
    );

    let min_t = points.first().map(|p| p.at.timestamp()).unwrap_or(0);
    let max_t = points.last().map(|p| p.at.timestamp()).unwrap_or(min_t + 1);
    let min_v = points
        .iter()
        .map(|p| p.equity)
        .chain(paid.iter().map(|(_, net)| *net))
        .fold(f64::INFINITY, f64::min);
    let max_v = points
        .iter()
        .map(|p| p.equity)
        .chain(paid.iter().map(|(_, net)| *net))
        .fold(f64::NEG_INFINITY, f64::max);
    let span = (max_v - min_v).max(max_v.abs() * 0.015).max(1.0);
    let lo = if min_v >= 0.0 {
        (min_v - span * 0.12).max(0.0)
    } else {
        min_v - span * 0.12
    };
    let hi = max_v + span * 0.12;

    let x_of = |ts: i64| {
        if max_t <= min_t {
            plot.center().x
        } else {
            plot.left() + (ts - min_t) as f32 / (max_t - min_t) as f32 * plot.width()
        }
    };
    let y_of = |value: f64| {
        plot.bottom() - ((value - lo) / (hi - lo).max(f64::EPSILON)) as f32 * plot.height()
    };

    // Horizontal grid + value labels.
    for step in 0..=3 {
        let value = lo + (hi - lo) * step as f64 / 3.0;
        let y = y_of(value);
        painter.line_segment(
            [egui::pos2(plot.left(), y), egui::pos2(plot.right(), y)],
            Stroke::new(1.0, theme::border().gamma_multiply(0.75)),
        );
        painter.text(
            egui::pos2(plot.left() - 6.0, y),
            Align2::RIGHT_CENTER,
            format!("{value:.0}"),
            FontId::proportional(crate::theme::FS_XS),
            theme::muted(),
        );
    }

    let screen_points: Vec<Pos2> = points
        .iter()
        .map(|point| egui::pos2(x_of(point.at.timestamp()), y_of(point.equity)))
        .collect();

    if screen_points.len() >= 2 {
        // A strip of quads: a single polygon is only filled correctly when it
        // is convex, which a value history never is.
        let mut area = egui::Mesh::default();
        for (index, point) in screen_points.iter().enumerate() {
            // Strength follows the height, so neighbouring quads blend.
            let height = (plot.bottom() - point.y) / plot.height().max(1.0);
            area.colored_vertex(*point, color.gamma_multiply(0.03 + 0.24 * height));
            area.colored_vertex(
                egui::pos2(point.x, plot.bottom()),
                color.gamma_multiply(0.03),
            );
            if index > 0 {
                let base = index as u32 * 2;
                area.add_triangle(base - 2, base - 1, base);
                area.add_triangle(base - 1, base, base + 1);
            }
        }
        painter.add(Shape::mesh(area));
        painter.add(Shape::line(screen_points.clone(), Stroke::new(2.0, color)));
    }

    if paid.len() >= 2 {
        // Steps: the money arrives at once, not gradually.
        let mut steps = Vec::with_capacity(paid.len() * 2);
        for (index, (at, net)) in paid.iter().enumerate() {
            if index > 0 {
                steps.push(egui::pos2(x_of(*at), y_of(paid[index - 1].1)));
            }
            steps.push(egui::pos2(x_of(*at), y_of(*net)));
        }
        painter.extend(Shape::dashed_line(
            &steps,
            Stroke::new(1.5, theme::ink_soft()),
            6.0,
            4.0,
        ));
    }

    // Min and max markers.
    if let Some((index, point)) = points.iter().enumerate().max_by(|a, b| {
        a.1.equity
            .partial_cmp(&b.1.equity)
            .unwrap_or(std::cmp::Ordering::Equal)
    }) {
        let pos = screen_points[index];
        painter.circle_filled(pos, 3.0, color);
        let label = trf("highest {}", &[&theme::euro(point.equity)]);
        painter.text(
            egui::pos2(
                pos.x.clamp(plot.left() + 66.0, plot.right() - 66.0),
                (pos.y - 7.0).max(plot.top() + 6.0),
            ),
            Align2::CENTER_BOTTOM,
            label,
            FontId::proportional(crate::theme::FS_XS),
            color,
        );
    }
    if let Some((index, point)) = points.iter().enumerate().min_by(|a, b| {
        a.1.equity
            .partial_cmp(&b.1.equity)
            .unwrap_or(std::cmp::Ordering::Equal)
    }) {
        let pos = screen_points[index];
        painter.circle_stroke(pos, 2.8, Stroke::new(1.2, color.gamma_multiply(0.7)));
        let label = trf("lowest {}", &[&theme::euro(point.equity)]);
        painter.text(
            egui::pos2(
                pos.x.clamp(plot.left() + 66.0, plot.right() - 66.0),
                (pos.y + 6.0).min(plot.bottom() - 4.0),
            ),
            Align2::CENTER_TOP,
            label,
            FontId::proportional(crate::theme::FS_XS),
            theme::muted(),
        );
    }

    if let Some(last) = screen_points.last() {
        painter.circle_filled(*last, 3.5, color);
    }

    // X labels: first and last timestamp.
    let date_format = if range == EquityRange::Day {
        "%d. %m. %H:%M"
    } else {
        "%d. %m."
    };
    painter.text(
        egui::pos2(plot.left(), plot.bottom() + 5.0),
        Align2::LEFT_TOP,
        DateTime::from_timestamp(min_t, 0)
            .map(|dt| dt.with_timezone(&Local).format(date_format).to_string())
            .unwrap_or_default(),
        FontId::proportional(crate::theme::FS_XS),
        theme::muted(),
    );
    painter.text(
        egui::pos2(plot.right(), plot.bottom() + 5.0),
        Align2::RIGHT_TOP,
        DateTime::from_timestamp(max_t, 0)
            .map(|dt| dt.with_timezone(&Local).format(date_format).to_string())
            .unwrap_or_default(),
        FontId::proportional(crate::theme::FS_XS),
        theme::muted(),
    );

    // Hover: crosshair, dot and tooltip.
    if let Some(pointer) = response.hover_pos() {
        if plot.expand2(Vec2::new(0.0, 6.0)).contains(pointer) {
            let mut nearest = 0usize;
            let mut best = f32::INFINITY;
            for (index, pos) in screen_points.iter().enumerate() {
                let distance = (pos.x - pointer.x).abs();
                if distance < best {
                    best = distance;
                    nearest = index;
                }
            }
            let point = points[nearest];
            let pos = screen_points[nearest];
            painter.line_segment(
                [
                    egui::pos2(pos.x, plot.top()),
                    egui::pos2(pos.x, plot.bottom()),
                ],
                Stroke::new(1.0, color.gamma_multiply(0.55)),
            );
            painter.circle_filled(pos, 4.0, color);
            painter.circle_stroke(pos, 5.0, Stroke::new(1.5, theme::bg()));

            // The same result as in the summary, up to this report.
            let change =
                point.equity - points[0].equity - point.added_since(points[0]).unwrap_or(0.0);
            let mut text = format!(
                "{}\n{}   {}",
                point.at.format("%d. %m. %Y %H:%M"),
                theme::euro(point.equity),
                theme::euro_signed(change)
            );
            if let Some(paid) = point.paid {
                text.push('\n');
                text.push_str(&trf("paid in {}", &[&theme::euro(paid.net)]));
            }
            let galley = painter.layout(
                text,
                FontId::proportional(crate::theme::FS_XS),
                theme::ink(),
                f32::INFINITY,
            );
            let size = galley.size() + Vec2::new(16.0, 10.0);
            let mut left = pos.x + 12.0;
            if left + size.x > rect.right() {
                left = pos.x - size.x - 12.0;
            }
            left = left.max(rect.left() + 2.0);
            let top = (pointer.y - size.y / 2.0).clamp(rect.top(), rect.bottom() - size.y);
            let box_rect = Rect::from_min_size(egui::pos2(left, top), size);
            painter.rect(
                box_rect,
                CornerRadius::same(8),
                theme::surface(),
                Stroke::new(1.0, theme::border_strong()),
                StrokeKind::Inside,
            );
            painter.galley(box_rect.min + Vec2::new(8.0, 5.0), galley, theme::ink());
        }
    }
}

/// 14-day activity chart: grid, rounded bars, hover readout and a summary.
pub fn draw_activity_chart(ui: &mut egui::Ui, entries: &[RunEntry]) {
    let today = Local::now().date_naive();
    let days = runs::runs_per_day(entries, today, 14);
    let max = days.iter().map(|day| day.count).max().unwrap_or(0).max(1);
    let width = ui.available_width().min(900.0);
    let (response, painter) = ui.allocate_painter(Vec2::new(width, 150.0), Sense::hover());
    let rect = response.rect;
    let label_height = 18.0;
    let plot = Rect::from_min_max(
        egui::pos2(rect.left() + 28.0, rect.top() + 18.0),
        egui::pos2(rect.right() - 4.0, rect.bottom() - label_height),
    );

    for (fraction, value) in [(0.0, 0), (0.5, max / 2), (1.0, max)] {
        let y = plot.bottom() - plot.height() * fraction;
        painter.line_segment(
            [egui::pos2(plot.left(), y), egui::pos2(plot.right(), y)],
            Stroke::new(1.0, theme::border().gamma_multiply(0.75)),
        );
        painter.text(
            egui::pos2(plot.left() - 6.0, y),
            Align2::RIGHT_CENTER,
            value.to_string(),
            FontId::proportional(crate::theme::FS_XS),
            theme::muted(),
        );
    }

    let slot = plot.width() / days.len().max(1) as f32;
    let hovered = response
        .hover_pos()
        .filter(|pos| plot.expand2(Vec2::new(0.0, 6.0)).contains(*pos))
        .map(|pos| (((pos.x - plot.left()) / slot).floor() as usize).min(days.len() - 1));

    for (index, day) in days.iter().enumerate() {
        let left = plot.left() + index as f32 * slot + slot * 0.22;
        let right = plot.left() + (index + 1) as f32 * slot - slot * 0.22;
        let is_hovered = hovered == Some(index);
        if day.count > 0 {
            let height = (day.count as f32 / max as f32) * plot.height();
            let bar = Rect::from_min_max(
                egui::pos2(left, plot.bottom() - height),
                egui::pos2(right, plot.bottom()),
            );
            let color = if is_hovered {
                theme::ink()
            } else if index + 1 == days.len() {
                theme::accent()
            } else {
                theme::accent().gamma_multiply(0.55)
            };
            painter.rect_filled(
                bar,
                CornerRadius {
                    nw: 3,
                    ne: 3,
                    sw: 0,
                    se: 0,
                },
                color,
            );
        } else if is_hovered {
            painter.rect_filled(
                Rect::from_min_max(
                    egui::pos2(left, plot.bottom() - 2.0),
                    egui::pos2(right, plot.bottom()),
                ),
                CornerRadius::same(1),
                theme::border_strong(),
            );
        }
        if index % 2 == 0 {
            painter.text(
                egui::pos2((left + right) / 2.0, plot.bottom() + 3.0),
                Align2::CENTER_TOP,
                day.date.format("%d").to_string(),
                FontId::proportional(crate::theme::FS_XS),
                theme::muted(),
            );
        }
    }

    if let Some(index) = hovered {
        if let Some(day) = days.get(index) {
            painter.text(
                egui::pos2(plot.left(), rect.top()),
                Align2::LEFT_TOP,
                format!("{}: {}", day.date.format("%d. %m."), day.count),
                FontId::proportional(crate::theme::FS_XS),
                theme::ink(),
            );
        }
    }

    let total: usize = days.iter().map(|day| day.count).sum();
    theme::hint(ui, &trf("{} files in 14 days", &[&total.to_string()]));
}
