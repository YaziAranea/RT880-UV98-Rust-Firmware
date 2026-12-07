//! Per-pass DWT totals. Output is emitted only between completed sweeps.
use uv98_spectrum::{compact::Plot, Range};

#[derive(Clone, Copy, Default, Debug, Eq, PartialEq)]
pub struct Meter {
    pub cycles: u32,
    pub reads: u16,
    pub writes: u16,
}

impl Meter {
    pub fn add(&mut self, before: u32, after: u32, read: bool) {
        self.cycles = self.cycles.saturating_add(after.wrapping_sub(before));
        let count = if read {
            &mut self.reads
        } else {
            &mut self.writes
        };
        *count = count.saturating_add(1);
    }

    pub fn report(self, range: Range, plot: &Plot) -> (u32, [[u32; 3]; 3]) {
        let base = if crate::scope::optimized_pass(plot.sweep.wrapping_sub(1)) {
            0x1a0
        } else {
            0x17d
        };
        let mut sum = 0u32;
        let mut min = u16::MAX;
        let mut max = 0;
        let mut peak = 0;
        let mut count = 0;
        for (index, &value) in plot.latest.iter().take(range.len()).enumerate() {
            if plot.valid(index) && plot.fresh(index) {
                if count == 0 || value > max {
                    peak = index as u32;
                    max = value;
                }
                min = min.min(value);
                sum += u32::from(value);
                count += 1;
            }
        }
        (
            base,
            [
                [
                    range.start_10hz(),
                    range.step_10hz(),
                    ((range.len() as u32) << 24) | (plot.sweep & 0x00ff_ffff),
                ],
                [
                    u32::from(plot.elapsed_ms),
                    self.cycles,
                    (u32::from(self.reads) << 16) | u32::from(self.writes),
                ],
                [
                    sum,
                    (u32::from(min) << 16) | u32::from(max),
                    (peak << 16) | count,
                ],
            ],
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wrapping_clock_and_saturated_totals() {
        let mut meter = Meter::default();
        meter.add(u32::MAX - 5, 4, true);
        assert_eq!(meter.cycles, 10);
        meter.writes = u16::MAX;
        meter.add(0, u32::MAX, false);
        assert_eq!(
            meter,
            Meter {
                cycles: u32::MAX,
                writes: u16::MAX,
                reads: 1
            }
        );
    }
    #[test]
    fn encoding_uses_only_fresh_valid_bins_and_first_maximum() {
        let mut plot = Plot::EMPTY;
        plot.latest[..5].copy_from_slice(&[511, 0, 9, 7, 9]);
        plot.valid[0] = 0b11101;
        plot.fresh[0] = 0b11110;
        plot.elapsed_ms = 91;
        let meter = Meter {
            cycles: 12,
            reads: 4,
            writes: 3,
        };
        for n in 1..=8 {
            plot.sweep = n;
            let (base, rows) = meter.report(Range::new(100, 120, 5).unwrap(), &plot);
            let fast = cfg!(feature = "rf-thumb")
                && (!cfg!(feature = "rf-ab") || [2, 3, 6, 7].contains(&n));
            assert_eq!(base, if fast { 0x1a0 } else { 0x17d });
            assert_eq!(
                rows,
                [
                    [100, 5, 5 << 24 | n],
                    [91, 12, 4 << 16 | 3],
                    [25, 7 << 16 | 9, 2 << 16 | 3]
                ]
            );
        }
    }
}
