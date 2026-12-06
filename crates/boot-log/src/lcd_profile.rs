//! Bounded spectrum timing samples for a diagnostic build. Only the caller
//! reads DWT and only a quiet loop may drain the accumulated sample.
#[derive(Default)]
pub struct Meter {
    rows: u32,
    cycles: u32,
    pixels: u32,
    sent: u8,
}

impl Meter {
    pub fn add(&mut self, rows: u16, start: u32, end: u32, pixels: u32) {
        if rows == 0 || self.rows >= 128 || self.sent == 8 {
            return;
        }
        let cycles = end.wrapping_sub(start);
        if pixels > cycles {
            return;
        }
        self.rows += u32::from(rows);
        self.cycles = self.cycles.saturating_add(cycles);
        self.pixels = self.pixels.saturating_add(pixels);
    }

    pub fn take(&mut self) -> Option<[u32; 3]> {
        if self.rows < 128 {
            return None;
        }
        let frame = [self.rows, self.cycles, self.pixels];
        *self = Self {
            sent: self.sent + 1,
            ..Self::default()
        };
        Some(frame)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrap_empty_invalid_freeze_and_quota() {
        let mut m = Meter::default();
        for _ in 0..8 {
            m.add(0, 1, 200, 0);
            m.add(128, 0, 10, 11);
            for _ in 0..21 {
                m.add(6, u32::MAX - 19, 10, 20);
            }
            assert_eq!(m.take(), None);
            m.add(4, 0, 20, 9);
            m.add(6, 0, 100, 100);
            assert_eq!(m.take(), Some([130, 650, 429]));
            assert_eq!(m.take(), None);
        }
        m.add(128, 0, 100, 90);
        assert_eq!(m.take(), None);
    }
}
