//! Design system for the console: colour tokens, spacing and small reusable
//! widgets so every tab looks and behaves the same.

use eframe::egui::{
    self, Color32, CornerRadius, FontId, Margin, RichText, Stroke, TextStyle, Vec2,
};

// ------------------------------------------------------------- palette ---
pub const BG: Color32 = Color32::from_rgb(13, 17, 19);
pub const SURFACE: Color32 = Color32::from_rgb(20, 26, 28);
pub const SURFACE_ALT: Color32 = Color32::from_rgb(26, 33, 35);
pub const SURFACE_HOVER: Color32 = Color32::from_rgb(33, 42, 44);
pub const BORDER: Color32 = Color32::from_rgb(40, 51, 53);
pub const BORDER_STRONG: Color32 = Color32::from_rgb(56, 70, 72);
pub const INK: Color32 = Color32::from_rgb(232, 240, 238);
pub const INK_SOFT: Color32 = Color32::from_rgb(170, 185, 181);
pub const MUTED: Color32 = Color32::from_rgb(122, 138, 134);
pub const ACCENT: Color32 = Color32::from_rgb(76, 201, 180);
pub const ACCENT_DIM: Color32 = Color32::from_rgb(24, 96, 84);
pub const OK: Color32 = Color32::from_rgb(95, 211, 191);
pub const WARN: Color32 = Color32::from_rgb(242, 193, 78);
pub const ERR: Color32 = Color32::from_rgb(255, 138, 128);

pub const RADIUS_CARD: u8 = 12;
pub const RADIUS_CTRL: u8 = 8;

/// Apply the console look (dark, dense but airy) to the whole context.
pub fn install(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = BG;
    visuals.window_fill = SURFACE;
    visuals.extreme_bg_color = Color32::from_rgb(9, 13, 14);
    visuals.faint_bg_color = SURFACE_ALT;
    visuals.override_text_color = Some(INK);
    visuals.hyperlink_color = ACCENT;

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

    visuals.selection.bg_fill = ACCENT_DIM;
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
    visuals.menu_corner_radius = CornerRadius::same(RADIUS_CTRL);
    visuals.window_corner_radius = CornerRadius::same(RADIUS_CARD);
    ctx.set_visuals(visuals);

    let mut style = (*ctx.style_of(egui::Theme::Dark)).clone();
    style.spacing.item_spacing = Vec2::new(10.0, 8.0);
    style.spacing.button_padding = Vec2::new(12.0, 6.0);
    style.spacing.interact_size.y = 26.0;
    style
        .text_styles
        .insert(TextStyle::Heading, FontId::proportional(19.0));
    style
        .text_styles
        .insert(TextStyle::Body, FontId::proportional(13.5));
    style
        .text_styles
        .insert(TextStyle::Button, FontId::proportional(13.0));
    style
        .text_styles
        .insert(TextStyle::Monospace, FontId::monospace(12.0));
    style
        .text_styles
        .insert(TextStyle::Small, FontId::proportional(11.5));
    ctx.set_style_of(egui::Theme::Dark, style.clone());
    ctx.set_style_of(egui::Theme::Light, style);
}

// --------------------------------------------------------- components ---

/// A rounded card that spans the available width.
pub fn card_fill<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    egui::Frame::new()
        .fill(SURFACE)
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(CornerRadius::same(RADIUS_CARD))
        .inner_margin(Margin::same(14))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            add(ui)
        })
        .inner
}

/// Quiet card used for previews and secondary blocks.
pub fn panel<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    egui::Frame::new()
        .fill(SURFACE_ALT)
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(CornerRadius::same(RADIUS_CTRL))
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            add(ui)
        })
        .inner
}

/// Section title with an optional muted caption, used at the top of every card.
pub fn section_header(ui: &mut egui::Ui, title: &str, caption: Option<&str>) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(title).size(14.5).strong().color(INK));
        if let Some(caption) = caption {
            ui.label(RichText::new(caption).size(11.5).color(MUTED));
        }
    });
    ui.add_space(6.0);
}

/// Small uppercase label for a value shown below it.
pub fn stat(ui: &mut egui::Ui, label: &str, value: impl Into<String>, hint: Option<&str>) {
    let value: String = value.into();
    ui.vertical(|ui| {
        ui.label(
            RichText::new(label.to_uppercase())
                .size(10.5)
                .color(MUTED)
                .strong(),
        );
        ui.label(RichText::new(value).size(17.0).strong().color(INK));
        if let Some(hint) = hint {
            ui.label(RichText::new(hint).size(11.0).color(MUTED));
        }
    });
}

/// A compact coloured status chip.
pub fn pill(ui: &mut egui::Ui, text: &str, color: Color32) {
    egui::Frame::new()
        .fill(color.gamma_multiply(0.16))
        .stroke(Stroke::new(1.0, color.gamma_multiply(0.55)))
        .corner_radius(CornerRadius::same(99))
        .inner_margin(Margin::symmetric(8, 2))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(11.0).strong().color(color));
        });
}

/// A key/value row for summaries.
pub fn kv(ui: &mut egui::Ui, key: &str, value: impl Into<String>) {
    let value: String = value.into();
    ui.horizontal(|ui| {
        ui.label(RichText::new(key).size(12.0).color(MUTED));
        ui.label(RichText::new(value).size(12.5).color(INK_SOFT));
    });
}

/// Muted helper line.
pub fn hint(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).size(11.5).color(MUTED));
}

/// Monospace preview block with a fixed height.
pub fn preview(ui: &mut egui::Ui, id: &str, text: &str, height: f32) {
    egui::ScrollArea::both()
        .id_salt(id)
        .max_height(height)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.add(
                egui::Label::new(RichText::new(text).monospace().size(11.5).color(INK_SOFT))
                    .wrap_mode(egui::TextWrapMode::Extend),
            );
        });
}
