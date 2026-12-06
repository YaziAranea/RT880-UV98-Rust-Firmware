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
