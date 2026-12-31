//! Design system for the console: themes, spacing and small reusable widgets so
//! every screen looks and behaves the same.
//!
//! Colours are looked up at paint time ([`ink`], [`surface`], ...), so changing
//! the theme or the accent takes effect immediately on every screen.

use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin, RichText,
    Sense, Stroke, StrokeKind, TextStyle, Vec2,
};

use crate::i18n::tr;

// ------------------------------------------------------------- palette ---
static DARK: AtomicBool = AtomicBool::new(true);
static ACCENT_INDEX: AtomicU8 = AtomicU8::new(0);
static CALM: AtomicBool = AtomicBool::new(false);

/// Accent choices: id, label, colour on dark, colour on light. Both variants
/// keep at least 4.5:1 contrast with their background (checked by a test).
pub const ACCENTS: &[(&str, &str, [u8; 3], [u8; 3])] = &[
    ("emerald", "Emerald", [63, 216, 180], [6, 112, 88]),
    ("blue", "Blue", [122, 170, 255], [29, 91, 200]),
    ("violet", "Violet", [183, 155, 255], [105, 65, 198]),
    ("amber", "Amber", [245, 186, 84], [138, 84, 0]),
    ("rose", "Rose", [255, 143, 171], [181, 36, 84]),
];

/// Select the palette used from now on.
pub fn select(dark: bool, accent: &str, calm: bool) {
    let index = ACCENTS.iter().position(|a| a.0 == accent).unwrap_or(0);
    DARK.store(dark, Ordering::Relaxed);
    ACCENT_INDEX.store(index as u8, Ordering::Relaxed);
    CALM.store(calm, Ordering::Relaxed);
}

pub fn is_dark() -> bool {
    DARK.load(Ordering::Relaxed)
}

/// True when the user asked for less motion.
pub fn calm() -> bool {
    CALM.load(Ordering::Relaxed)
}

fn pick(dark: [u8; 3], light: [u8; 3]) -> Color32 {
    let [r, g, b] = if is_dark() { dark } else { light };
    Color32::from_rgb(r, g, b)
}

/// Blend two opaque colours; `t` = 0 gives `a`, 1 gives `b`.
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let one = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(one(a.r(), b.r()), one(a.g(), b.g()), one(a.b(), b.b()))
}

pub fn bg() -> Color32 {
    pick([15, 18, 20], [246, 247, 247])
}
pub fn sidebar_bg() -> Color32 {
    pick([19, 23, 26], [237, 240, 240])
}
pub fn surface() -> Color32 {
    pick([24, 29, 32], [255, 255, 255])
}
pub fn surface_alt() -> Color32 {
    pick([32, 38, 42], [241, 244, 244])
}
pub fn surface_hover() -> Color32 {
    pick([41, 49, 54], [230, 235, 235])
}
pub fn border() -> Color32 {
    pick([45, 53, 58], [217, 223, 223])
}
pub fn border_strong() -> Color32 {
    pick([78, 90, 97], [160, 171, 172])
}
pub fn ink() -> Color32 {
    pick([236, 240, 241], [21, 28, 30])
}
pub fn ink_soft() -> Color32 {
    pick([200, 209, 211], [54, 66, 69])
}
pub fn muted() -> Color32 {
    pick([152, 165, 169], [88, 101, 104])
}
pub fn accent() -> Color32 {
    let entry = ACCENTS[ACCENT_INDEX.load(Ordering::Relaxed) as usize % ACCENTS.len()];
    pick(entry.2, entry.3)
}
/// Text and icons drawn on top of [`accent`].
pub fn on_accent() -> Color32 {
    pick([10, 18, 18], [255, 255, 255])
}
pub fn accent_dim() -> Color32 {
    mix(surface(), accent(), 0.45)
}
pub fn accent_bg() -> Color32 {
    mix(surface(), accent(), 0.14)
}
pub fn ok() -> Color32 {
    pick([92, 211, 143], [16, 116, 62])
}
pub fn warn() -> Color32 {
    pick([242, 193, 78], [139, 86, 0])
}
pub fn err() -> Color32 {
    pick([255, 138, 128], [186, 40, 34])
}
pub fn input_bg() -> Color32 {
    pick([18, 22, 25], [255, 255, 255])
}
pub fn terminal_bg() -> Color32 {
    pick([12, 15, 17], [247, 249, 249])
}
pub fn terminal_ink() -> Color32 {
    pick([184, 199, 203], [48, 60, 63])
}

/// Colour of a change: profit, loss or neither.
pub fn change(value: f64) -> Color32 {
    if value > 0.0 {
        ok()
    } else if value < 0.0 {
        err()
    } else {
        muted()
    }
}

pub const RADIUS_CARD: u8 = 12;
pub const RADIUS_CTRL: u8 = 7;
pub const SIDEBAR_WIDTH: f32 = 212.0;

/// Semi-bold face for headings and figures.
/// Font size tokens from docs/UI-STANDARD.md; no other text sizes are used.
pub const FS_XS: f32 = 12.0;
pub const FS_SM: f32 = 14.0;
pub const FS_MD: f32 = 16.0;
pub const FS_LG: f32 = 20.0;
pub const FS_XL: f32 = 24.0;

pub fn semibold() -> FontFamily {
    FontFamily::Name("semibold".into())
}

/// Large figure or page title.
pub fn title(text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text)
        .font(FontId::new(size, semibold()))
        .color(ink())
}

/// Use the operating system's interface font when it exists; the built-in font
/// stays as the fallback for missing glyphs and for systems without it.
fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let candidates: [(&str, &[&str]); 2] = [
        (
            "ui-regular",
            &[
                "C:\\Windows\\Fonts\\segoeui.ttf",
                "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
                "/usr/share/fonts/noto/NotoSans-Regular.ttf",
                "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
                "/System/Library/Fonts/Supplemental/Arial.ttf",
            ],
        ),
        (
            "ui-semibold",
            &[
                "C:\\Windows\\Fonts\\seguisb.ttf",
                "/usr/share/fonts/truetype/noto/NotoSans-SemiBold.ttf",
                "/usr/share/fonts/noto/NotoSans-SemiBold.ttf",
                "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
                "/System/Library/Fonts/Supplemental/Arial Bold.ttf",
            ],
        ),
    ];
    let mut semibold_chain = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    for (name, paths) in candidates {
        let Some(bytes) = paths.iter().find_map(|path| std::fs::read(path).ok()) else {
            continue;
        };
        fonts
            .font_data
            .insert(name.to_string(), FontData::from_owned(bytes).into());
        if name == "ui-regular" {
            fonts
                .families
                .entry(FontFamily::Proportional)
                .or_default()
                .insert(0, name.to_string());
        }
        semibold_chain.insert(0, name.to_string());
    }
    fonts.families.insert(semibold(), semibold_chain);
    ctx.set_fonts(fonts);
}

/// Load fonts once at start; [`apply`] handles everything that can change.
pub fn install(ctx: &egui::Context) {
    install_fonts(ctx);
    apply(ctx);
}

/// Push the current palette into egui's own widgets.
pub fn apply(ctx: &egui::Context) {
    let mut visuals = if is_dark() {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    visuals.panel_fill = bg();
    visuals.window_fill = surface();
    visuals.extreme_bg_color = input_bg();
    visuals.faint_bg_color = surface_alt();
    visuals.override_text_color = Some(ink());
    visuals.hyperlink_color = accent();
    visuals.window_stroke = Stroke::new(1.0, border());
    visuals.window_corner_radius = CornerRadius::same(RADIUS_CARD);
    visuals.menu_corner_radius = CornerRadius::same(10);

    let widgets = &mut visuals.widgets;
    for (state, fill, edge, text) in [
        (&mut widgets.noninteractive, surface(), border(), ink()),
        (&mut widgets.inactive, surface_alt(), border(), ink_soft()),
        (
            &mut widgets.hovered,
            surface_hover(),
            border_strong(),
            ink(),
        ),
        (&mut widgets.active, accent_dim(), accent(), ink()),
        (&mut widgets.open, surface_hover(), border_strong(), ink()),
    ] {
        state.bg_fill = fill;
        state.weak_bg_fill = fill;
        state.bg_stroke = Stroke::new(1.0, edge);
        state.fg_stroke = Stroke::new(1.2, text);
        state.corner_radius = CornerRadius::same(RADIUS_CTRL);
        state.expansion = 0.0;
    }
    visuals.selection.bg_fill = mix(surface(), accent(), 0.28);
    visuals.selection.stroke = Stroke::new(1.5, accent());

    let mut style = (*ctx.style_of(egui::Theme::Dark)).clone();
    style.spacing.item_spacing = Vec2::new(10.0, 8.0);
    style.spacing.button_padding = Vec2::new(12.0, 6.0);
    style.spacing.interact_size.y = 30.0;
    style.spacing.scroll = egui::style::ScrollStyle::solid();
    style.spacing.scroll.bar_width = 8.0;
    style.animation_time = if calm() { 0.0 } else { 0.16 };
    for (kind, font) in [
        (TextStyle::Heading, FontId::new(FS_LG, semibold())),
        (TextStyle::Body, FontId::proportional(FS_MD)),
        (TextStyle::Button, FontId::proportional(FS_MD)),
        (TextStyle::Monospace, FontId::monospace(FS_XS)),
        (TextStyle::Small, FontId::proportional(FS_XS)),
    ] {
        style.text_styles.insert(kind, font);
    }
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
        .fill(surface())
        .stroke(Stroke::new(1.0, border()))
        .corner_radius(CornerRadius::same(RADIUS_CARD))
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
        ui.label(self::title(tr(title), FS_MD));
        if let Some(caption) = caption {
            ui.label(RichText::new(tr(caption)).size(FS_XS).color(muted()));
        }
    });
    ui.add_space(4.0);
}

/// A compact coloured status chip.
pub fn pill(ui: &mut egui::Ui, text: &str, color: Color32) {
    egui::Frame::new()
        .fill(color.gamma_multiply(0.13))
        .stroke(Stroke::new(1.0, color.gamma_multiply(0.45)))
        .corner_radius(CornerRadius::same(99))
        .inner_margin(Margin::symmetric(8, 2))
        .show(ui, |ui| {
            ui.label(RichText::new(tr(text)).size(FS_XS).color(color));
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
                ui.label(RichText::new(tr(text)).size(FS_XS).color(color));
            });
        });
}

/// A key/value row for summaries. Long values (paths, commands) wrap onto
/// their own line so nothing is clipped in narrow cards.
pub fn kv(ui: &mut egui::Ui, key: &str, value: impl Into<String>) {
    let value: String = value.into();
    if value.chars().count() > 42 {
        ui.label(RichText::new(tr(key)).size(FS_XS).color(muted()));
        ui.add(
            egui::Label::new(RichText::new(&value).size(FS_SM).color(ink_soft()))
                .wrap_mode(egui::TextWrapMode::Wrap),
        );
    } else {
        ui.horizontal(|ui| {
            ui.label(RichText::new(tr(key)).size(FS_SM).color(muted()));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(RichText::new(value).size(FS_SM).color(ink_soft()));
            });
        });
    }
    separator(ui);
}

/// Muted helper line.
pub fn hint(ui: &mut egui::Ui, text: &str) {
    ui.add(
        egui::Label::new(RichText::new(tr(text)).size(FS_XS).color(muted()))
            .wrap_mode(egui::TextWrapMode::Wrap),
    );
}

/// Thin divider between rows.
pub fn separator(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 9.0), Sense::hover());
    ui.painter()
        .hline(rect.x_range(), rect.center().y, Stroke::new(1.0, border()));
}

/// Monospace preview block with a fixed height.
pub fn preview(ui: &mut egui::Ui, id: &str, text: &str, height: f32) {
    egui::Frame::new()
        .fill(terminal_bg())
        .stroke(Stroke::new(1.0, border()))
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
                                .size(FS_XS)
                                .color(terminal_ink()),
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
            RichText::new(tr(label))
                .font(FontId::new(FS_SM, semibold()))
                .color(on_accent()),
        )
        .fill(accent())
        .stroke(Stroke::new(1.0, accent())),
    )
}

/// Secondary button (surface with a visible border).
pub fn secondary_button(ui: &mut egui::Ui, label: &str) -> egui::Response {
    ui.add(
        egui::Button::new(
            RichText::new(tr(label))
                .size(FS_SM)
                .strong()
                .color(ink_soft()),
        )
        .fill(surface_alt())
        .stroke(Stroke::new(1.0, border())),
    )
}

/// Small range chip (1D / 1W / ...).
pub fn chip(ui: &mut egui::Ui, label: &str, selected: bool) -> egui::Response {
    let (fill, stroke, color) = if selected {
        (
            accent_bg(),
            Stroke::new(1.0, accent().gamma_multiply(0.45)),
            accent(),
        )
    } else {
        (surface_alt(), Stroke::new(1.0, border()), muted())
    };
    ui.add(
        egui::Button::new(RichText::new(tr(label)).size(FS_XS).strong().color(color))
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
    response
        .widget_info(|| egui::WidgetInfo::selected(egui::Role::Switch, ui.is_enabled(), *on, ""));
    let t = ui.ctx().animate_bool_responsive(response.id, *on);
    if ui.is_rect_visible(rect) {
        let bg = mix(surface_hover(), accent(), t);
        let border = if response.has_focus() {
            ink()
        } else {
            mix(border_strong(), accent(), t)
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
        let knob = mix(ink_soft(), on_accent(), t);
        ui.painter().circle_filled(center, knob_radius, knob);
    }
    response
}

/// Label + description on the left, switch on the right. The whole row is
/// named after the label for screen readers.
pub fn toggle_row(ui: &mut egui::Ui, title: &str, description: &str, on: &mut bool) -> bool {
    let mut changed = false;
    let text_width = (ui.available_width() - 56.0).max(80.0);
    ui.horizontal(|ui| {
        let text = ui
            .allocate_ui_with_layout(
                Vec2::new(text_width, 20.0),
                egui::Layout::top_down(egui::Align::LEFT),
                |ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    let label = egui::Label::new(tr(title)).wrap_mode(egui::TextWrapMode::Wrap);
                    let label = ui.add(label);
                    if !description.is_empty() {
                        hint(ui, description);
                    }
                    label
                },
            )
            .inner;
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            changed = switch(ui, on).labelled_by(text.id).changed();
        });
    });
    ui.add_space(6.0);
    changed
}

/// Label above a control.
pub fn field(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(tr(text)).size(FS_SM).color(muted()));
}

pub fn error(ui: &mut egui::Ui, text: &str) {
    ui.add(
        egui::Label::new(RichText::new(tr(text)).size(FS_SM).color(err()))
            .wrap_mode(egui::TextWrapMode::Wrap),
    );
}

/// Button for actions that can cost money or data.
pub fn danger_button(ui: &mut egui::Ui, label: &str) -> egui::Response {
    let text = RichText::new(tr(label))
        .font(FontId::new(FS_SM, semibold()))
        .color(if is_dark() {
            Color32::from_rgb(40, 8, 6)
        } else {
            Color32::WHITE
        });
    ui.add(egui::Button::new(text).fill(err()))
}

/// Square button with a drawn icon; `name` is its tooltip and spoken name.
pub fn icon_button(ui: &mut egui::Ui, kind: IconKind, name: &str) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tr(name)));
    let hover = ui
        .ctx()
        .animate_bool(response.id, response.hovered() || response.has_focus());
    if hover > 0.0 {
        ui.painter()
            .rect_filled(rect, 7.0, surface_hover().gamma_multiply(hover));
    }
    let color = mix(muted(), ink(), hover);
    paint_icon(ui.painter(), rect.shrink(7.0), kind, color);
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tr(name))
}

/// One choice out of a few, shown as joined buttons.
pub fn segmented(ui: &mut egui::Ui, value: &mut String, options: &[(&str, &str)]) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for (id, label) in options {
            if chip(ui, label, value == id).clicked() {
                *value = (*id).to_string();
            }
        }
    });
}

/// Round colour sample for the accent picker.
pub fn swatch(ui: &mut egui::Ui, id: &str, name: &str, selected: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::RadioButton, true, selected, tr(name))
    });
    if let Some(entry) = ACCENTS.iter().find(|entry| entry.0 == id) {
        ui.painter()
            .circle_filled(rect.center(), 10.0, pick(entry.2, entry.3));
    }
    if selected || response.hovered() || response.has_focus() {
        let edge = if selected { ink() } else { border_strong() };
        ui.painter()
            .circle_stroke(rect.center(), 13.5, Stroke::new(2.0, edge));
    }
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tr(name))
}

/// Two-line selectable row used in lists.
pub fn list_item(ui: &mut egui::Ui, title: &str, note: &str, selected: bool) -> egui::Response {
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 50.0), Sense::click());
    response
        .widget_info(|| egui::WidgetInfo::selected(egui::Role::ListItem, true, selected, title));
    if !ui.is_rect_visible(rect) {
        return response;
    }
    if selected {
        ui.painter().rect_filled(rect, 7.0, accent_bg());
    } else if response.hovered() || response.has_focus() {
        ui.painter().rect_filled(rect, 7.0, surface_hover());
    }
    let clip = ui
        .painter()
        .with_clip_rect(rect.shrink2(Vec2::new(8.0, 0.0)));
    let left = rect.left() + 10.0;
    clip.text(
        egui::pos2(left, rect.top() + 6.0),
        egui::Align2::LEFT_TOP,
        title,
        FontId::proportional(FS_SM),
        ink(),
    );
    clip.text(
        egui::pos2(left, rect.bottom() - 6.0),
        egui::Align2::LEFT_BOTTOM,
        note,
        FontId::proportional(FS_XS),
        muted(),
    );
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Six dots that mark a draggable panel.
pub fn drag_handle(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(12.0, 22.0), Sense::hover());
    for column in 0..2 {
        for row in 0..3 {
            let at = rect.center() + Vec2::new(column as f32 * 5.0 - 2.5, row as f32 * 5.0 - 5.0);
            ui.painter().circle_filled(at, 1.4, muted());
        }
    }
}

/// Done / to do marker.
pub fn check_mark(ui: &mut egui::Ui, done: bool) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(22.0, 30.0), Sense::hover());
    let c = rect.center();
    if done {
        ui.painter().circle_filled(c, 9.0, ok());
        let line = Stroke::new(2.0, surface());
        let mid = c + Vec2::new(-1.0, 3.0);
        ui.painter()
            .line_segment([c + Vec2::new(-4.0, 0.0), mid], line);
        ui.painter()
            .line_segment([mid, c + Vec2::new(4.5, -3.5)], line);
    } else {
        ui.painter()
            .circle_stroke(c, 8.5, Stroke::new(1.5, border_strong()));
    }
}

/// The app's sign: a rising line on the accent colour.
pub fn app_mark(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(34.0), Sense::hover());
    ui.painter().rect_filled(rect, 9.0, accent());
    let at = |x: f32, y: f32| rect.left_top() + Vec2::new(x, y) * 34.0;
    let points = vec![at(0.2, 0.68), at(0.42, 0.46), at(0.56, 0.58), at(0.8, 0.3)];
    ui.painter()
        .add(egui::Shape::line(points, Stroke::new(2.6, on_accent())));
}

/// Table with a muted header; `right` lists right-aligned columns.
pub fn table(
    ui: &mut egui::Ui,
    id: &str,
    heads: &[&str],
    right: &[usize],
    rows: impl FnOnce(&mut egui::Ui),
) {
    egui::Grid::new(id)
        .num_columns(heads.len())
        .striped(true)
        .spacing([24.0, 9.0])
        .show(ui, |ui| {
            for (index, head) in heads.iter().enumerate() {
                if right.contains(&index) {
                    number_cell(ui, tr(head), muted());
                } else {
                    cell(ui, tr(head), muted());
                }
            }
            ui.end_row();
            rows(ui);
        });
}

pub fn cell(ui: &mut egui::Ui, text: &str, color: Color32) {
    ui.label(RichText::new(text).size(FS_SM).color(color));
}

pub fn number_cell(ui: &mut egui::Ui, text: &str, color: Color32) {
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        cell(ui, text, color);
    });
}

/// Portfolio share: a small bar and the percentage.
pub fn share_cell(ui: &mut egui::Ui, percent_value: f64, fill: f32) {
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        cell(ui, &format!("{percent_value:.1} %"), ink());
        let (rect, _) = ui.allocate_exact_size(Vec2::new(64.0, 6.0), Sense::hover());
        ui.painter().rect_filled(rect, 3.0, surface_hover());
        let mut bar = rect;
        bar.set_width(rect.width() * fill.clamp(0.0, 1.0));
        ui.painter().rect_filled(bar, 3.0, accent());
    });
}

/// Small labelled icon in the navigation rail.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IconKind {
    Close,
    Refresh,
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
        IconKind::Close => {
            let r = rect.shrink(4.0);
            painter.line_segment([r.left_top(), r.right_bottom()], stroke);
            painter.line_segment([r.right_top(), r.left_bottom()], stroke);
        }
        IconKind::Refresh => {
            let c = rect.center();
            let points: Vec<egui::Pos2> = (0..=20)
                .map(|i| {
                    let angle = 0.6 + i as f32 / 20.0 * 5.0;
                    c + Vec2::angled(angle) * 6.0
                })
                .collect();
            let tip = points[20];
            painter.add(egui::Shape::line(points, stroke));
            painter.line_segment([tip, tip + Vec2::new(-4.0, -0.5)], stroke);
            painter.line_segment([tip, tip + Vec2::new(0.8, -4.0)], stroke);
        }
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
                painter.circle_filled(egui::pos2(kx, y), 2.1, surface());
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

/// Signed percentage, e.g. `+2.43 %`.
pub fn percent(value: f64) -> String {
    format!("{}{value:.2} %", if value > 0.0 { "+" } else { "" })
}
