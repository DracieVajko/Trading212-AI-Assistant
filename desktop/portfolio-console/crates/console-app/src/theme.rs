//! Design system for the console: colour tokens, spacing and small reusable
//! widgets so every screen looks and behaves the same.
//!
//! The visual language follows the OpenDesign manuscript: deep slate canvas,
//! a narrow navigation rail, rounded cards, emerald accents and quiet borders.

use eframe::egui::{
    self, Color32, CornerRadius, FontId, Margin, RichText, Sense, Stroke, StrokeKind, TextStyle,
    Vec2,
};

// ------------------------------------------------------------- palette ---
pub const BG: Color32 = Color32::from_rgb(10, 15, 18);
pub const SIDEBAR_BG: Color32 = Color32::from_rgb(11, 17, 20);
pub const SURFACE: Color32 = Color32::from_rgb(17, 24, 28);
pub const SURFACE_ALT: Color32 = Color32::from_rgb(22, 31, 36);
pub const SURFACE_HOVER: Color32 = Color32::from_rgb(28, 40, 46);
pub const BORDER: Color32 = Color32::from_rgb(34, 48, 56);
pub const BORDER_STRONG: Color32 = Color32::from_rgb(46, 64, 73);
pub const INK: Color32 = Color32::from_rgb(233, 242, 239);
pub const INK_SOFT: Color32 = Color32::from_rgb(179, 196, 192);
pub const MUTED: Color32 = Color32::from_rgb(127, 148, 143);
pub const ACCENT: Color32 = Color32::from_rgb(63, 216, 180);
pub const ACCENT_DIM: Color32 = Color32::from_rgb(29, 107, 92);
pub const ACCENT_BG: Color32 = Color32::from_rgb(19, 43, 41);
pub const OK: Color32 = Color32::from_rgb(95, 211, 191);
pub const WARN: Color32 = Color32::from_rgb(242, 193, 78);
pub const ERR: Color32 = Color32::from_rgb(255, 138, 128);
pub const INPUT_BG: Color32 = Color32::from_rgb(12, 19, 22);
pub const TERMINAL_BG: Color32 = Color32::from_rgb(8, 13, 15);
pub const TERMINAL_INK: Color32 = Color32::from_rgb(159, 182, 177);

pub const RADIUS_CARD: u8 = 14;
pub const RADIUS_CTRL: u8 = 8;
pub const SIDEBAR_WIDTH: f32 = 218.0;

/// Apply the console look (dark, dense but airy) to the whole context.
pub fn install(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = BG;
    visuals.window_fill = SURFACE;
    visuals.extreme_bg_color = TERMINAL_BG;
    visuals.faint_bg_color = SURFACE_ALT;
    visuals.override_text_color = Some(INK);
    visuals.hyperlink_color = ACCENT;
    visuals.window_stroke = Stroke::new(1.0, BORDER);
    visuals.window_corner_radius = CornerRadius::same(RADIUS_CARD);
    visuals.menu_corner_radius = CornerRadius::same(10);

    visuals.widgets.noninteractive.bg_fill = SURFACE;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, BORDER);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, INK);

    visuals.widgets.inactive.bg_fill = SURFACE_ALT;
    visuals.widgets.inactive.weak_bg_fill = SURFACE_ALT;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, BORDER);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, INK_SOFT);

    visuals.widgets.hovered.bg_fill = SURFACE_HOVER;
    visuals.widgets.hovered.weak_bg_fill = SURFACE_HOVER;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, BORDER_STRONG);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, INK);

    visuals.widgets.active.bg_fill = ACCENT_DIM;
    visuals.widgets.active.weak_bg_fill = ACCENT_DIM;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0, ACCENT);
    visuals.widgets.active.fg_stroke = Stroke::new(1.5, Color32::WHITE);

    visuals.selection.bg_fill = ACCENT_BG;
    visuals.selection.stroke = Stroke::new(1.0, ACCENT);

    for widget in [
        &mut visuals.widgets.inactive,
        &mut visuals.widgets.hovered,
        &mut visuals.widgets.active,
        &mut visuals.widgets.open,
        &mut visuals.widgets.noninteractive,
    ] {
        widget.corner_radius = CornerRadius::same(RADIUS_CTRL);
    }
    ctx.set_visuals(visuals.clone());

    let mut style = (*ctx.style_of(egui::Theme::Dark)).clone();
    style.spacing.item_spacing = Vec2::new(10.0, 8.0);
    style.spacing.button_padding = Vec2::new(11.0, 5.0);
    style.spacing.interact_size.y = 26.0;
    style
        .text_styles
        .insert(TextStyle::Heading, FontId::proportional(18.0));
    style
        .text_styles
        .insert(TextStyle::Body, FontId::proportional(13.0));
    style
        .text_styles
        .insert(TextStyle::Button, FontId::proportional(12.5));
    style
        .text_styles
        .insert(TextStyle::Monospace, FontId::monospace(11.5));
    style
        .text_styles
        .insert(TextStyle::Small, FontId::proportional(11.0));
    style.visuals = visuals;
    ctx.set_style_of(egui::Theme::Dark, style.clone());
    ctx.set_style_of(egui::Theme::Light, style);
}

// --------------------------------------------------------- components ---

/// A rounded card that spans the available width.
pub fn card_fill<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    card_with_margin(ui, 16, add)
}

/// Card with custom inner padding (dense summary tiles).
pub fn card_with_margin<R>(
    ui: &mut egui::Ui,
    margin: i8,
    add: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    egui::Frame::new()
        .fill(SURFACE)
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(CornerRadius::same(RADIUS_CARD))
        .inner_margin(Margin::same(margin))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            add(ui)
        })
        .inner
}

/// Quiet card used for previews and secondary blocks.
pub fn panel<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    panel_with_margin(ui, 11, add)
}

pub fn panel_with_margin<R>(
    ui: &mut egui::Ui,
    margin: i8,
    add: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    egui::Frame::new()
        .fill(SURFACE_ALT)
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(CornerRadius::same(RADIUS_CTRL))
        .inner_margin(Margin::same(margin))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            add(ui)
        })
        .inner
}

/// Section title with an optional muted caption, used at the top of every card.
pub fn section_header(ui: &mut egui::Ui, title: &str, caption: Option<&str>) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(title).size(14.0).strong().color(INK));
        if let Some(caption) = caption {
            ui.label(RichText::new(caption).size(11.0).color(MUTED));
        }
    });
    ui.add_space(4.0);
}

/// Small uppercase label for a value shown below it.
pub fn stat(ui: &mut egui::Ui, label: &str, value: impl Into<String>, hint: Option<&str>) {
    let value: String = value.into();
    ui.vertical(|ui| {
        ui.label(
            RichText::new(label.to_uppercase())
                .size(10.0)
                .color(MUTED)
                .strong(),
        );
        ui.label(RichText::new(value).size(18.0).strong().color(INK));
        if let Some(hint) = hint {
            ui.label(RichText::new(hint).size(10.5).color(MUTED));
        }
    });
}

/// A compact coloured status chip.
pub fn pill(ui: &mut egui::Ui, text: &str, color: Color32) {
    egui::Frame::new()
        .fill(color.gamma_multiply(0.13))
        .stroke(Stroke::new(1.0, color.gamma_multiply(0.45)))
        .corner_radius(CornerRadius::same(99))
        .inner_margin(Margin::symmetric(8, 2))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(10.5).strong().color(color));
        });
}

/// Pill with a leading status dot.
pub fn pill_dot(ui: &mut egui::Ui, text: &str, color: Color32) {
    egui::Frame::new()
        .fill(color.gamma_multiply(0.13))
        .stroke(Stroke::new(1.0, color.gamma_multiply(0.45)))
        .corner_radius(CornerRadius::same(99))
        .inner_margin(Margin::symmetric(8, 2))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(Vec2::new(6.0, 6.0), Sense::hover());
                ui.painter().circle_filled(rect.center(), 3.0, color);
                ui.label(RichText::new(text).size(10.5).strong().color(color));
            });
        });
}

/// A key/value row for summaries. Long values (paths, commands) wrap onto
/// their own line so nothing is clipped in narrow cards.
pub fn kv(ui: &mut egui::Ui, key: &str, value: impl Into<String>) {
    let value: String = value.into();
    if value.chars().count() > 42 {
        ui.label(RichText::new(key).size(11.0).color(MUTED));
        ui.add(
            egui::Label::new(RichText::new(&value).size(11.5).color(INK_SOFT))
                .wrap_mode(egui::TextWrapMode::Wrap),
        );
    } else {
        ui.horizontal(|ui| {
            ui.label(RichText::new(key).size(11.5).color(MUTED));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(RichText::new(value).size(12.0).color(INK_SOFT));
            });
        });
    }
    separator(ui);
}

/// Muted helper line.
pub fn hint(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).size(11.0).color(MUTED));
}

/// Thin dashed divider that reads as quiet as the design's hairline rows.
pub fn separator(ui: &mut egui::Ui) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 5.0), Sense::hover());
    let y = rect.center().y;
    let mut x = rect.left();
    let right = rect.right();
    let stroke = Stroke::new(1.0, BORDER.gamma_multiply(0.7));
    while x < right {
        let end = (x + 4.0).min(right);
        ui.painter()
            .line_segment([egui::pos2(x, y), egui::pos2(end, y)], stroke);
        x += 7.0;
    }
}

/// Monospace preview block with a fixed height.
pub fn preview(ui: &mut egui::Ui, id: &str, text: &str, height: f32) {
    egui::Frame::new()
        .fill(TERMINAL_BG)
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(CornerRadius::same(RADIUS_CTRL))
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            egui::ScrollArea::both()
                .id_salt(id)
                .max_height(height)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.add(
                        egui::Label::new(
                            RichText::new(text)
                                .monospace()
                                .size(11.0)
                                .color(TERMINAL_INK),
                        )
                        .wrap_mode(egui::TextWrapMode::Extend),
                    );
                });
        });
}

/// Primary call-to-action button (emerald).
pub fn primary_button(ui: &mut egui::Ui, label: &str) -> egui::Response {
    ui.add(
        egui::Button::new(
            RichText::new(label)
                .size(12.0)
                .strong()
                .color(Color32::from_rgb(4, 18, 15)),
        )
        .fill(ACCENT)
        .stroke(Stroke::new(1.0, ACCENT)),
    )
}

/// Secondary button (surface with a visible border).
pub fn secondary_button(ui: &mut egui::Ui, label: &str) -> egui::Response {
    ui.add(
        egui::Button::new(RichText::new(label).size(12.0).strong().color(INK_SOFT))
            .fill(SURFACE_ALT)
            .stroke(Stroke::new(1.0, BORDER)),
    )
}

/// Small range chip (1D / 1W / ...).
pub fn chip(ui: &mut egui::Ui, label: &str, selected: bool) -> egui::Response {
    let (fill, stroke, color) = if selected {
        (
            ACCENT_BG,
            Stroke::new(1.0, ACCENT.gamma_multiply(0.45)),
            ACCENT,
        )
    } else {
        (SURFACE_ALT, Stroke::new(1.0, BORDER), MUTED)
    };
    ui.add(
        egui::Button::new(RichText::new(label).size(10.5).strong().color(color))
            .fill(fill)
            .stroke(stroke)
            .min_size(Vec2::new(0.0, 22.0)),
    )
}

/// Small status toggle drawn as a switch. Returns the response.
pub fn switch(ui: &mut egui::Ui, on: &mut bool) -> egui::Response {
    let (rect, mut response) = ui.allocate_exact_size(Vec2::new(38.0, 21.0), Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    let t = ui.ctx().animate_bool_responsive(response.id, *on);
    if ui.is_rect_visible(rect) {
        let bg = if *on {
            ACCENT.gamma_multiply(0.22)
        } else {
            Color32::from_rgb(37, 52, 59)
        };
        let border = if *on {
            ACCENT.gamma_multiply(0.55)
        } else {
            BORDER_STRONG
        };
        let radius = rect.height() / 2.0;
        ui.painter().rect(
            rect,
            radius,
            bg,
            Stroke::new(1.0, border),
            StrokeKind::Inside,
        );
        let knob_radius = radius - 3.0;
        let left = rect.left() + 3.0 + knob_radius;
        let right = rect.right() - 3.0 - knob_radius;
        let center = egui::pos2(egui::lerp(left..=right, t), rect.center().y);
        let knob = if *on { ACCENT } else { INK_SOFT };
        ui.painter().circle_filled(center, knob_radius, knob);
    }
    response
}

/// Label + description on the left, switch on the right.
pub fn toggle_row(ui: &mut egui::Ui, title: &str, description: &str, on: &mut bool) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.label(RichText::new(title).size(12.5).strong().color(INK_SOFT));
            ui.label(RichText::new(description).size(10.5).color(MUTED));
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            changed = switch(ui, on).changed();
        });
    });
    separator(ui);
    changed
}

/// Small labelled icon in the navigation rail.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IconKind {
    Dashboard,
    Portfolio,
    Runs,
    News,
    Schedule,
    Tools,
    Config,
    System,
}

/// Line icon drawn with the painter (no external assets or fonts needed).
pub fn paint_icon(painter: &egui::Painter, rect: egui::Rect, kind: IconKind, color: Color32) {
    let stroke = Stroke::new(1.6, color);
    let x0 = rect.left() + 1.0;
    let y0 = rect.top() + 1.0;
    let x1 = rect.right() - 1.0;
    let y1 = rect.bottom() - 1.0;
    match kind {
        IconKind::Dashboard => {
            let w = (x1 - x0 - 2.0) / 2.0;
            let h = (y1 - y0 - 2.0) / 2.0;
            for (dx, dy, hh) in [
                (0.0, 0.0, h),
                (w + 2.0, 0.0, h * 0.55),
                (w + 2.0, h * 0.55 + 2.0, h * 0.45),
                (0.0, h + 2.0, h),
            ] {
                let r = egui::Rect::from_min_size(egui::pos2(x0 + dx, y0 + dy), Vec2::new(w, hh));
                painter.rect_stroke(r, 2.0, stroke, StrokeKind::Inside);
            }
        }
        IconKind::Portfolio => {
            let pts = [
                egui::pos2(x0, y1 - 3.0),
                egui::pos2(x0 + 4.0, y0 + 5.0),
                egui::pos2(x0 + 7.0, y0 + 7.5),
                egui::pos2(x1, y0 + 1.0),
            ];
            for pair in pts.windows(2) {
                painter.line_segment([pair[0], pair[1]], stroke);
            }
            painter.line_segment(
                [egui::pos2(x1 - 4.0, y0 + 1.0), egui::pos2(x1, y0 + 1.0)],
                stroke,
            );
            painter.line_segment([egui::pos2(x1, y0 + 1.0), egui::pos2(x1, y0 + 5.0)], stroke);
        }
        IconKind::Runs => {
            for i in 0..3 {
                let y = y0 + 1.0 + i as f32 * 5.0;
                painter.line_segment(
                    [
                        egui::pos2(x0, y),
                        egui::pos2(if i == 2 { x1 - 4.0 } else { x1 }, y),
                    ],
                    stroke,
                );
            }
        }
        IconKind::News => {
            let r = egui::Rect::from_min_max(egui::pos2(x0, y0 + 1.0), egui::pos2(x1, y1));
            painter.rect_stroke(r, 2.0, stroke, StrokeKind::Inside);
            painter.line_segment(
                [
                    egui::pos2(x0 + 3.0, y0 + 5.5),
                    egui::pos2(x0 + 7.0, y0 + 5.5),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    egui::pos2(x0 + 3.0, y0 + 8.5),
                    egui::pos2(x1 - 3.0, y0 + 8.5),
                ],
                stroke,
            );
        }
        IconKind::Schedule => {
            let c = rect.center();
            painter.circle_stroke(c, 6.5, stroke);
            painter.line_segment([c, egui::pos2(c.x, c.y - 4.0)], stroke);
            painter.line_segment([c, egui::pos2(c.x + 3.0, c.y + 1.5)], stroke);
        }
        IconKind::Tools => {
            painter.line_segment(
                [
                    egui::pos2(x0 + 1.0, y1 - 1.0),
                    egui::pos2(x0 + 8.0, y0 + 5.0),
                ],
                stroke,
            );
            painter.circle_stroke(egui::pos2(x0 + 9.5, y0 + 3.5), 3.2, stroke);
        }
        IconKind::Config => {
            for (i, knob) in [0.62f32, 0.30f32].iter().enumerate() {
                let y = y0 + 2.0 + i as f32 * 7.0;
                painter.line_segment([egui::pos2(x0, y), egui::pos2(x1, y)], stroke);
                let kx = x0 + (x1 - x0) * knob;
                painter.circle_filled(egui::pos2(kx, y), 2.1, SURFACE);
                painter.circle_stroke(egui::pos2(kx, y), 2.1, stroke);
            }
        }
        IconKind::System => {
            let c = rect.center();
            painter.circle_stroke(c, 3.0, stroke);
            for i in 0..6 {
                let angle = i as f32 * std::f32::consts::TAU / 6.0;
                let inner = egui::pos2(c.x + angle.cos() * 4.8, c.y + angle.sin() * 4.8);
                let outer = egui::pos2(c.x + angle.cos() * 6.6, c.y + angle.sin() * 6.6);
                painter.line_segment([inner, outer], stroke);
            }
        }
    }
}

// -------------------------------------------------------------- numbers ---

fn group_thousands(digits: &str) -> String {
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, ch) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

fn euro_parts(value: f64) -> (bool, String) {
    let cents = (value.abs() * 100.0).round() as i64;
    let whole = cents / 100;
    let fraction = cents % 100;
    (
        value < 0.0 && cents > 0,
        format!("€{}.{:02}", group_thousands(&whole.to_string()), fraction),
    )
}

/// Absolute money label, e.g. `€4,065.21`.
pub fn euro(value: f64) -> String {
    let (negative, body) = euro_parts(value);
    if negative {
        format!("-{body}")
    } else {
        body
    }
}

/// Signed money label, e.g. `+€96.40` / `-€12.00` / `€0.00`.
pub fn euro_signed(value: f64) -> String {
    if value > 0.0 {
        format!("+{}", euro(value))
    } else {
        euro(value)
    }
}

/// Percentage change label without the sign, e.g. `2.43%`.
pub fn percent(value: f64) -> String {
    format!("{:.2}%", value)
}
