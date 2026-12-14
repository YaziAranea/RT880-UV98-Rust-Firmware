//! Offline profile editor. A draft never edits the selected BIN or opens COM.
use super::*;
use firmware::operator_profile::{OperatorProfile, ProfileEdits};
use uv98_handheld_ui_state::controller::{
    LightMode, ShortcutAction, SpectrumCapture, SpectrumModulation, LIGHT_MODES, SHORTCUT_ACTIONS,
    SPECTRUM_INTERVALS, STEP_10HZ,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum EditorPage {
    Spectrum,
    Shortcuts,
    Lighting,
}

pub(super) struct Editor {
    source: OperatorProfile,
    path: PathBuf,
    draft: ProfileEdits,
    page: EditorPage,
    confirm_discard: bool,
    error: Option<LocalizedText>,
}

fn action_name(action: ShortcutAction, lang: Language) -> &'static str {
    use ShortcutAction::*;
    #[allow(unreachable_patterns)] // VoiceCall exists only when Cargo unifies voice-keyer features.
    match action {
        None => tr!(lang, "Нет", "None", "Keine"),
        Power => tr!(lang, "Мощность", "Power", "Leistung"),
        Monitor => "Monitor",
        Scan => tr!(lang, "Сканирование", "Scan", "Suchlauf"),
        Reverse => tr!(lang, "Реверс", "Reverse", "Umkehr"),
        Mode => "VFO / MR",
        Step => tr!(lang, "Шаг", "Step", "Schritt"),
        Channels => tr!(lang, "Каналы", "Channels", "Kanäle"),
        Keys => tr!(lang, "Клавиши", "Keys", "Tasten"),
        Lock => tr!(lang, "Блокировка", "Key lock", "Tastensperre"),
        Modulation => tr!(lang, "Модуляция", "Modulation", "Modulation"),
        Zones => tr!(lang, "Зоны", "Zones", "Zonen"),
        SwitchSlot => "A / B",
        Spectrum => tr!(lang, "Спектр", "Spectrum", "Spektrum"),
        Crossband => "Crossband",
        DualWatch => "Dual Watch",
        Cb => "CB",
        RxToneSearch => tr!(
            lang,
            "Поиск RX · CTCSS/DCS",
            "RX scan · CTCSS/DCS",
            "RX-Suche · CTCSS/DCS"
        ),
        TxTone => tr!(
            lang,
            "Тон TX · CTCSS (VFO)",
            "TX tone · CTCSS (VFO)",
            "TX-Ton · CTCSS (VFO)"
        ),
        Squelch => tr!(lang, "Шумоподавитель", "Squelch", "Rauschsperre"),
        _ => tr!(lang, "Голосовая фраза", "Voice clip", "Sprachclip"),
    }
}

impl Editor {
    fn new(source: OperatorProfile, path: PathBuf) -> Result<Self, LocalizedText> {
        Ok(Self {
            draft: source.edits()?,
            source,
            path,
            page: EditorPage::Spectrum,
            confirm_discard: false,
            error: None,
        })
    }

    fn changed(&self) -> bool {
        self.source.edits() != Ok(self.draft)
    }

    fn shortcuts(&mut self, ui: &mut egui::Ui, lang: Language, image_key: Option<u8>) {
        let inherit = tr!(lang, "Из BIN", "From BIN", "Aus BIN");
        let off = tr!(lang, "Выкл.", "Off", "Aus");
        egui::ComboBox::from_label(tr!(lang, "Голосовая фраза", "Voice clip", "Sprachclip"))
            .selected_text(match self.draft.voice {
                None => inherit.to_owned(),
                Some(None) => off.to_owned(),
                Some(Some(digit)) => digit.to_string(),
            })
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut self.draft.voice, None, inherit);
                ui.selectable_value(&mut self.draft.voice, Some(None), off);
                for digit in 0..=9 {
                    ui.selectable_value(
                        &mut self.draft.voice,
                        Some(Some(digit)),
                        digit.to_string(),
                    );
                }
            });
        let voice = self.draft.voice_key(image_key);
        if let Some(digit) = voice {
            ui.colored_label(
                WARNING,
                trf!(
                    lang,
                    "На клавише {} голосовая фраза имеет приоритет.",
                    "The voice clip takes priority on key {}.",
                    "Der Sprachclip hat auf Taste {} Vorrang.",
                    digit
                ),
            );
        }
        egui::Grid::new("profile_keys")
            .num_columns(4)
            .spacing([10.0, 6.0])
            .show(ui, |ui| {
                for (i, binding) in self.draft.bindings.iter_mut().enumerate() {
                    let digit = ((i + 1) % 10) as u8;
                    ui.colored_label(
                        if voice == Some(digit) {
                            WARNING
                        } else {
                            ACCENT
                        },
                        digit.to_string(),
                    );
                    egui::ComboBox::from_id_salt(("profile_key", digit))
                        .width(204.0)
                        .selected_text(action_name(*binding, lang))
                        .show_ui(ui, |ui| {
                            for action in SHORTCUT_ACTIONS {
                                if action as u8 != 17 {
                                    ui.selectable_value(binding, action, action_name(action, lang));
                                }
                            }
                        });
                    if i % 2 == 1 {
                        ui.end_row();
                    }
                }
            });
    }

    fn lighting(&mut self, ui: &mut egui::Ui, lang: Language) {
        let d = &mut self.draft;
        for (label, setting) in [
            (
                tr!(lang, "Экран", "Display", "Display"),
                &mut d.display_light,
            ),
            (tr!(lang, "Клавиши", "Keypad", "Tastatur"), &mut d.key_light),
        ] {
            ui.strong(label);
            ui.horizontal_wrapped(|ui| {
                for mode in LIGHT_MODES {
                    let label = match mode.timeout_ms() {
                        Some(ms) => trf!(lang, "{} с", "{} s", "{} s", ms / 1000),
                        None if mode == LightMode::Off => {
                            tr!(lang, "Выкл.", "Off", "Aus").to_owned()
                        }
                        None => tr!(lang, "Вкл.", "On", "Ein").to_owned(),
                    };
                    ui.selectable_value(setting, mode, label);
                }
            });
        }
        if d.display_light == LightMode::Off {
            ui.colored_label(
                WARNING,
                tr!(
                    lang,
                    "Подсветка экрана останется выключенной даже при нажатии клавиш.",
                    "Display backlight will stay off even when a key is pressed.",
                    "Die Displaybeleuchtung bleibt auch bei Tastendruck aus."
                ),
            );
        }
    }

    fn spectrum(&mut self, ui: &mut egui::Ui, lang: Language) {
        let d = &mut self.draft;
        let unit = tr!(lang, "кГц", "kHz", "kHz");
        ui.label(tr!(lang, "Режим приёма", "Capture mode", "Empfangsmodus"));
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut d.capture, SpectrumCapture::Audio, "RX");
            ui.selectable_value(
                &mut d.capture,
                SpectrumCapture::Sweep,
                tr!(lang, "Обзор", "Sweep", "Sweep"),
            );
            ui.selectable_value(
                &mut d.capture,
                SpectrumCapture::Interleaved,
                tr!(lang, "RX + обзор", "RX + sweep", "RX + Sweep"),
            );
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(tr!(lang, "Модуляция", "Modulation", "Modulation"));
            ui.selectable_value(
                &mut d.modulation,
                SpectrumModulation::Auto,
                tr!(lang, "Авто", "Auto", "Auto"),
            );
            ui.selectable_value(&mut d.modulation, SpectrumModulation::Am, "AM");
            ui.selectable_value(&mut d.modulation, SpectrumModulation::Fm, "FM");
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(tr!(lang, "Точки", "Points", "Messpunkte"));
            for (i, n) in SPECTRUM_INTERVALS.iter().enumerate() {
                ui.selectable_value(&mut d.span, i as u8, (n + 1).to_string());
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(tr!(lang, "Шаг, кГц", "Step, kHz", "Schritt, kHz"));
            for (i, n) in STEP_10HZ.iter().enumerate() {
                ui.selectable_value(&mut d.step, i as u8, (f64::from(*n) / 100.0).to_string());
            }
        });
        let width = u32::from(SPECTRUM_INTERVALS[d.span as usize]) * STEP_10HZ[d.step as usize];
        ui.colored_label(
            ACCENT,
            trf!(
                lang,
                "Полоса обзора {} {}",
                "Sweep span {} {}",
                "Sweep-Breite {} {}",
                f64::from(width) / 100.0,
                unit
            ),
        );
        ui.add(egui::Slider::new(&mut d.trigger, 4..=96).text(tr!(
            lang,
            "Порог",
            "Trigger",
            "Schwelle"
        )));
    }
}

impl FirmwarePane {
    pub(crate) fn has_profile_edits(&self) -> bool {
        self.editor.as_ref().is_some_and(Editor::changed)
    }

    pub(super) fn open_editor(&mut self) {
        self.armed = false;
        let Some(path) = rfd::FileDialog::new()
            .add_filter(
                tr!(
                    self.language,
                    "Профиль настроек",
                    "Operator profile",
                    "Bedienprofil"
                ),
                &["uv98profile"],
            )
            .pick_file()
        else {
            return;
        };
        match OperatorProfile::read(&path).and_then(|source| Editor::new(source, path)) {
            Ok(editor) => self.editor = Some(editor),
            Err(error) => {
                self.error = true;
                self.message = error;
            }
        }
    }

    pub(crate) fn show_editor(&mut self, ctx: &egui::Context, other_busy: bool) {
        let Some(mut editor) = self.editor.take() else {
            return;
        };
        let lang = self.language;
        if editor.confirm_discard {
            let mut discard = false;
            egui::Modal::new(egui::Id::unique("discard_profile")).show(ctx, |ui| {
                ui.set_width(410.0);
                ui.heading(tr!(
                    lang,
                    "Отменить изменения профиля?",
                    "Discard profile changes?",
                    "Profiländerungen verwerfen?"
                ));
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .button(tr!(lang, "Вернуться", "Go back", "Zurück"))
                        .clicked()
                    {
                        editor.confirm_discard = false;
                    }
                    discard = ui
                        .button(tr!(
                            lang,
                            "Не сохранять",
                            "Discard changes",
                            "Änderungen verwerfen"
                        ))
                        .clicked();
                });
            });
            if !discard {
                self.editor = Some(editor);
            }
            return;
        }
        let image_key = self
            .image
            .as_ref()
            .and_then(|i| i.voice_config())
            .and_then(|v| v.key);
        let ready = !self.preview && !other_busy && !self.busy() && !self.has_voice_edits();
        let can_prepare_source = ready
            && self
                .image
                .as_ref()
                .is_some_and(PreparedImage::can_restore_operator_profile);
        let mut save = false;
        let mut prepare = false;
        let mut close = false;
        egui::Modal::new(egui::Id::unique("profile_editor")).show(ctx, |ui| {
            ui.set_width(516.0);
            ui.heading(tr!(
                lang,
                "Профиль рации",
                "Radio profile",
                "Funkgeräteprofil"
            ));
            ui.small(
                editor
                    .path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy(),
            );
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(
                    &mut editor.page,
                    EditorPage::Spectrum,
                    tr!(lang, "Спектр", "Spectrum", "Spektrum"),
                );
                ui.selectable_value(
                    &mut editor.page,
                    EditorPage::Shortcuts,
                    tr!(lang, "Долгие нажатия", "Long presses", "Langdruck"),
                );
                ui.selectable_value(
                    &mut editor.page,
                    EditorPage::Lighting,
                    tr!(lang, "Подсветка", "Backlight", "Beleuchtung"),
                );
            });
            ui.separator();
            egui::ScrollArea::vertical()
                .max_height(262.0)
                .show(ui, |ui| match editor.page {
                    EditorPage::Spectrum => editor.spectrum(ui, lang),
                    EditorPage::Shortcuts => editor.shortcuts(ui, lang, image_key),
                    EditorPage::Lighting => editor.lighting(ui, lang),
                });
            ui.separator();
            if editor.draft.has_tone_keys() {
                ui.colored_label(
                    WARNING,
                    tr!(
                        lang,
                        "Для клавиш тона нужна R60-150A, R61, R62, R63, R64 или R65. R60-96 отклонит всё меню.",
                        "Tone keys need R60-150A, R61, R62, R63, R64 or R65. R60-96 rejects the entire menu.",
                        "Ton-Tasten erfordern R60-150A, R61, R62, R63, R64 oder R65. R60-96 verwirft das ganze Menü."
                    ),
                );
            }
            let sql_unsupported = editor.draft.has_squelch_key()
                && !self.image.as_ref().is_some_and(PreparedImage::supports_squelch_shortcut);
            if sql_unsupported {
                ui.colored_label(WARNING, firmware::operator_profile::squelch_target_error().as_str(lang));
            }
            let can_prepare = can_prepare_source && !sql_unsupported;
            ui.small(if can_prepare {
                tr!(
                    lang,
                    "Для применения подготовьте BIN с manifest.json и прошейте его отдельно.",
                    "To apply, prepare a BIN with manifest.json and flash it separately.",
                    "Zum Anwenden BIN mit manifest.json erstellen und separat flashen."
                )
            } else {
                tr!(
                    lang,
                    "Для подготовки образа сначала выберите исходный BIN с поддержкой профиля.",
                    "To prepare an image, first select a profile-compatible source BIN.",
                    "Zuerst eine Quell-BIN mit Profilunterstützung auswählen."
                )
            });
            if let Some(error) = &editor.error {
                ui.colored_label(ERROR, error.as_str(lang));
            }
            ui.horizontal_wrapped(|ui| {
                save = ui
                    .add_enabled(
                        ready,
                        egui::Button::new(tr!(
                            lang,
                            "Сохранить копию…",
                            "Save a copy…",
                            "Kopie speichern…"
                        )),
                    )
                    .clicked();
                prepare = ui
                    .add_enabled(
                        can_prepare,
                        egui::Button::new(tr!(
                            lang,
                            "Подготовить BIN…",
                            "Prepare BIN…",
                            "BIN erstellen…"
                        )),
                    )
                    .clicked();
                close = ui
                    .button(tr!(lang, "Отмена", "Cancel", "Abbrechen"))
                    .clicked();
            });
        });
        if close {
            if editor.changed() {
                editor.confirm_discard = true;
                self.editor = Some(editor);
            }
            return;
        }
        if save || prepare {
            editor.error = None;
            match editor.source.edited(editor.draft) {
                Err(error) => editor.error = Some(error),
                Ok(profile) if save => {
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter(
                            tr!(lang, "Профиль настроек", "Operator profile", "Bedienprofil"),
                            &["uv98profile"],
                        )
                        .set_file_name("edited.uv98profile")
                        .save_file()
                    {
                        match profile.save_new(&path) {
                            Err(error) => editor.error = Some(error),
                            Ok(()) => {
                                self.error = false;
                                self.message = msgf!(
                                    "Копия сохранена в {}. Рация и BIN не изменены.",
                                    "Saved a copy to {}. Radio and BIN unchanged.",
                                    "Kopie in {} gespeichert. Funkgerät und BIN unverändert.",
                                    path.display()
                                );
                                return;
                            }
                        }
                    }
                }
                Ok(profile) => {
                    if let Some(source) = self.image.clone() {
                        if self.prepare_operator_image(source, Some(profile)) {
                            return;
                        }
                        if self.error {
                            editor.error = Some(self.message.clone());
                        }
                    }
                }
            }
        }
        self.editor = Some(editor);
    }
}

#[cfg(test)]
#[test]
fn editor_renders_all_tabs_in_every_language_without_arming() {
    use crate::ui_language_tests::collect_text;
    for lang in Language::ALL {
        for page in [
            EditorPage::Spectrum,
            EditorPage::Shortcuts,
            EditorPage::Lighting,
        ] {
            let mut pane = super::tests::pane_without_file_or_port();
            pane.set_language(lang);
            let source = firmware::operator_profile::sample_profile();
            let draft = source.edits().unwrap();
            let mut draft_with_keys = draft;
            draft_with_keys.bindings[0] = ShortcutAction::RxToneSearch;
            draft_with_keys.bindings[9] = ShortcutAction::TxTone;
            draft_with_keys.bindings[2] = ShortcutAction::Squelch;
            pane.editor = Some(Editor {
                draft: draft_with_keys,
                page,
                ..Editor::new(source, "test.uv98profile".into()).unwrap()
            });
            let ctx = egui::Context::default();
            crate::configure_style(&ctx);
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(940.0, 640.0),
                )),
                ..Default::default()
            };
            let mut texts = Vec::new();
            for _ in 0..3 {
                let mut frame = ctx.run_ui(input.clone(), |ui| pane.show_editor(ui.ctx(), false));
                frame.textures_delta.clear();
                texts.clear();
                for item in frame.shapes {
                    collect_text(&item.shape, &mut texts);
                }
            }
            let text = texts.join(" ");
            assert!(text.contains("R60-96"), "{text}");
            assert!(
                text.contains(firmware::operator_profile::squelch_target_error().as_str(lang)),
                "{text}"
            );
            assert!(
                text.contains(tr!(
                    lang,
                    "Сохранить копию",
                    "Save a copy",
                    "Kopie speichern"
                )),
                "{text}"
            );
            if page == EditorPage::Shortcuts {
                assert!(
                    text.contains("CTCSS/DCS")
                        && text.contains("CTCSS (VFO)")
                        && text.contains(action_name(ShortcutAction::Squelch, lang)),
                    "{text}"
                );
            } else if page == EditorPage::Lighting {
                assert!(
                    text.contains(tr!(lang, "Экран", "Display", "Display")),
                    "{text}"
                );
                assert!(
                    text.contains(tr!(lang, "Клавиши", "Keypad", "Tastatur")),
                    "{text}"
                );
                assert_eq!(
                    texts
                        .iter()
                        .filter(|s| *s == tr!(lang, "60 с", "60 s", "60 s"))
                        .count(),
                    2
                );
            } else {
                assert!(
                    text.contains(tr!(lang, "Полоса обзора", "Sweep span", "Sweep-Breite")),
                    "{text}"
                );
            }
            assert_eq!(pane.editor.as_ref().unwrap().draft, draft_with_keys);
            assert!(!pane.busy() && !pane.armed);
            assert!(pane.start(&ctx, false).is_err());
        }
    }
}

#[cfg(test)]
fn profile_app(language: Language) -> crate::App {
    let mut app = crate::App {
        tab: crate::Tab::Firmware,
        firmware: super::tests::pane_without_file_or_port(),
        ..crate::App::default()
    };
    app.set_language(language);
    app.firmware.editor = Some(
        Editor::new(
            firmware::operator_profile::sample_profile(),
            "radio.uv98profile".into(),
        )
        .unwrap(),
    );
    app
}

#[cfg(test)]
fn click(app: &mut crate::App, ctx: &egui::Context, label: &str) {
    click_from_back(app, ctx, label, 0);
}

#[cfg(test)]
fn click_from_back(app: &mut crate::App, ctx: &egui::Context, label: &str, skip: usize) {
    use egui::{Event, PointerButton, Pos2};
    let mut window = eframe::Frame::_new_kittest();
    let mut frame = |events: Vec<Event>| {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                Pos2::ZERO,
                egui::vec2(940.0, 640.0),
            )),
            events,
            ..Default::default()
        };
        let mut result = ctx.run_ui(input, |ui| eframe::App::ui(app, ui, &mut window));
        result.textures_delta.clear();
        result
            .shapes
            .into_iter()
            .filter_map(|item| match item.shape {
                egui::epaint::Shape::Text(t) => Some((
                    t.galley.text().to_owned(),
                    t.visual_bounding_rect().center(),
                )),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    frame(vec![]);
    frame(vec![]);
    let items = frame(vec![]);
    let pos = items
        .iter()
        .rev()
        .filter(|(text, _)| text == label)
        .nth(skip)
        .unwrap_or_else(|| panic!("{label}: {items:?}"))
        .1;
    frame(vec![Event::PointerMoved(pos)]);
    for pressed in [true, false] {
        frame(vec![Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        }]);
    }
}

#[cfg(test)]
#[test]
fn native_close_and_cancel_keep_the_profile_draft_until_confirmed() {
    for lang in Language::ALL {
        let mut app = profile_app(lang);
        let ctx = egui::Context::default();
        crate::configure_style(&ctx);
        assert!(!app.needs_confirmation(crate::Action::Close));
        let editor = app.firmware.editor.as_mut().unwrap();
        let original = editor.draft;
        editor.draft.trigger = if original.trigger == 44 { 45 } else { 44 };
        let expected = editor.draft;
        let mut input = egui::RawInput::default();
        input
            .viewports
            .entry(egui::ViewportId::ROOT)
            .or_default()
            .events
            .push(egui::ViewportEvent::Close);
        let mut window = eframe::Frame::_new_kittest();
        let mut output = ctx.run_ui(input, |ui| eframe::App::ui(&mut app, ui, &mut window));
        output.textures_delta.clear();
        assert!(output.viewport_output[&egui::ViewportId::ROOT]
            .commands
            .iter()
            .any(|cmd| matches!(cmd, egui::ViewportCommand::CancelClose)));
        assert!(matches!(app.pending_action, Some(crate::Action::Close)));
        assert!(!app.close_allowed);
        let back = tr!(lang, "Вернуться", "Go back", "Zurück");
        let cancel = tr!(lang, "Отмена", "Cancel", "Abbrechen");
        click(&mut app, &ctx, back);
        assert!(app.pending_action.is_none());
        assert_eq!(app.firmware.editor.as_ref().unwrap().draft, expected);
        click(&mut app, &ctx, cancel);
        click(&mut app, &ctx, back);
        assert_eq!(app.firmware.editor.as_ref().unwrap().draft, expected);
        app.firmware.editor.as_mut().unwrap().draft = original;
        assert!(!app.needs_confirmation(crate::Action::Close));
        app.firmware.editor.as_mut().unwrap().draft = expected;
        click(&mut app, &ctx, cancel);
        click(
            &mut app,
            &ctx,
            tr!(
                lang,
                "Не сохранять",
                "Discard changes",
                "Änderungen verwerfen"
            ),
        );
        assert!(app.firmware.editor.is_none());
        assert!(!app.needs_confirmation(crate::Action::Close));
        assert!(!app.close_allowed && !app.firmware.busy() && !app.firmware.armed);
    }
}

#[cfg(test)]
#[test]
fn clicks_change_sweep_and_digit_zero_without_touching_the_source() {
    let mut app = profile_app(Language::English);
    let editor = app.firmware.editor.as_mut().unwrap();
    let original = editor.draft;
    editor.draft.capture = SpectrumCapture::Audio;
    editor.draft.bindings[9] = ShortcutAction::TxTone;
    let mut draft = editor.draft;
    let ctx = egui::Context::default();
    crate::configure_style(&ctx);
    click(&mut app, &ctx, "RX + sweep");
    click(&mut app, &ctx, "Long presses");
    click(&mut app, &ctx, "TX tone · CTCSS (VFO)");
    click(&mut app, &ctx, "Monitor");
    draft.capture = SpectrumCapture::Interleaved;
    draft.bindings[9] = ShortcutAction::Monitor;
    let editor = app.firmware.editor.unwrap();
    assert_eq!(editor.draft, draft);
    assert_eq!(editor.source.edits().unwrap(), original);
    assert!(!app.firmware.armed);
}

#[cfg(test)]
#[test]
fn independent_backlight_choices_survive_tab_switches_and_revert_to_clean() {
    for lang in Language::ALL {
        let mut app = profile_app(lang);
        let ctx = egui::Context::default();
        crate::configure_style(&ctx);
        let tab = tr!(lang, "Подсветка", "Backlight", "Beleuchtung");
        let original = app.firmware.editor.as_ref().unwrap().draft;
        assert_eq!(
            (original.display_light, original.key_light),
            (LightMode::On, LightMode::On)
        );
        click(&mut app, &ctx, tab);
        // The display row comes first; the keypad row is painted last.
        click_from_back(&mut app, &ctx, tr!(lang, "10 с", "10 s", "10 s"), 1);
        click(&mut app, &ctx, tr!(lang, "30 с", "30 s", "30 s"));
        click(&mut app, &ctx, tr!(lang, "Спектр", "Spectrum", "Spektrum"));
        click(&mut app, &ctx, tab);
        let editor = app.firmware.editor.as_ref().unwrap();
        let expected = ProfileEdits {
            display_light: LightMode::Seconds10,
            key_light: LightMode::Seconds30,
            ..original
        };
        assert_eq!(editor.draft, expected);
        assert_eq!(
            editor.source.edited(editor.draft).unwrap().edits().unwrap(),
            expected
        );
        assert!(app.needs_confirmation(crate::Action::Close));
        let on = tr!(lang, "Вкл.", "On", "Ein");
        click_from_back(&mut app, &ctx, on, 1);
        click(&mut app, &ctx, on);
        assert_eq!(app.firmware.editor.as_ref().unwrap().draft, original);
        assert!(!app.needs_confirmation(crate::Action::Close));
        assert!(!app.firmware.busy() && !app.firmware.armed);
    }
}
