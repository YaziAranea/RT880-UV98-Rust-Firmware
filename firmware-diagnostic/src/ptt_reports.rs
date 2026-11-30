const CAPACITY: usize = 8;

#[derive(Clone, Copy)]
struct Report {
    sequence: u16,
    words: [u32; 3],
}

pub struct Reports {
    entries: [Report; CAPACITY],
    head: usize,
    len: usize,
    sequence: u16,
    dropped: u16,
    remaining: u8,
}

impl Reports {
    pub const fn new(allowance: u8) -> Self {
        Self {
            entries: [Report {
                sequence: 0,
                words: [0; 3],
            }; CAPACITY],
            head: 0,
            len: 0,
            sequence: 0,
            dropped: 0,
            remaining: allowance,
        }
    }

    pub fn push(&mut self, words: [u32; 3]) {
        if self.remaining == 0 {
            return;
        }
        self.sequence = self.sequence.wrapping_add(1);
        if self.len == CAPACITY {
            self.dropped = self.dropped.saturating_add(1);
            return;
        }
        self.entries[(self.head + self.len) % CAPACITY] = Report {
            sequence: self.sequence,
            words,
        };
        self.len += 1;
    }

    pub fn pending(&self) -> bool {
        self.len != 0 && self.remaining != 0
    }

    pub fn pop(&mut self) -> Option<[u32; 3]> {
        if !self.pending() {
            return None;
        }
        let Report { sequence, words } = self.entries[self.head];
        self.head = (self.head + 1) % CAPACITY;
        self.len -= 1;
        self.remaining -= 1;
        if self.remaining == 0 {
            self.dropped = self.dropped.saturating_add(self.len as u16);
        }

        // 0x178 keeps the original flags in bits 0..3 and timing in
        // bits 16..31. The third word's bit 15 marks the added fields.
        // Bit 14 marks the final report allowed this boot. Its drop count
        // includes queued reports the budget will not let us send.
        let sequence = u32::from(sequence);
        let dropped = u32::from(self.dropped);
        let last = u32::from(self.remaining == 0) << 14;
        Some([
            words[0] | ((sequence & 0xfff) << 4),
            words[1] | ((sequence >> 12) << 4) | ((dropped & 0xff) << 8),
            words[2] | 0x8000 | last | ((dropped >> 8) << 4),
        ])
    }
}
