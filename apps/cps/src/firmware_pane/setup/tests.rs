use super::*;
use crate::{
    configure_style,
    ui_language_tests::{collect_text, export_preview},
    App,
};

// Preserve the published R64 pins as an independent regression control only.
const R64: [&str; 3] = [
    "9a611c066bc4946ba9d81f828c4b497953f54cb07a729c033a18c17661e6ef28",
    "2064d3a5abf9a8daa423aa921e08b82c6eead7aca23ced8c7860cbe43bc86991",
    "dcf05c87bc1bbfa80127c6f4523ff6aae5e9a5770da087ccd2fa015050319021",
];

#[test]
fn wizard_uses_r65_only_and_keeps_the_advanced_path_separate() {
    let mut unique = std::collections::HashSet::new();
    for lang in Language::ALL {
        let pin = R65[lang.index()];
        assert_eq!(pin.len(), 64);
        assert!(pin.bytes().all(|b| b.is_ascii_hexdigit()));
        assert!(!R64.contains(&pin) && unique.insert(pin));
        let relative = format!("firmware/UV98-r65-{}.bin", lang.code());
        assert!(bundled(lang).ends_with(relative));
        assert!(guide_url("UPDATING", lang).contains("/blob/r65/docs/"));
    }
    if let Some(previous) = std::env::var_os("UV98_PREVIOUS_BINS") {
        let paths: Vec<_> = std::env::split_paths(&previous).collect();
        assert_eq!(paths.len(), R64.len(), "supply previous RU, EN, DE");
        for (path, expected) in paths.iter().zip(R64) {
            let old = firmware::prepare(path).expect("advanced R64 source");
            assert_eq!(old.sha256, expected);
            assert!(old.is_personalization_source());
            for lang in Language::ALL {
                assert!(original(path, lang).is_err(), "R64 wizard substitution");
            }
        }
    }
}

fn template(lang: Language) -> Option<PathBuf> {
    Some(
        PathBuf::from(std::env::var_os("UV98_FLASH_BUNDLE")?)
            .join(format!("firmware/UV98-r65-{}.bin", lang.code())),
    )
}

#[test]
fn wizard_blocks_skipped_steps_port_swaps_and_stale_confirmation() {
    let mut w = Wizard::new(Language::English);
    let ctx = egui::Context::default();
    assert!(require_same_target(Some(&[1, 2]), &[1, 2]).is_ok());
    assert!(require_same_target(Some(&[1, 2]), &[3, 4]).is_err());
    assert!(require_same_target(None, &[1, 2]).is_err());
    assert!(!w.checked());
    assert!(w.read(&ctx).is_err() && w.prepare().is_err() && w.preflight().is_err());
    w.step = Step::Backup;
    w.normal = true;
    assert!(w.read(&ctx).is_err());
    w.port = "COM4".into();
    w.ports.push(w.port.clone());
    w.step = Step::Write;
    w.writer.armed = true;
    w.writer.port = "COM5".into();
    assert!(w.write(&ctx).is_err());
    assert!(!w.writer.armed && !w.busy());
    w.writer.armed = true;
    w.back();
    assert_eq!(w.step, Step::Prepare);
    assert!(!w.writer.armed && w.writer.image.is_none());
    w.back();
    assert!(!w.normal && !w.duplicate && w.backup.is_none());
    let mut page = FirmwarePane::default();
    page.set_preview(true);
    assert!(!page.can_open_setup());
    page.set_preview(false);
    page.armed = true;
    assert!(!page.can_open_setup());
}

#[test]
#[ignore = "requires UV98_SETUP_STOCK and UV98_FLASH_BUNDLE fixtures"]
fn wizard_full_kit_to_mock_bootloader() {
    let stock = std::env::var_os("UV98_SETUP_STOCK").expect("set UV98_SETUP_STOCK");
    firmware::profile::tests::with_setup_fixture(|root, manifest, hash| {
        for l in Language::ALL {
            let mut w = Wizard::new(l);
            w.board = true;
            w.channels = true;
            w.stock = Some(PathBuf::from(&stock));
            w.stock_ok().unwrap();
            w.port = "COM4".to_owned();
            w.ports.push(w.port.clone());
            w.folder = Some(root.to_owned());
            w.step = Step::Prepare;
            w.backup = Some(Backup {
                manifest: manifest.to_owned(),
                hash: hash.clone(),
                port: w.port.clone(),
            });
            w.source = template(l).unwrap();
            assert!(check_stock(&w.source).is_err());
            assert!(original(&w.source, Language::ALL[(l.index() + 1) % 3]).is_err());
            assert!(w.prepare().is_err());
            w.duplicate = true;
            w.prepare().unwrap();
            assert_eq!(w.step, Step::Write);
            assert!(!w.writer.armed && !w.busy() && w.preflight().is_err());
            w.writer.armed = true;
            w.preflight().unwrap();
            let image = w.writer.image.clone().unwrap();
            assert_ne!(image.sha256, R65[l.index()]);
            let ctx = egui::Context::default();
            let attempt = |w: &mut Wizard, missing_final: bool| {
                let (tx, rx) = std::sync::mpsc::channel();
                w.writer.receiver = Some(rx);
                let report = firmware::tests::write_setup_to_fake(
                    image.clone(),
                    &root.join(format!("{}-{missing_final}", l.code())),
                    missing_final,
                    |p| tx.send(super::super::Event::Progress(p)).unwrap(),
                );
                tx.send(super::super::Event::Finished(report)).unwrap();
                w.poll(&ctx);
                assert!(!w.writer.armed && !w.busy());
                assert_eq!(w.writer.finished, !missing_final);
                assert_eq!(w.writer.error, missing_final);
                assert_eq!(
                    w.writer.progress.as_ref().unwrap().final_ack_received,
                    !missing_final
                );
            };
            attempt(&mut w, true);
            assert!(w.preflight().is_err());
            w.writer.armed = true;
            w.writer.port = "COM7".into();
            assert!(w.preflight().is_err());
            w.writer.port = w.port.clone();
            attempt(&mut w, false);
            assert!(w.preflight().is_err());
            w.writer.finished = false;
            w.writer.progress = None;
            w.writer.armed = true;
            std::fs::write(&image.path, b"changed").unwrap();
            assert!(w.preflight().is_err());
            w.back();
            assert!(w.writer.image.is_none() && !w.writer.armed);
        }
        assert!(firmware::profile::check_setup_backup(manifest, "swapped", None).is_err());
        std::fs::write(manifest, b"{}").unwrap();
        assert!(firmware::profile::check_setup_backup(manifest, &hash, None).is_err());
    });
}

#[test]
fn wizard_pages_render_in_three_languages_and_two_sizes() {
    for l in Language::ALL {
        for (index, step) in [Step::Check, Step::Backup, Step::Prepare, Step::Write]
            .into_iter()
            .enumerate()
        {
            for size in [[940., 640.], [1080., 670.]] {
                let mut app = App::default();
                app.set_language(l);
                let mut w = Wizard::new(l);
                w.annotate = true;
                w.step = step;
                w.board = true;
                w.channels = true;
                w.normal = true;
                w.ports = vec!["COM4".into()];
                w.port = w.ports[0].clone();
                w.folder = Some("D:/Radio/Backup".into());
                w.backup = Some(Backup {
                    manifest: "D:/Radio/Backup/UV98-read-0001/manifest.json".into(),
                    hash: String::new(),
                    port: w.port.clone(),
                });
                w.duplicate = true;
                w.writer.port = w.port.clone();
                if let Some(path) = template(l) {
                    w.source = path;
                    let mut display = original(&w.source, l).unwrap();
                    display.path =
                        "D:/Radio/Backup/UV98-personal-0001/firmware/UV98-personal.bin".into();
                    w.writer.image = Some(display);
                }
                app.setup = Some(Box::new(w));
                let ctx = egui::Context::default();
                configure_style(&ctx);
                let mut frame = eframe::Frame::_new_kittest();
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(size[0], size[1]),
                    )),
                    ..Default::default()
                };
                let mut warm = ctx.run_ui(input.clone(), |ui| {
                    eframe::App::ui(&mut app, ui, &mut frame)
                });
                let mut output = ctx.run_ui(input, |ui| eframe::App::ui(&mut app, ui, &mut frame));
                warm.textures_delta
                    .append(std::mem::take(&mut output.textures_delta));
                output.textures_delta = std::mem::take(&mut warm.textures_delta);
                let mut texts = Vec::new();
                for shape in &output.shapes {
                    collect_text(&shape.shape, &mut texts);
                }
                let button = [
                    tr!(
                        l,
                        "Проверить заводской BIN…",
                        "Check stock BIN…",
                        "Werks-BIN prüfen…"
                    ),
                    tr!(
                        l,
                        "Считать и сверить",
                        "Read and verify",
                        "Lesen und prüfen"
                    ),
                    tr!(l, "Подготовить образ", "Prepare image", "Image erstellen"),
                    tr!(
                        l,
                        "Записать прошивку",
                        "Write firmware",
                        "Firmware schreiben"
                    ),
                ][index];
                assert!(
                    texts.iter().any(|s| s == button),
                    "{l:?} {step:?} {size:?} {texts:?}"
                );
                assert!(!app.setup.as_ref().unwrap().busy());
                if size[0] <= 1000. {
                    output.textures_delta.clear();
                } else {
                    export_preview(
                        &ctx,
                        output,
                        &format!("setup-{}-{}", l.code(), index + 1),
                        size,
                    );
                }
            }
        }
    }
}

#[test]
fn wizard_entry_and_close_by_pointer_keep_the_editor_intact() {
    use egui::{Event, PointerButton, Pos2};
    for l in Language::ALL {
        let mut app = App::default();
        app.set_language(l);
        let ctx = egui::Context::default();
        configure_style(&ctx);
        let mut frame = eframe::Frame::_new_kittest();
        let mut draw = |app: &mut App, events: Vec<Event>| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    Pos2::ZERO,
                    egui::vec2(940., 640.),
                )),
                events,
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| eframe::App::ui(app, ui, &mut frame));
            output.textures_delta.clear();
            output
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
        let mut click = |app: &mut App, label: &str| {
            draw(app, vec![]);
            let items = draw(app, vec![]);
            let pos = items
                .iter()
                .find(|(text, _)| text == label)
                .unwrap_or_else(|| panic!("{label} {items:?}"))
                .1;
            draw(app, vec![Event::PointerMoved(pos)]);
            for pressed in [true, false] {
                draw(
                    app,
                    vec![Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    }],
                );
            }
        };
        click(
            &mut app,
            tr!(
                l,
                "Первая установка",
                "First installation",
                "Erstinstallation"
            ),
        );
        let w = app.setup.as_ref().unwrap();
        assert_eq!(w.step, Step::Check);
        assert!(!w.busy() && !w.checked() && !w.writer.armed);
        click(&mut app, tr!(l, "Далее", "Next", "Weiter"));
        assert_eq!(app.setup.as_ref().unwrap().step, Step::Check);
        click(
            &mut app,
            tr!(l, "Закрыть мастер", "Close wizard", "Assistent schließen"),
        );
        assert!(app.setup.is_none() && !app.firmware.busy() && !app.radio.busy());
    }
}

#[test]
#[ignore = "two full 4 MiB passes with production inter-frame timing, approx. 3 minutes"]
fn wizard_two_real_protocol_passes_to_saved_backup_without_hardware() {
    let mut w = Wizard::new(Language::Russian);
    w.port = "COM4".to_owned();
    w.step = Step::Backup;
    let root = std::env::temp_dir().join(format!(
        "uv98-wizard-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    crate::radio::simulate_setup_read(&mut w.reader, &root, &w.port);
    w.poll(&egui::Context::default());
    assert_eq!(w.step, Step::Prepare);
    let b = w.backup.as_ref().unwrap();
    assert_eq!(b.port, w.port);
    firmware::profile::check_setup_backup(&b.manifest, &b.hash, None).unwrap();
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn wizard_final_ack_with_cleanup_error_offers_no_repeat_write() {
    for l in Language::ALL {
        let mut app = App::default();
        app.set_language(l);
        let mut w = Wizard::new(l);
        w.step = Step::Write;
        let (tx, rx) = std::sync::mpsc::channel();
        w.writer.receiver = Some(rx);
        tx.send(super::super::Event::Progress(firmware::Progress {
            phase: LocalizedText::default(),
            completed_blocks: 246,
            total_blocks: 246,
            destructive_started: true,
            final_ack_received: true,
        }))
        .unwrap();
        tx.send(super::super::Event::Finished(Err(msg!(
            "Ошибка журнала",
            "Log error",
            "Protokollfehler"
        ))))
        .unwrap();
        app.setup = Some(Box::new(w));
        let ctx = egui::Context::default();
        configure_style(&ctx);
        let mut frame = eframe::Frame::_new_kittest();
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            eframe::App::ui(&mut app, ui, &mut frame)
        });
        output.textures_delta.clear();
        let mut text = vec![];
        for item in &output.shapes {
            collect_text(&item.shape, &mut text);
        }
        assert!(text.iter().any(|t| t
            == tr!(
                l,
                "Проверьте запуск рации",
                "Check radio startup",
                "Gerätestart prüfen"
            )));
        assert!(!text.iter().any(|t| t
            == tr!(
                l,
                "Записать прошивку",
                "Write firmware",
                "Firmware schreiben"
            )
            || t.contains("PTT")));
        let w = app.setup.as_mut().unwrap();
        w.back();
        assert_eq!(w.step, Step::Write);
        assert!(!w.writer.finished && w.writer.error && !w.writer.armed);
    }
}

#[test]
#[ignore = "requires UV98_CANDIDATE_BINS with three pinned R65 public template paths (RU, EN, DE)"]
fn manual_candidate_update_to_fake_bootloader() {
    let list = std::env::var_os("UV98_CANDIDATE_BINS").expect("set UV98_CANDIDATE_BINS");
    let paths: Vec<_> = std::env::split_paths(&list).collect();
    assert_eq!(paths.len(), Language::ALL.len(), "supply RU, EN, DE paths");
    let require_sql = std::env::var("UV98_CANDIDATE_REQUIRE_SQL").as_deref() == Ok("1");
    firmware::profile::tests::with_synthetic_update_profile(|root, manifest, operator| {
        let sql = require_sql.then(|| {
            let mut edits = operator.edits().unwrap();
            edits.bindings[9] = uv98_handheld_ui_state::controller::ShortcutAction::Squelch;
            operator.edited(edits).unwrap()
        });
        let mut hashes = std::collections::HashSet::new();
        for (lang, path) in Language::ALL.into_iter().zip(paths) {
            // Test both the real guided source check and the manual path.
            let pinned = original(&path, lang).expect("matching R65 wizard template");
            assert_eq!(pinned.sha256, R65[lang.index()]);
            for other in Language::ALL {
                if other != lang {
                    assert!(original(&path, other).is_err(), "wrong language accepted");
                }
            }
            let mut pane = super::super::tests::pane_without_file_or_port();
            pane.set_language(lang);
            pane.load_image(path.clone());
            let template = pane.image.as_ref().expect("compatible source BIN").clone();
            assert!(
                hashes.insert(template.sha256.clone()),
                "duplicate source BIN"
            );
            assert!(template.can_restore_operator_profile());
            if require_sql {
                assert!(
                    template.supports_squelch_shortcut(),
                    "{path:?} lacks SQL capability"
                );
            }
            assert!(pane.check_transfer_selection().is_err());
            let personal = firmware::profile::personalize_with_operator(
                &template,
                manifest,
                &root.join(lang.code()),
                Some(sql.as_ref().unwrap_or(operator)),
            )
            .unwrap();
            pane.load_image(personal.path.clone());
            let target = pane.check_transfer_selection().unwrap();
            assert!(target.operator_profile_installed && target.is_personal());
            assert_ne!(target.sha256, template.sha256);
            target.revalidate().unwrap();
            if require_sql {
                let profile = firmware::operator_profile::OperatorProfile::read(
                    &personal.path.with_file_name("operator.uv98profile"),
                )
                .unwrap();
                assert!(profile.edits().unwrap().has_squelch_key());
            }
            let mut final_ack = false;
            let report = firmware::tests::write_setup_to_fake(
                target.clone(),
                &root.join(format!("log-{}", lang.code())),
                false,
                |p| {
                    final_ack |= p.final_ack_received;
                },
            )
            .unwrap();
            assert!(final_ack);
            assert_eq!(report.confirmed_blocks, report.total_blocks);
            // The mock reconstructs and compares every byte against target.
            assert_eq!(firmware::prepare(&path).unwrap().sha256, template.sha256);
            println!("{}: {}  source rejected for direct write; synthetic profile reopened; {}/{} + final ACK (mock only)",
                lang.code(), template.sha256, report.confirmed_blocks, report.total_blocks);
        }
    });
}
