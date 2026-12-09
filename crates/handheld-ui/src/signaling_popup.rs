//! A temporary, nonmodal report of signaling decoded by the radio backend.
use super::{color, text, Row, Slot, Text};
use core::fmt::Write;
use uv98_signaling::radio_name::RadioName;

pub(super) const ROWS: (u16, u16) = (17, 27);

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
pub(super) enum Reception {
    Dtmf(DtmfReception),
    Name(NameReception),
}

pub(super) fn paint(row: u16, out: &mut Row<'_>, y: u16, report: Reception) {
    if !(y..y + 7).contains(&row) {
        return;
    }
    let (label, value) = match &report {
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
    };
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
