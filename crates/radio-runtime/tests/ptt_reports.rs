#[path = "../../../firmware-diagnostic/src/ptt_reports.rs"]
mod ptt_reports;

use ptt_reports::Reports;

#[test]
fn fifo_preserves_old_reports_and_announces_a_gap_after_overflow() {
    let mut fifo = Reports::new(32);
    assert!(!fifo.pending());
    for arm_time in 1..=10 {
        fifo.push([(arm_time << 16) | 15, 0, 1]);
    }

    for sequence in 1..=8 {
        assert_eq!(
            fifo.pop(),
            Some([(sequence << 16) | (sequence << 4) | 15, 0x200, 0x8001])
        );
        if sequence == 1 {
            fifo.push([0, 7, 0]);
        }
    }
    assert_eq!(fifo.pop(), Some([0xB0, 0x207, 0x8000]));
    assert_eq!(fifo.pop(), None);
    assert!(!fifo.pending());
}

#[test]
fn sequence_and_drop_fields_use_both_words_and_flags_stay_intact() {
    let mut fifo = Reports::new(32);
    for _ in 0..(0xFAAA + 8) {
        fifo.push([0, 0, 0]);
    }
    assert_eq!(fifo.pop(), Some([0x10, 0xAA00, 0x8FA0]));
    for _ in 0..7 {
        fifo.pop().unwrap();
    }
    fifo.push([0x000F_000F, 0x1234_0004, 0xFFFF_000F]);
    assert_eq!(fifo.pop(), Some([0x000F_AB3F, 0x1234_AAF4, 0xFFFF_8FAF]));
}

#[test]
fn sequence_wraps_while_total_dropped_saturates() {
    let mut fifo = Reports::new(32);
    for _ in 0..(u32::from(u16::MAX) + 9) {
        fifo.push([0, 0, 0]);
    }
    assert_eq!(fifo.pop(), Some([0x10, 0xFF00, 0x8FF0]));
    for _ in 0..7 {
        fifo.pop().unwrap();
    }
    fifo.push([0, 0, 0]);
    assert_eq!(fifo.pop(), Some([0x90, 0xFF00, 0x8FF0]));
}

#[test]
fn final_frame_marks_the_limit_and_counts_unreported_backlog() {
    let mut fifo = Reports::new(2);
    for _ in 0..4 {
        fifo.push([0, 0, 0]);
    }
    assert_eq!(fifo.pop(), Some([0x10, 0, 0x8000]));
    assert_eq!(fifo.pop(), Some([0x20, 0x200, 0xC000]));
    fifo.push([0, 0, 0]);
    assert_eq!(fifo.pop(), None);
}
