//! Settings: every control writes straight into the loaded configuration, and
//! one bar at the top saves or discards all changes together.

use super::*;
use crate::i18n::{tr, trf};

const EXEC: &str = "settings.day_trader.execution";

/// What the engine may do on its own, read from the keys the engine reads.
pub(super) struct Trading {
    enabled: bool,
    demo_on: bool,
    live_on: bool,
    unlimited: bool,
    max_order: f64,
    max_sell: f64,
    daily: i64,
}

impl Trading {
    /// Defaults mirror `investment_engine/day_trader/config.py`.
    pub fn read(config: &Value) -> Self {
        let get = |key: &str| core_config::get_path(config, &format!("{EXEC}.{key}"));
        let flag = |key: &str, default: bool| get(key).and_then(Value::as_bool).unwrap_or(default);
        let number = |key: &str, default: f64| get(key).and_then(Value::as_f64).unwrap_or(default);
        Self {
            enabled: flag("enabled", false),
            demo_on: flag("demo_enabled", true),
            live_on: flag("live_enabled", false),
            unlimited: flag("unlimited", false),
            max_order: number("max_order_eur", 50.0),
            max_sell: number("max_sell_eur", 100.0),
            daily: number("max_daily_orders", 2.0) as i64,
        }
    }

    pub fn live(&self) -> bool {
        self.enabled && self.live_on
    }

    pub fn headline(&self) -> &'static str {
        match (self.enabled, self.live_on, self.demo_on) {
            (true, true, _) => "Real money",
            (true, false, true) => "Demo only",
            _ => "Off",
        }
    }

    pub fn limits(&self) -> String {
        if !self.enabled {
            return tr("The app only analyses").to_string();
        }
        trf(
            "up to {} per order, {} a day",
            &[&theme::euro(self.max_order), &self.daily.to_string()],
        )
    }

    pub fn rows(&self) -> Vec<(&'static str, String)> {
        let on = |v: bool| tr(if v { "On" } else { "Off" }).to_string();
        let sell = if self.max_sell > 0.0 {
            theme::euro(self.max_sell)
        } else {
            tr("no limit").to_string()
        };
        vec![
            ("Automatic orders", tr(self.headline()).to_string()),
            ("Demo account", on(self.enabled && self.demo_on)),
            ("Live account (real money)", on(self.live())),
            ("Largest buy order", theme::euro(self.max_order)),
            ("Largest sell order", sell),
            ("Orders per day", self.daily.to_string()),
            ("Trade without account limits", on(self.unlimited)),
        ]
    }
}

/// Row with the label on the left and one control on the right.
fn row(ui: &mut egui::Ui, label: &str, help: &str, control: impl FnOnce(&mut egui::Ui)) {
    let width = ui.available_width();
    let side = (width * 0.5).clamp(150.0, 260.0);
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(
            egui::vec2((width - side - 12.0).max(80.0), 30.0),
            egui::Layout::top_down(egui::Align::LEFT),
            |ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.add_space(4.0);
                ui.add(egui::Label::new(tr(label)).wrap_mode(egui::TextWrapMode::Wrap));
                if !help.is_empty() {
                    theme::hint(ui, help);
                }
            },
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
            ui.set_max_width(side);
            control(ui);
        });
    });
    ui.add_space(4.0);
}

impl ConsoleApp {
    fn text_setting(&mut self, ui: &mut egui::Ui, label: &str, help: &str, path: &str) {
        let mut value = self.path_string(path);
        row(ui, label, help, |ui| {
            let edit = egui::TextEdit::singleline(&mut value)
                .desired_width(f32::INFINITY)
                .background_color(theme::input_bg());
            if ui.add(edit).changed() {
                self.set_value(path, Value::String(value.trim().to_string()));
            }
        });
    }

    fn choice_setting(
        &mut self,
        ui: &mut egui::Ui,
        label: &str,
        help: &str,
        path: &str,
        options: &[(&str, &str)],
    ) {
        let current = self.path_string(path);
        let shown = options
            .iter()
            .find(|(value, _)| *value == current)
            .map(|(_, name)| tr(name).to_string())
            .unwrap_or_else(|| {
                if current.is_empty() {
                    tr(options[0].1).to_string()
                } else {
                    current.clone()
                }
            });
        row(ui, label, help, |ui| {
            egui::ComboBox::from_id_salt(path)
                .width(ui.available_width() - 4.0)
                .selected_text(shown)
                .show_ui(ui, |ui| {
                    for (value, name) in options {
                        if ui.selectable_label(current == *value, tr(name)).clicked() {
                            self.set_value(path, Value::String((*value).to_string()));
                        }
                    }
                });
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn number_setting(
        &mut self,
        ui: &mut egui::Ui,
        label: &str,
        help: &str,
        path: &str,
        default: f64,
        range: std::ops::RangeInclusive<f64>,
        suffix: &str,
        whole: bool,
    ) {
        let mut value = self.path_f64(path, default);
        row(ui, label, help, |ui| {
            let drag = egui::DragValue::new(&mut value)
                .range(range)
                // Never rewrite a saved value just because it was displayed.
                .clamp_existing_to_range(false)
                .speed(1.0)
                .suffix(suffix)
                .max_decimals(if whole { 0 } else { 2 });
            if ui
                .add_sized([120.0, 30.0], drag)
                .on_hover_text(tr("Drag, or click to type"))
                .changed()
            {
                let json = if whole {
                    serde_json::json!(value.round() as i64)
                } else {
                    serde_json::json!(value)
                };
                self.set_value(path, json);
            }
        });
    }

    fn toggle_setting(
        &mut self,
        ui: &mut egui::Ui,
        label: &str,
        help: &str,
        path: &str,
        default: bool,
    ) {
        let mut on = core_config::get_path(&self.config, path)
            .and_then(Value::as_bool)
            .unwrap_or(default);
        if theme::toggle_row(ui, label, help, &mut on) {
            let risky = path.ends_with(".live_enabled") || path.ends_with(".unlimited");
            if on && risky {
                self.confirm_live = Some(path.to_string());
            } else {
                self.set_value(path, Value::Bool(on));
            }
        }
    }

    pub(super) fn config_tab(&mut self, ui: &mut egui::Ui) {
        if let Some(error) = self.config_error.clone() {
            theme::card_fill(ui, |ui| {
                theme::error(ui, &error);
                theme::hint(
                    ui,
                    "Settings are locked so that your file is not overwritten. Repair it, then press Reload.",
                );
                if theme::secondary_button(ui, "Reload").clicked() {
                    self.reload_config();
                }
            });
            return;
        }
        if ui.available_width() > 820.0 {
            ui.columns(2, |cols| {
                self.orders_card(&mut cols[0]);
                self.assistant_card(&mut cols[1]);
                cols[1].add_space(12.0);
                self.watchlist_card(&mut cols[1]);
                cols[1].add_space(12.0);
                self.symbol_profiles_card(&mut cols[1]);
            });
        } else {
            self.orders_card(ui);
            ui.add_space(12.0);
            self.assistant_card(ui);
            ui.add_space(12.0);
            self.watchlist_card(ui);
            ui.add_space(12.0);
            self.symbol_profiles_card(ui);
        }
        ui.add_space(12.0);
        self.llm_services_card(ui);
        ui.add_space(12.0);
        self.api_keys_card(ui);
        ui.add_space(12.0);
        self.all_settings_card(ui);
        self.live_dialog(ui.ctx());
    }

    /// Save bar, drawn above the scrolling page while there are changes.
    pub(super) fn unsaved_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            theme::pill_dot(ui, "Unsaved changes", theme::warn());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if theme::primary_button(ui, "Save").clicked() {
                    self.save_full_config();
                }
                if theme::secondary_button(ui, "Discard").clicked() {
                    self.reload_config();
                }
            });
        });
    }

    fn live_dialog(&mut self, ctx: &egui::Context) {
        let Some(path) = self.confirm_live.clone() else {
            return;
        };
        let answer = egui::Modal::new(egui::Id::unique("confirm-live")).show(ctx, |ui| {
            ui.set_max_width(420.0);
            ui.label(theme::title(tr("Trade with real money?"), crate::theme::FS_LG));
            ui.add_space(4.0);
            theme::hint(
                ui,
                if path.ends_with(".unlimited") {
                    "Without account limits, automatic runs can use all free cash. Losses are possible."
                } else {
                    "Automatic runs will be able to buy and sell on your live account within the limits below. Losses are possible."
                },
            );
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if theme::secondary_button(ui, "Cancel").clicked() {
                    return Some(false);
                }
                if theme::danger_button(ui, "Turn on").clicked() {
                    return Some(true);
                }
                None
            })
            .inner
        });
        if answer.inner == Some(true) {
            self.set_value(&path, Value::Bool(true));
        }
        if answer.inner.is_some() || answer.should_close() {
            self.confirm_live = None;
        }
    }

    fn orders_card(&mut self, ui: &mut egui::Ui) {
        let path = |key: &str| format!("{EXEC}.{key}");
        theme::card_fill(ui, |ui| {
            theme::section_header(ui, "Automatic orders", Some("Trading 212"));
            self.toggle_setting(
                ui,
                "Allow automatic orders",
                "Off: the app only analyses and recommends",
                &path("enabled"),
                false,
            );
            self.toggle_setting(
                ui,
                "Demo account",
                "Practice orders with virtual money",
                &path("demo_enabled"),
                true,
            );
            self.toggle_setting(
                ui,
                "Live account (real money)",
                "Asks before it is turned on",
                &path("live_enabled"),
                false,
            );
            ui.add_space(6.0);
            for (label, help, key, default, max, suffix, whole) in [
                (
                    "Largest buy order",
                    "",
                    "max_order_eur",
                    50.0,
                    1e7,
                    " €",
                    false,
                ),
                (
                    "Largest sell order",
                    "0 means no limit",
                    "max_sell_eur",
                    100.0,
                    1e7,
                    " €",
                    false,
                ),
                ("Smallest order", "", "min_order_eur", 5.0, 1e5, " €", false),
                ("Orders per day", "", "max_daily_orders", 2.0, 1e5, "", true),
                (
                    "Largest part of a position to sell",
                    "",
                    "max_sell_pct_of_position",
                    100.0,
                    100.0,
                    " %",
                    false,
                ),
                (
                    "Don't sell below net profit",
                    "Blocks sells when estimated profit after FX/fees is below this (0 = off)",
                    "min_sell_net_profit_eur",
                    0.0,
                    1e6,
                    " EUR",
                    false,
                ),
            ] {
                let low = if whole { 1.0 } else { 0.0 };
                self.number_setting(
                    ui,
                    label,
                    help,
                    &path(key),
                    default,
                    low..=max,
                    suffix,
                    whole,
                );
            }
            self.toggle_setting(
                ui,
                "Trade without account limits",
                "Ignores the budget per trade and per day",
                &path("unlimited"),
                false,
            );
            self.toggle_setting(
                ui,
                "Take part of the profit",
                "Sells part of a winning position to free cash",
                &path("profit_trim_enabled"),
                true,
            );
        });
    }

    fn symbol_profiles_card(&mut self, ui: &mut egui::Ui) {
        theme::card_fill(ui, |ui| {
            theme::section_header(
                ui,
                "Symbol strategies",
                Some("per-symbol aggressiveness / horizon / news / short"),
            );
            let path = "settings.day_trader.symbol_profiles";
            let mut profiles = core_config::get_path(&self.config, path)
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default();
            let mut changed = false;
            let mut remove: Option<usize> = None;
            for (i, item) in profiles.iter_mut().enumerate() {
                let Some(obj) = item.as_object_mut() else {
                    continue;
                };
                let sym = obj
                    .get("symbol")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(sym.clone()).strong());
                    if ui.small_button("x").on_hover_text(tr("Remove")).clicked() {
                        remove = Some(i);
                    }
                });
                let mut aggr = obj
                    .get("aggressiveness")
                    .and_then(|v| v.as_i64())
                    .unwrap_or(50)
                    .clamp(0, 100) as i32;
                ui.horizontal(|ui| {
                    ui.label(tr("Aggressiveness"));
                    if ui
                        .add(egui::DragValue::new(&mut aggr).range(0..=100).suffix(" %"))
                        .changed()
                    {
                        obj.insert("aggressiveness".into(), serde_json::json!(aggr));
                        changed = true;
                    }
                });
                let mut horizon = obj
                    .get("horizon")
                    .and_then(|v| v.as_str())
                    .unwrap_or("short_term")
                    .to_string();
                egui::ComboBox::from_id_salt(format!("hor-{i}-{sym}"))
                    .selected_text(if horizon == "long_term" {
                        tr("Long term")
                    } else {
                        tr("Short term")
                    })
                    .show_ui(ui, |ui| {
                        if ui
                            .selectable_label(horizon == "short_term", tr("Short term"))
                            .clicked()
                        {
                            horizon = "short_term".into();
                            obj.insert("horizon".into(), serde_json::json!(horizon.clone()));
                            changed = true;
                        }
                        if ui
                            .selectable_label(horizon == "long_term", tr("Long term"))
                            .clicked()
                        {
                            horizon = "long_term".into();
                            obj.insert("horizon".into(), serde_json::json!(horizon.clone()));
                            changed = true;
                        }
                    });
                let mut news = obj
                    .get("news_reactive")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(true);
                if ui.checkbox(&mut news, tr("React to news")).changed() {
                    obj.insert("news_reactive".into(), serde_json::json!(news));
                    changed = true;
                }
                let mut allow_short = obj
                    .get("allow_short")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                if ui
                    .checkbox(&mut allow_short, tr("Allow short (manual)"))
                    .changed()
                {
                    obj.insert("allow_short".into(), serde_json::json!(allow_short));
                    changed = true;
                }
                let mut manual = obj
                    .get("manual_override")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                if ui.checkbox(&mut manual, tr("Manual override")).changed() {
                    obj.insert("manual_override".into(), serde_json::json!(manual));
                    changed = true;
                }
                let mut min_net = obj
                    .get("min_sell_net_profit_eur")
                    .and_then(|v| v.as_f64())
                    .unwrap_or(0.0);
                ui.horizontal(|ui| {
                    ui.label(tr("Min net profit to sell"));
                    if ui
                        .add(
                            egui::DragValue::new(&mut min_net)
                                .range(0.0..=100000.0)
                                .suffix(" EUR"),
                        )
                        .changed()
                    {
                        obj.insert("min_sell_net_profit_eur".into(), serde_json::json!(min_net));
                        changed = true;
                    }
                });
                ui.separator();
            }
            if let Some(i) = remove {
                profiles.remove(i);
                changed = true;
            }
            ui.horizontal(|ui| {
                let mut new_sym = core_config::get_path(&self.config, "settings._new_symbol_profile")
                    .and_then(|v| v.as_str()).unwrap_or("").to_string();
                let resp = ui.add(egui::TextEdit::singleline(&mut new_sym).desired_width(90.0).hint_text("NVDA").background_color(theme::input_bg()));
                if resp.changed() { self.set_value("settings._new_symbol_profile", serde_json::json!(new_sym.clone())); }
                if theme::secondary_button(ui, "Add symbol").clicked() && !new_sym.trim().is_empty() {
                    let sym = new_sym.trim().to_uppercase();
                    if !profiles.iter().any(|p| p.get("symbol").and_then(|v| v.as_str()).unwrap_or("") == sym) {
                        profiles.push(serde_json::json!({"symbol": sym, "horizon":"short_term","aggressiveness":50,"news_reactive":true,"allow_short":false,"manual_override":false,"min_sell_net_profit_eur":0.0}));
                        changed = true;
                    }
                    self.set_value("settings._new_symbol_profile", serde_json::json!(""));
                }
            });
            ui.label(egui::RichText::new(tr("Higher aggressiveness = react to smaller moves (higher risk). Short requires broker support; spot sells remain protected by the fee/profit buffer.")).size(crate::theme::FS_XS).color(theme::muted()));
            if changed {
                core_config::set_path(&mut self.config, path, serde_json::Value::Array(profiles));
                self.config_dirty = true;
            }
        });
    }

    fn assistant_card(&mut self, ui: &mut egui::Ui) {
        theme::card_fill(ui, |ui| {
            theme::section_header(ui, "Analysis", None);
            self.choice_setting(
                ui,
                "Where the AI runs",
                "",
                "settings.execution_mode",
                &[
                    ("auto", "Automatic"),
                    ("locals", "Only on this computer"),
                    ("public", "Only online services"),
                ],
            );
            self.choice_setting(
                ui,
                "AI service",
                "",
                "settings.provider",
                &[
                    ("auto", "Automatic"),
                    ("lmstudio", "LM Studio"),
                    ("ollama", "Ollama"),
                    ("unsloth", "Unsloth Desktop"),
                    ("llamacpp", "llama.cpp"),
                    ("openrouter", "OpenRouter"),
                    ("gemini", "Gemini"),
                    ("groq", "Groq"),
                    ("omniroute", "OmniRoute"),
                    ("opencode_zen", "OpenCode Zen"),
                    ("custom_openai", "Other (OpenAI-compatible)"),
                ],
            );
            self.text_setting(ui, "Decision model", "", "settings.decision_model");
            self.text_setting(ui, "Writing model", "", "settings.writer_model");
            self.text_setting(ui, "Finance model", "", "settings.finance_model");
            self.choice_setting(
                ui,
                "Language of reports",
                "",
                "settings.language",
                &[
                    ("English", "English"),
                    ("Slovak", "Slovak"),
                    ("en", "English"),
                    ("sk", "Slovak"),
                ][..if matches!(
                    self.path_string("settings.language").as_str(),
                    "en" | "sk"
                ) {
                    4
                } else {
                    2
                }],
            );
            self.choice_setting(
                ui,
                "Style",
                "How bold the recommendations are",
                "settings.ai_aggressiveness",
                &[
                    ("balanced", "Balanced"),
                    ("conservative", "Careful"),
                    ("aggressive", "Bold"),
                    ("very_aggressive", "Very bold"),
                ],
            );
            for (label, path, default) in [
                ("Confidence needed to buy", "settings.buy_threshold", 60.0),
                ("Confidence needed to sell", "settings.sell_threshold", 65.0),
            ] {
                self.number_setting(ui, label, "", path, default, 0.0..=100.0, " %", true);
            }
        });
    }

    fn watchlist_card(&mut self, ui: &mut egui::Ui) {
        theme::card_fill(ui, |ui| {
            theme::section_header(ui, "Watchlist", Some("click a symbol to remove it"));
            let tickers = core_config::watchlist(&self.config);
            let mut remove = None;
            ui.horizontal_wrapped(|ui| {
                for ticker in &tickers {
                    if ui
                        .button(format!("{ticker}  ×"))
                        .on_hover_text(tr("Remove"))
                        .clicked()
                    {
                        remove = Some(ticker.clone());
                    }
                }
            });
            if tickers.is_empty() {
                theme::hint(ui, "Nothing here yet.");
            }
            if let Some(ticker) = remove {
                core_config::watchlist_remove(&mut self.config, &[ticker]);
                self.config_dirty = true;
            }
            ui.horizontal(|ui| {
                let edit = ui.add(
                    egui::TextEdit::singleline(&mut self.new_ticker)
                        .hint_text(tr("Symbol, e.g. AAPL"))
                        .desired_width(150.0)
                        .background_color(theme::input_bg()),
                );
                let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                let add = theme::secondary_button(ui, "Add").clicked() || enter;
                if add && !self.new_ticker.trim().is_empty() {
                    let ticker = std::mem::take(&mut self.new_ticker);
                    core_config::watchlist_add(&mut self.config, &[ticker]);
                    self.config_dirty = true;
                }
            });
        });
    }

    fn llm_services_card(&mut self, ui: &mut egui::Ui) {
        theme::card_fill(ui, |ui| {
            theme::section_header(
                ui,
                "LLM services",
                Some("enable/disable each service and set its model"),
            );
            let providers: [(&str, &str, &str, &str); 9] = [
                (
                    "Gemini",
                    "settings.gemini_enabled",
                    "settings.gemini_model",
                    "gemma-4-31b-it",
                ),
                (
                    "OpenRouter",
                    "settings.openrouter_enabled",
                    "settings.openrouter_model",
                    "openrouter/free",
                ),
                (
                    "Groq",
                    "settings.groq_enabled",
                    "settings.groq_model",
                    "llama-3.1-8b-instant",
                ),
                (
                    "OmniRoute",
                    "settings.omniroute_enabled",
                    "settings.omniroute_model",
                    "s3-pro-free",
                ),
                (
                    "OpenCode Zen",
                    "settings.opencode_zen_enabled",
                    "settings.opencode_zen_model",
                    "opencode-zen-free",
                ),
                (
                    "LM Studio (local)",
                    "settings.lmstudio_enabled",
                    "settings.lm_studio_model",
                    "prism-ml/bonsai-27b",
                ),
                (
                    "Unsloth (local)",
                    "settings.unsloth_enabled",
                    "settings.unsloth_model",
                    "unsloth/NVIDIA-Nemotron-3.5-Bolt-E4B-GGUF",
                ),
                (
                    "Ollama (local)",
                    "settings.ollama_enabled",
                    "settings.ollama_model",
                    "ministral-3b-top",
                ),
                (
                    "Custom OpenAI",
                    "settings.custom_openai_enabled",
                    "settings.custom_openai_model",
                    "",
                ),
            ];
            for (name, enabled_key, model_key, hint) in providers {
                ui.horizontal(|ui| {
                    // Default true when unset so existing configs keep working.
                    let mut on = core_config::get_path(&self.config, enabled_key)
                        .and_then(|v| v.as_bool())
                        .unwrap_or(true);
                    if ui.checkbox(&mut on, tr(name)).changed() {
                        self.set_value(enabled_key, serde_json::json!(on));
                    }
                    ui.label(tr("model"));
                    let mut model = core_config::get_path(&self.config, model_key)
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string();
                    let edit = ui.add(
                        egui::TextEdit::singleline(&mut model)
                            .desired_width(260.0)
                            .hint_text(hint)
                            .background_color(theme::input_bg()),
                    );
                    if edit.changed() {
                        self.set_value(model_key, serde_json::json!(model));
                    }
                });
                ui.add_space(2.0);
            }
            theme::hint(ui, "Turn on the services you want. For API runs the stage model names must match the provider's model ids.");
        });
    }

    fn api_keys_card(&mut self, ui: &mut egui::Ui) {
        theme::card_fill(ui, |ui| {
            theme::section_header(ui, "Keys", Some("saved values are never shown"));
            let wide = ui.available_width() > 640.0;
            for entry in self.secrets_status.clone() {
                let input = self.secret_inputs.entry(entry.key.clone()).or_default();
                let edit = egui::TextEdit::singleline(input)
                    .password(true)
                    .background_color(theme::input_bg())
                    .hint_text(tr(if entry.is_set {
                        "new value to replace"
                    } else {
                        "enter value"
                    }));
                ui.horizontal(|ui| {
                    let (dot, _) =
                        ui.allocate_exact_size(egui::vec2(8.0, 30.0), egui::Sense::hover());
                    let color = if entry.is_set {
                        theme::ok()
                    } else {
                        theme::border_strong()
                    };
                    ui.painter().circle_filled(dot.center(), 4.0, color);
                    ui.label(tr(&entry.label)).on_hover_text(&entry.key);
                    theme::hint(ui, if entry.is_set { "saved" } else { "not set" });
                    if wide {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.add(edit.desired_width(260.0));
                        });
                    } else {
                        ui.end_row();
                    }
                });
                if !wide {
                    let input = self.secret_inputs.entry(entry.key.clone()).or_default();
                    ui.add(
                        egui::TextEdit::singleline(input)
                            .password(true)
                            .desired_width(f32::INFINITY)
                            .background_color(theme::input_bg()),
                    );
                }
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if theme::primary_button(ui, "Save keys").clicked() {
                    self.save_secrets();
                }
                if theme::secondary_button(ui, "Clear fields").clicked() {
                    self.secret_inputs.values_mut().for_each(String::clear);
                }
            });
            theme::hint(ui, "Empty fields leave the saved value as it is.");
            theme::kv(ui, "File", self.secrets_path.display().to_string());
        });
    }

    fn all_settings_card(&mut self, ui: &mut egui::Ui) {
        theme::card_fill(ui, |ui| {
            theme::section_header(ui, "All settings", Some("portfolio_config.json"));
            ui.add(
                egui::TextEdit::singleline(&mut self.config_filter)
                    .hint_text(tr("Search settings"))
                    .desired_width(260.0)
                    .background_color(theme::input_bg()),
            );
            ui.add_space(4.0);
            let filter = self.config_filter.trim().to_lowercase();
            let mut changed = false;
            if let Some(map) = self.config.as_object_mut() {
                for (key, value) in map.iter_mut() {
                    changed |= json_editor(ui, value, key, &filter);
                }
            }
            self.config_dirty |= changed;
        });
    }

    /// Persist keys typed into the secrets form (values never leave this call).
    fn save_secrets(&mut self) {
        let pairs: Vec<(String, String)> = self
            .secret_inputs
            .iter()
            .filter(|(_, value)| !value.trim().is_empty())
            .map(|(key, value)| (key.clone(), value.trim().to_string()))
            .collect();
        if pairs.is_empty() {
            self.status = tr("Enter at least one key first.").to_string();
            return;
        }
        match secrets::update(&self.secrets_path, &pairs) {
            Ok(count) => {
                self.status = trf("Keys saved: {}", &[&count.to_string()]);
                self.secret_inputs.values_mut().for_each(String::clear);
                self.reload_secrets();
            }
            Err(exc) => self.status = trf("Keys were not saved: {}", &[&exc]),
        }
    }

    fn save_full_config(&mut self) {
        if self.config_error.is_some() {
            return;
        }
        match core_config::save_json(&self.paths.config_file(), &self.config) {
            Ok(()) => {
                self.config_dirty = false;
                self.status = tr("Settings saved").to_string();
            }
            Err(exc) => self.status = trf("Settings were not saved: {}", &[&exc]),
        }
    }
}

/// True when `path` or anything below it matches the search text.
fn matches(value: &Value, path: &str, filter: &str) -> bool {
    filter.is_empty()
        || path.to_lowercase().replace('_', " ").contains(filter)
        || path.to_lowercase().contains(filter)
        || value.as_object().is_some_and(|map| {
            map.iter()
                .any(|(key, child)| matches(child, &format!("{path}.{key}"), filter))
        })
}

/// Recursive editor for a JSON tree. Returns true when a value changed.
fn json_editor(ui: &mut egui::Ui, value: &mut Value, path: &str, filter: &str) -> bool {
    if !matches(value, path, filter) {
        return false;
    }
    let label = leaf_label(path);
    let mut changed = false;
    match value {
        Value::Object(map) => {
            egui::CollapsingHeader::new(label)
                .id_salt(path)
                .open((!filter.is_empty()).then_some(true))
                .show(ui, |ui| {
                    for (key, child) in map.iter_mut() {
                        changed |= json_editor(ui, child, &format!("{path}.{key}"), filter);
                    }
                });
        }
        Value::Bool(flag) => {
            row(ui, &label, "", |ui| {
                changed = theme::switch(ui, flag).changed()
            });
        }
        Value::Number(number) => row(ui, &label, "", |ui| {
            if let Some(mut edited) = number.as_i64() {
                if ui.add(egui::DragValue::new(&mut edited)).changed() {
                    *number = edited.into();
                    changed = true;
                }
            } else if let Some(mut edited) = number.as_f64() {
                let drag = egui::DragValue::new(&mut edited).speed(0.1);
                if ui.add(drag).changed() {
                    if let Some(new) = serde_json::Number::from_f64(edited) {
                        *number = new;
                        changed = true;
                    }
                }
            }
        }),
        Value::String(text) => row(ui, &label, "", |ui| {
            let edit = egui::TextEdit::singleline(text)
                .desired_width(f32::INFINITY)
                .password(looks_secret(path))
                .background_color(theme::input_bg());
            changed = ui.add(edit).changed();
        }),
        Value::Null => row(ui, &label, "", |ui| theme::hint(ui, "empty")),
        Value::Array(items) => {
            changed = array_editor(ui, items, path, &label);
        }
    }
    changed
}

/// Lists are edited as text and applied when the field loses focus, so typing
/// a comma or an unfinished bracket is not rewritten under the cursor.
fn array_editor(ui: &mut egui::Ui, items: &mut Vec<Value>, path: &str, label: &str) -> bool {
    let simple = items.iter().all(Value::is_string);
    let id = egui::Id::unique(("list-draft", path));
    let as_text = |items: &[Value]| {
        if simple {
            items
                .iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join(", ")
        } else {
            serde_json::to_string_pretty(items).unwrap_or_default()
        }
    };
    let mut text = ui
        .data(|d| d.get_temp::<String>(id))
        .unwrap_or_else(|| as_text(items));
    ui.label(label);
    let edit = if simple {
        egui::TextEdit::singleline(&mut text)
    } else {
        egui::TextEdit::multiline(&mut text)
            .code_editor()
            .desired_rows(4)
    };
    let response = ui.add(
        edit.desired_width(f32::INFINITY)
            .background_color(theme::input_bg()),
    );
    if response.has_focus() {
        ui.data_mut(|d| d.insert_temp(id, text));
        return false;
    }
    if !response.lost_focus() {
        return false;
    }
    let parsed = if simple {
        Some(
            text.split(',')
                .map(str::trim)
                .filter(|part| !part.is_empty())
                .map(|part| Value::String(part.to_string()))
                .collect::<Vec<_>>(),
        )
    } else {
        serde_json::from_str::<Vec<Value>>(&text).ok()
    };
    match parsed {
        Some(new) => {
            ui.data_mut(|d| d.remove::<String>(id));
            let changed = new != *items;
            *items = new;
            changed
        }
        None => {
            // Keep the draft on screen so nothing typed is lost.
            ui.data_mut(|d| d.insert_temp(id, text));
            theme::error(ui, tr("This list is not valid JSON and was not applied."));
            false
        }
    }
}

fn leaf_label(path: &str) -> String {
    let last = path.rsplit('.').next().unwrap_or(path).replace('_', " ");
    let mut chars = last.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => last,
    }
}

fn looks_secret(path: &str) -> bool {
    let last = path.rsplit('.').next().unwrap_or(path).to_lowercase();
    last.contains("secret")
        || last.contains("password")
        || last.contains("token") && !last.contains("tokens")
        || last.ends_with("_key")
        || last == "key"
}
