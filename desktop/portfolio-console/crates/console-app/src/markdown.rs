//! Small Markdown view for reports: headings, lists, tables, quotes, bold text
//! and code blocks. Anything else is shown as plain text. Links in reports are
//! shown as text only, because report text can contain content from the web.

use eframe::egui::{self, text::LayoutJob, FontId, RichText, TextFormat, TextWrapMode};

use crate::theme;

/// Inline text with `**bold**` and `` `code` `` markers applied.
fn inline(text: &str, size: f32) -> LayoutJob {
    let mut job = LayoutJob::default();
    let mut bold = false;
    for (index, part) in text.split("**").enumerate() {
        if index > 0 {
            bold = !bold;
        }
        let font = if bold {
            FontId::new(size, theme::semibold())
        } else {
            FontId::proportional(size)
        };
        let color = if bold {
            theme::ink()
        } else {
            theme::ink_soft()
        };
        job.append(&part.replace('`', ""), 0.0, TextFormat::simple(font, color));
    }
    job
}

fn cells(line: &str) -> Vec<String> {
    line.trim()
        .trim_matches('|')
        .split('|')
        .map(|cell| cell.trim().to_string())
        .collect()
}

fn is_rule(line: &str) -> bool {
    line.contains('-') && line.chars().all(|c| matches!(c, '|' | '-' | ':' | ' '))
}

pub fn show(ui: &mut egui::Ui, id: &str, text: &str) {
    let lines: Vec<&str> = text.lines().collect();
    let mut index = 0;
    while index < lines.len() {
        let line = lines[index].trim_end();
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") {
            let mut code = Vec::new();
            index += 1;
            while index < lines.len() && !lines[index].trim_start().starts_with("```") {
                code.push(lines[index]);
                index += 1;
            }
            index += 1;
            ui.label(
                RichText::new(code.join("\n"))
                    .monospace()
                    .size(crate::theme::FS_XS),
            );
            continue;
        }
        if trimmed.starts_with('|') {
            let start = index;
            while index < lines.len() && lines[index].trim_start().starts_with('|') {
                index += 1;
            }
            table(ui, &format!("{id}-{start}"), &lines[start..index]);
            continue;
        }
        index += 1;
        if trimmed.is_empty() {
            ui.add_space(4.0);
            continue;
        }
        let level = trimmed.chars().take_while(|c| *c == '#').count();
        if (1..=6).contains(&level) && trimmed.chars().nth(level) == Some(' ') {
            ui.add_space(if level < 3 { 8.0 } else { 4.0 });
            let size = [
                crate::theme::FS_XL,
                crate::theme::FS_LG,
                crate::theme::FS_MD,
            ][level.min(3) - 1];
            let heading = trimmed[level..].trim().replace("**", "");
            ui.add(egui::Label::new(theme::title(heading, size)).wrap_mode(TextWrapMode::Wrap));
            continue;
        }
        if trimmed.len() >= 3 && trimmed.chars().all(|c| c == '-' || c == '=') {
            theme::separator(ui);
            continue;
        }
        let indent = ((line.len() - trimmed.len()) as f32 * 6.0).min(60.0);
        let (marker, body) = if let Some(rest) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
        {
            ("•", rest)
        } else {
            ("", trimmed.strip_prefix("> ").unwrap_or(trimmed))
        };
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            ui.add_space(indent);
            if !marker.is_empty() {
                ui.label(RichText::new(marker).color(theme::muted()));
            }
            ui.add(
                egui::Label::new(inline(body, crate::theme::FS_SM)).wrap_mode(TextWrapMode::Wrap),
            );
        });
    }
}

fn table(ui: &mut egui::Ui, id: &str, lines: &[&str]) {
    egui::ScrollArea::horizontal().id_salt(id).show(ui, |ui| {
        egui::Grid::new(id)
            .striped(true)
            .spacing([18.0, 7.0])
            .show(ui, |ui| {
                let has_header = lines.get(1).is_some_and(|line| is_rule(line));
                for (row, line) in lines.iter().enumerate() {
                    if is_rule(line) {
                        continue;
                    }
                    for cell in cells(line) {
                        let label = if row == 0 && has_header {
                            egui::Label::new(
                                RichText::new(cell.replace("**", ""))
                                    .size(crate::theme::FS_XS)
                                    .color(theme::muted()),
                            )
                        } else {
                            egui::Label::new(inline(&cell, crate::theme::FS_SM))
                        };
                        ui.add(label.wrap_mode(TextWrapMode::Extend));
                    }
                    ui.end_row();
                }
            });
    });
    ui.add_space(6.0);
}
