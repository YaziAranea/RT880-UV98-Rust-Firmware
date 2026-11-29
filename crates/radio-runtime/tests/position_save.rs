#[path = "../../../firmware-diagnostic/src/position_save.rs"]
mod position_save;

use position_save::{rx_quiet, PositionSave};

#[test]
fn software_open_audio_does_not_hide_the_hardware_carrier_state() {
    assert!(rx_quiet(0, true, true));
    assert!(!rx_quiet(2, true, true));
    assert!(!rx_quiet(2, false, false));
    assert!(!rx_quiet(0, true, false));
    assert!(rx_quiet(0, false, false));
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
