//! A temporary, nonmodal report of signaling decoded by the radio backend.
use super::{color, home_slot_rows, text, Row, Slot, Text};
use core::fmt::Write;
use uv98_signaling::radio_name::RadioName;

// Between the slot's title divider and the first frequency digit. Neither
// the direct-to-LCD digit path nor the independently painted outline crosses it.
pub const fn home_caller_rows(slot: Slot) -> (u16, u16) {
    let top = home_slot_rows(slot).0;
    (top + 26, top + super::HOME_FREQUENCY_Y)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DtmfReception {
    slot: Slot,
    symbols: [u8; 16],
    len: u8,
}

impl DtmfReception {
    pub fn new(slot: Slot, value: &str) -> Option<Self> {
        let bytes = value.as_bytes();
        if bytes.is_empty()
            || bytes.len() > 16
            || !bytes.iter().all(|c| b"0123456789ABCD*#".contains(c))
        {
            return None;
        }
        let mut symbols = [0; 16];
        symbols[..bytes.len()].copy_from_slice(bytes);
        Some(Self {
            slot,
            symbols,
            len: bytes.len() as u8,
        })
    }

    fn text(&self) -> &str {
        core::str::from_utf8(&self.symbols[..usize::from(self.len)]).unwrap_or("")
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NameReception {
    slot: Slot,
    name: RadioName,
}

impl NameReception {
    pub const fn new(slot: Slot, name: RadioName) -> Self {
        Self { slot, name }
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum Reception<'a> {
    Dtmf(&'a DtmfReception),
    Name(&'a NameReception),
}

impl Reception<'_> {
    pub(super) fn slot(self) -> Slot {
        match self {
            Self::Dtmf(r) => r.slot,
            Self::Name(r) => r.slot,
        }
    }

    fn caption_value(&self) -> (&'static str, &str) {
        match self {
            Reception::Dtmf(dtmf) => (
                match dtmf.slot {
                    Slot::A => "DTMF A",
                    Slot::B => "DTMF B",
                },
                dtmf.text(),
            ),
            Reception::Name(name) => (
                match name.slot {
                    Slot::A => "\x1f170 A",
                    Slot::B => "\x1f170 B",
                },
                name.name.as_str(),
            ),
        }
    }
}

pub(super) fn paint_home(row: u16, out: &mut Row<'_>, top: u16, report: Reception) {
    let (label, value) = report.caption_value();
    // 16 printable RX bytes (or 16 DTMF symbols) fit on one line even at 2x.
    // Keep the value separate: a translated caption must never shrink the ID.
    out[12..14].fill(color::ACCENT);
    out[14..228].fill(color::PANEL);
    let (y, scale, value, ink) = if row < top + 7 {
        (top, 1, label, color::ACCENT)
    } else if value.len() <= 11 {
        (top + 7, 3, value, color::RX_OUTLINE)
    } else {
        (top + 10, 2, value, color::RX_OUTLINE)
    };
    text(row, out, 18, y, scale, value, ink);
}

pub(super) fn paint_compact(row: u16, out: &mut Row<'_>, report: Reception) {
    let y = 34;
    if !(y..y + 7).contains(&row) {
        return;
    }
    let (label, value) = report.caption_value();
    let mut line = Text::new();
    let _ = write!(line, "{label}: {value}");
    text(row, out, 12, y, 1, line.as_str(), color::TEXT);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_bounded_real_dtmf_symbols_can_reach_the_overlay() {
        assert_eq!(
            DtmfReception::new(Slot::B, "0011ABCD*#").unwrap().text(),
            "0011ABCD*#"
        );
        for invalid in ["", "12345678901234567", "CALL", "Привет", "12\x1f"] {
            assert!(DtmfReception::new(Slot::A, invalid).is_none());
        }
    }
}
