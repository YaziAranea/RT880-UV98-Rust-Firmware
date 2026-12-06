use super::*;
use crate::{
    configure_style,
    ui_language_tests::{collect_text, export_preview},
    App,
};

fn template(lang: Language) -> Option<PathBuf> {
    Some(
        PathBuf::from(std::env::var_os("UV98_FLASH_BUNDLE")?)
            .join(format!("firmware/UV98-r62-{}.bin", lang.code())),
    )
}

#[test]
fn wizard_blocks_skipped_steps_port_swaps_and_stale_confirmation() {
    let mut w = Wizard::new(Language::English);
    let ctx = egui::Context::default();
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
fn wizard_full_kit_to_mock_bootloader() {
    let Some(stock) = std::env::var_os("UV98_SETUP_STOCK") else {
        return;
    };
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
            assert_ne!(image.sha256, R62[l.index()]);
            firmware::tests::write_setup_to_fake(image.clone(), &root.join(l.code()));
            w.writer.port = "COM7".into();
            assert!(w.preflight().is_err());
            w.writer.port = w.port.clone();
            w.writer.finished = true;
            assert!(w.preflight().is_err());
            w.writer.finished = false;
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
