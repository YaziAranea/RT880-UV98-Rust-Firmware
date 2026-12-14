use super::*;

pub(in crate::firmware) fn record(digest: [u8; 32], menu: Option<[u8; 80]>) -> [u8; BYTES] {
    let controller = Controller::new(&[0; 128], DEFAULT_FREQUENCY_10HZ);
    let settings = Settings {
        name: *b"R0ABC\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff",
        roger_enabled: true,
        microphone_gain: Some(31),
        positions: None,
        voice_shortcut: Some(None),
        menu: None,
    };
    let marker = MAGIC.as_chunks::<4>().0;
    let words = format::encode(
        core::array::from_fn(|index| u32::from_le_bytes(marker[index])),
        digest,
        &settings,
        controller.positions(),
        &menu.unwrap_or_else(|| controller.menu_preferences([2, 6])),
    );
    let mut bytes = [0; BYTES];
    for (chunk, word) in bytes.as_chunks_mut::<4>().0.iter_mut().zip(words) {
        *chunk = word.to_le_bytes();
    }
    bytes
}

#[test]
fn tone_shortcuts_survive_operator_profile_capture() {
    use uv98_handheld_ui_state::controller::ShortcutAction;
    let mut ui = Controller::new(&[0; 128], DEFAULT_FREQUENCY_10HZ);
    assert!(ui.set_binding(7, ShortcutAction::RxToneSearch));
    assert!(ui.set_binding(0, ShortcutAction::TxTone));
    let menu = ui.menu_preferences([2, 6]);
    let bytes = record([9; 32], Some(menu));
    let parsed = OperatorProfile::parse(bytes).unwrap_or_else(|_| panic!("valid shortcuts"));
    assert_eq!(parsed.settings.menu, Some(menu));
    assert_eq!(parsed.bytes(), &bytes);
}

fn line(code: u32, details: &[u8]) -> Vec<u8> {
    let mut prefix = format!("UV98D1 {code:08X}").into_bytes();
    for chunk in details.as_chunks::<4>().0 {
        let word = u32::from_le_bytes(*chunk);
        prefix.extend(format!(" {word:08X}").bytes());
    }
    let sum = prefix.iter().copied().fold(0u8, u8::wrapping_add);
    prefix.extend(format!("*{sum:02X}\r\n").bytes());
    prefix
}

fn wire(bytes: &[u8; BYTES]) -> Vec<Vec<u8>> {
    bytes
        .chunks_exact(12)
        .enumerate()
        .map(|(index, chunk)| line(FIRST_FRAME + index as u32, chunk))
        .collect()
}

pub(in crate::firmware) fn capture_record(digest: [u8; 32]) -> [u8; BYTES] {
    let mut capture = Capture::new();
    let bytes = record(digest, None);
    *wire(&bytes)
        .concat()
        .into_iter()
        .find_map(|byte| capture.push(byte))
        .expect("expected complete profile")
        .unwrap()
        .bytes()
}

#[test]
fn receives_only_contiguous_complete_checked_profile_frames() {
    let bytes = record([0x66; 32], None);
    let radio = wire(&bytes);
    let mut capture = Capture::new();
    let unrelated = line(0x122, &[0; 12]);
    assert!(unrelated.iter().all(|&byte| capture.push(byte).is_none()));
    let mut mangled = radio[3].clone();
    mangled[44] ^= 1;
    for chunks in [
        radio[..radio.len() - 1].concat(),
        [&radio[..3], &radio[4..]].concat().concat(),
        [radio[..3].concat(), mangled, radio[4..].concat()].concat(),
    ] {
        assert!(chunks.iter().all(|&byte| capture.push(byte).is_none()));
    }
    let captured: Vec<_> = radio
        .concat()
        .iter()
        .filter_map(|&byte| capture.push(byte))
        .collect();
    assert_eq!(captured.len(), 1);
    assert_eq!(
        captured.into_iter().next().unwrap().unwrap().bytes(),
        &bytes
    );
    let unavailable = line(UNAVAILABLE_FRAME, &[0; 12])
        .into_iter()
        .find_map(|byte| capture.push(byte))
        .unwrap();
    assert!(unavailable.is_err());
}

#[test]
fn rejects_bad_files_and_wrong_calibration_before_building_a_seed() {
    let bytes = record([0x66; 32], None);
    let capture = OperatorProfile::parse(bytes).unwrap();
    let journal = capture.journal(&[0x66; 32]).unwrap();
    assert!(journal[..192].iter().any(|&byte| byte != 0xff));
    assert!(journal[192..].iter().all(|&byte| byte == 0xff));
    assert!(capture.journal(&[0x55; 32]).is_err());
    let mut bad_crc = bytes;
    bad_crc[60] ^= 1;
    assert!(OperatorProfile::parse(bad_crc).is_err());
    assert!(OperatorProfile::parse(record([0x66; 32], Some([0xff; 80]))).is_err());
    assert!(OperatorProfile::parse(record([0; 32], None)).is_err());
}

#[test]
fn supported_image_requires_complete_reset_instruction_before_journal() {
    let mut image = vec![0xff; IMAGE_BYTES];
    image[1024..1024 + profile::MAGIC.len()].copy_from_slice(profile::MAGIC);
    image[1280..1280 + MAGIC.len()].copy_from_slice(&MAGIC);
    for (offset, allowed) in [
        (JOURNAL_START - 4, true),
        (JOURNAL_START - 2, false),
        (JOURNAL_START, false),
    ] {
        let reset = APPLICATION_BASE + offset as u32 | 1;
        image[4..8].copy_from_slice(&reset.to_le_bytes());
        assert_eq!(require_supported(&image).is_ok(), allowed);
    }
}

#[test]
fn all_long_keys_match_the_firmware_and_preserve_unrelated_bytes() {
    use uv98_handheld_ui_state::controller::SHORTCUT_ACTIONS;
    let input = record([7; 32], None);
    let original = OperatorProfile::parse(input).unwrap();
    assert_eq!(original.edits().unwrap().voice_key(Some(3)), None);
    assert_eq!(
        original.edited(original.edits().unwrap()).unwrap().bytes(),
        &input
    );
    for digit in 0..=9 {
        for action in SHORTCUT_ACTIONS {
            if action as u8 == 17 {
                continue;
            }
            let mut controller = Controller::new(&[0; 128], DEFAULT_FREQUENCY_10HZ);
            assert!(controller.set_binding(digit, action));
            let mut draft = original.edits().unwrap();
            draft.bindings[((digit + 9) % 10) as usize] = action;
            let updated = original.edited(draft).unwrap();
            assert_eq!(
                updated.bytes(),
                &record([7; 32], Some(controller.menu_preferences([2, 6])))
            );
        }
    }
}

#[test]
fn spectrum_limits_crc_and_voice_precedence() {
    use uv98_handheld_ui_state::controller::{SpectrumCapture, SpectrumModulation};
    let mut original = OperatorProfile::parse(record([8; 32], None)).unwrap();
    original.settings.voice_shortcut = Some(Some(0));
    assert_eq!(original.edits().unwrap().voice_key(Some(1)), Some(0));
    original.settings.voice_shortcut = None;
    assert_eq!(original.edits().unwrap().voice_key(Some(1)), Some(1));
    let mut d = original.edits().unwrap();
    for span in 0..5 {
        for step in 0..6 {
            for trigger in [4, 37, 96] {
                for capture in [
                    SpectrumCapture::Audio,
                    SpectrumCapture::Sweep,
                    SpectrumCapture::Interleaved,
                ] {
                    for modulation in [
                        SpectrumModulation::Auto,
                        SpectrumModulation::Am,
                        SpectrumModulation::Fm,
                    ] {
                        d = ProfileEdits {
                            span,
                            step,
                            trigger,
                            capture,
                            modulation,
                            ..d
                        };
                        let result = original.edited(d).unwrap();
                        assert_eq!(result.edits().unwrap(), d);
                        assert_eq!(result.edits().unwrap().voice_key(Some(2)), Some(2));
                        assert_eq!(&result.bytes()[72..107], &original.bytes()[72..107]);
                        assert_eq!(&result.bytes()[112..152], &original.bytes()[112..152]);
                    }
                }
            }
        }
    }
    for bad in [
        ProfileEdits { span: 5, ..d },
        ProfileEdits { step: 6, ..d },
        ProfileEdits { trigger: 3, ..d },
        ProfileEdits { trigger: 97, ..d },
    ] {
        assert!(original.edited(bad).is_err());
    }
    let mut corrupt = *original.edited(d).unwrap().bytes();
    corrupt[107] ^= 1;
    assert!(OperatorProfile::parse(corrupt).is_err());
}

#[test]
fn voice_override_roundtrips_without_replacing_key_bindings() {
    let source = OperatorProfile::parse(record([1; 32], None)).unwrap();
    let mut d = source.edits().unwrap();
    for key in [None, Some(None), Some(Some(0)), Some(Some(9))] {
        d.voice = key;
        let saved = source.edited(d).unwrap();
        assert_eq!(saved.edits().unwrap(), d);
        assert_eq!(&saved.bytes()[64..152], &source.bytes()[64..152]);
    }
    d.voice = Some(Some(10));
    assert!(source.edited(d).is_err());
}

#[test]
fn sql_shortcut_wire_id_roundtrips_without_admitting_reserved_ids() {
    use uv98_handheld_ui_state::controller::ShortcutAction;
    let mut ui = Controller::new(&[0; 128], DEFAULT_FREQUENCY_10HZ);
    // Controller takes digits, while V1 stores keys 1 through 9, then 0.
    // Assert literal wire offsets independently of the controller table.
    assert!(ui.set_binding(1, ShortcutAction::RxToneSearch));
    assert!(ui.set_binding(2, ShortcutAction::TxTone));
    assert!(ui.set_binding(0, ShortcutAction::Squelch));
    let menu = ui.menu_preferences([2, 6]);
    assert_eq!([menu[21], menu[22], menu[30]], [18, 19, 20]);

    let bytes = record([0x44; 32], Some(menu));
    assert_eq!([bytes[93], bytes[94], bytes[102]], [18, 19, 20]);
    let mut capture = Capture::new();
    let parsed = wire(&bytes)
        .concat()
        .into_iter()
        .find_map(|byte| capture.push(byte))
        .unwrap()
        .unwrap();
    let original = parsed.edits().unwrap();
    assert_eq!(parsed.bytes(), &bytes);
    assert!(original.has_squelch_key());
    assert_eq!(original.bindings[0], ShortcutAction::RxToneSearch);
    assert_eq!(original.bindings[1], ShortcutAction::TxTone);
    assert_eq!(original.bindings[9], ShortcutAction::Squelch);
    let mut edited = original;
    edited.trigger = 54;
    let updated = parsed.edited(edited).unwrap();
    assert_eq!(updated.edits().unwrap(), edited);
    assert_eq!(updated.settings.menu.unwrap()[30], 20);

    // Re-encode with a valid CRC; these must fail on the menu value itself.
    for code in [17, 21, 255] {
        let mut bad = menu;
        bad[30] = code;
        assert!(OperatorProfile::parse(record([0x44; 32], Some(bad))).is_err());
    }
}

// Frozen synthetic V1 produced by R62 (b6299c7), not by the code under test.
// R62 test record with calibration placeholder [0x42; 32], display 20 s,
// keypad off, a tone shortcut and DTMF memory "123#". No radio data.
#[rustfmt::skip]
const R62_LIGHTS: [u8; 156] = [
    85, 86, 57, 56, 79, 80, 83, 69, 84, 118, 49, 0,
    66, 66, 66, 66, 66, 66, 66, 66, 66, 66, 66, 66,
    66, 66, 66, 66, 66, 66, 66, 66, 66, 66, 66, 66,
    66, 66, 66, 66, 66, 66, 66, 66, 82, 48, 65, 66,
    67, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255,
    191, 2, 0, 0, 240, 3, 222, 0, 240, 3, 222, 0,
    0, 0, 0, 0, 0, 0, 4, 0, 0, 4, 0, 0,
    4, 0, 2, 1, 2, 2, 6, 0, 1, 18, 2, 3,
    4, 5, 6, 7, 8, 9, 13, 3, 0, 2, 0, 0,
    5, 24, 0, 0, 49, 50, 51, 35, 0, 0, 0, 0,
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    0, 0, 0, 0, 4, 0, 0, 0, 11, 37, 184, 12,
];

#[test]
fn r62_lighting_roundtrip_preserves_every_other_profile_byte() {
    use uv98_handheld_ui_state::controller::{LightMode, LIGHT_MODES};
    let source = OperatorProfile::parse(R62_LIGHTS).unwrap();
    let old = source.edits().unwrap();
    assert_eq!(old.display_light, LightMode::Seconds20);
    assert_eq!(old.key_light, LightMode::Off);
    assert_eq!(source.edited(old).unwrap().bytes(), &R62_LIGHTS);

    for (display, display_light) in LIGHT_MODES.into_iter().enumerate() {
        for (keys, key_light) in LIGHT_MODES.into_iter().enumerate() {
            let changes = ProfileEdits {
                display_light,
                key_light,
                ..old
            };
            let saved = source.edited(changes).unwrap();
            let bytes = saved.bytes();
            // Only the two V1 lighting fields and trailing CRC may change.
            assert_eq!(&bytes[..84], &R62_LIGHTS[..84]);
            assert_eq!(&bytes[84..86], &[display as u8, keys as u8]);
            assert_eq!(&bytes[86..152], &R62_LIGHTS[86..152]);
            let parsed = OperatorProfile::parse(*bytes).unwrap();
            assert_eq!(parsed.edits().unwrap(), changes);
            let mut controller = Controller::new(&[0; 128], DEFAULT_FREQUENCY_10HZ);
            let menu = parsed.settings.menu.unwrap();
            assert_eq!(controller.restore_menu_preferences(&menu), Some([2, 6]));
            assert_eq!(controller.view_ref().display_light, display_light);
            assert_eq!(controller.view_ref().key_light, key_light);
            assert_eq!(parsed.edited(old).unwrap().bytes(), &R62_LIGHTS);
        }
    }
}

#[test]
fn r62_profile_copy_reopens_with_independent_backlights_and_preserves_the_original() {
    use uv98_handheld_ui_state::controller::LightMode;
    let dir = std::env::temp_dir().join(format!(
        "uv98-cps-light-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&dir).unwrap();
    let original = dir.join("r62.uv98profile");
    let copy = dir.join("copy.uv98profile");
    fs::write(&original, R62_LIGHTS).unwrap();
    let source = OperatorProfile::read(&original).unwrap();
    let mut draft = source.edits().unwrap();
    draft.display_light = LightMode::Seconds10;
    draft.key_light = LightMode::Seconds30;
    draft.trigger = 44;
    let updated = source.edited(draft).unwrap();
    assert!(updated.save_new(&original).is_err());
    updated.save_new(&copy).unwrap();
    let reopened = OperatorProfile::read(&copy).unwrap();
    assert_eq!(reopened.edits().unwrap(), draft);
    assert_eq!(reopened.bytes(), updated.bytes());
    assert_eq!(fs::read(&original).unwrap(), R62_LIGHTS);
    fs::remove_file(original).unwrap();
    fs::remove_file(copy).unwrap();
    fs::remove_dir(dir).unwrap();
}
