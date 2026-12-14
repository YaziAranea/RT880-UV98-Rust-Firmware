#[path = "../../../firmware-diagnostic/src/boot_settings.rs"]
mod boot_settings;
#[path = "../../../firmware-diagnostic/src/position_save.rs"]
mod position_save;

use position_save::{admit_write, profile_available, rx_quiet, PositionSave, Write};
use uv98_settings_store::Settings;

#[test]
fn software_open_audio_does_not_hide_the_hardware_carrier_state() {
    assert!(rx_quiet(0, true, true));
    assert!(!rx_quiet(2, true, true));
    assert!(!rx_quiet(2, false, false));
    assert!(!rx_quiet(0, true, false));
    assert!(rx_quiet(0, false, false));
}

#[test]
fn explicit_and_position_writes_wait_for_safe_fresh_rx_and_input() {
    assert_eq!(admit_write(true, false, true, || panic!()), Write::Deferred);
    assert_eq!(admit_write(true, true, true, || false), Write::Deferred);
    assert_eq!(admit_write(true, true, true, || true), Write::Ready);
    assert_eq!(
        admit_write(true, true, false, || panic!()),
        Write::Unavailable
    );
    assert_eq!(admit_write(false, true, true, || panic!()), Write::Deferred);
}

#[test]
fn waits_for_a_changed_quiet_position_and_coalesces_transient_changes() {
    let a = [1, 2];
    let b = [3, 4];
    let mut save = PositionSave::new(a, 0);
    assert_eq!(save.observe(Some(a), 1_000), None);
    assert_eq!(save.observe(Some(b), 1_001), None);
    assert_eq!(save.observe(Some(a), 1_002), None);
    assert_eq!(save.observe(Some(a), 2_000), None);
    assert_eq!(save.observe(Some(b), 2_001), None);
    assert_eq!(save.observe(None, 2_750), None);
    assert_eq!(save.observe(Some(b), 3_000), None);
    assert_eq!(save.observe(Some(b), 3_749), None);
    assert_eq!(save.observe(Some(b), 3_750), Some(b));
    save.attempted(3_750, Some(b));
    assert_eq!(save.observe(Some(b), 4_000), None);
    assert_eq!(save.observe(Some(a), 4_001), None);
    assert_eq!(save.observe(Some(a), 4_751), Some(a));
}

#[test]
fn throttles_retries_and_recovers_a_durable_readback_across_clock_wrap() {
    let a = [1, 2];
    let b = [3, 4];
    let mut save = PositionSave::new(a, u32::MAX - 750);
    assert_eq!(save.observe(Some(b), u32::MAX - 749), None);
    assert_eq!(save.observe(Some(b), 0), Some(b));
    save.attempted(0, None);
    assert_eq!(save.observe(Some(b), 29_999), None);
    assert_eq!(save.observe(Some(b), 30_000), Some(b));
    save.attempted(30_000, Some(b));
    assert_eq!(save.observe(Some(b), 100_000), None);
}

fn stock_field(offset: u16, bytes: &mut [u8]) -> bool {
    match offset {
        76 => bytes.copy_from_slice(b"ALPHA           "),
        166 => bytes.copy_from_slice(&[3]),
        _ => panic!("unexpected stock read"),
    }
    true
}

#[test]
fn first_start_accepts_valid_and_erased_stock_fields() {
    for erased in [false, true] {
        let mut store = Some(());
        let mut offsets = Vec::new();
        let settings = boot_settings::resolve(None, &mut store, 21, |offset, bytes| {
            offsets.push(offset);
            if erased {
                bytes.fill(0xff);
                true
            } else {
                stock_field(offset, bytes)
            }
        });
        assert_eq!(offsets, [76, 166]);
        assert_eq!(settings.microphone_gain, Some(21));
        assert_eq!(settings.roger_enabled, !erased);
        assert_eq!(
            settings.name,
            if erased { [0xff; 16] } else { *b"ALPHA           " }
        );
        assert!(profile_available(store.as_ref(), false, true, |_| true));
        assert!(!profile_available(store.as_ref(), false, true, |_| false));
        assert_eq!(
            admit_write(true, true, store.is_some(), || true),
            Write::Ready
        );
    }
}

#[test]
fn incomplete_identity_disables_profile_export_and_all_saves_for_this_boot() {
    // Includes a failure at deselect, after the complete field was copied.
    for (failed_field, received) in (0..=16).map(|n| (76, n)).chain([(166, 0), (166, 1)]) {
        let mut store = Some(());
        let mut offsets = Vec::new();
        let settings = boot_settings::resolve(None, &mut store, 19, |offset, bytes| {
            offsets.push(offset);
            if offset == failed_field {
                let mut field = [0; 16];
                stock_field(offset, &mut field[..bytes.len()]);
                bytes[..received].copy_from_slice(&field[..received]);
                return false;
            }
            stock_field(offset, bytes)
        });
        assert_eq!(offsets.last(), Some(&failed_field));
        assert_eq!(settings.name, [0xff; 16]);
        assert!(!settings.roger_enabled);
        assert_eq!(settings.microphone_gain, Some(19));
        assert!(store.is_none());
        assert!(!profile_available(store.as_ref(), false, true, |_| panic!()));
        assert_eq!(
            admit_write(true, true, store.is_some(), || panic!()),
            Write::Unavailable
        );
    }
}

#[test]
fn committed_identity_needs_no_stock_reads_and_still_exports() {
    let committed = Settings {
        name: *b"BRAVO           ",
        roger_enabled: true,
        microphone_gain: Some(12),
        positions: Some([14_550_000, 43_350_000]),
        voice_shortcut: Some(None),
        menu: None,
    };
    let mut store = Some(());
    let restored = boot_settings::resolve(Some(committed), &mut store, 19, |_, _| {
        panic!("must not rely on an unreadable fallback")
    });
    assert_eq!(restored, committed);
    assert!(profile_available(store.as_ref(), true, true, |_| panic!()));
    assert!(!profile_available(store.as_ref(), true, false, |_| panic!()));
    assert_eq!(
        admit_write(true, true, store.is_some(), || true),
        Write::Ready
    );
}

#[test]
fn healthy_stock_does_not_reopen_a_protected_or_conflicting_store() {
    let mut store: Option<()> = None;
    let settings = boot_settings::resolve(None, &mut store, 16, stock_field);
    assert_eq!(settings.name, *b"ALPHA           ");
    assert!(settings.roger_enabled);
    assert!(store.is_none());
    assert!(!profile_available(store.as_ref(), false, true, |_| panic!()));
}
