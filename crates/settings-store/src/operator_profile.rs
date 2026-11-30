//! Portable V1 snapshot of operator settings, bound to the stock calibration
//! SHA-256 already verified at boot. Never contains a calibration or NOR dump.

use crate::{journal::crc32, Settings};

pub const MAGIC: [u8; 12] = *b"UV98OPSETv1\0";
pub const FIRST_FRAME: u32 = 0x190;
pub const FRAMES: usize = 13;
pub const UNAVAILABLE_FRAME: u32 = FIRST_FRAME + FRAMES as u32;
pub const WORDS: usize = FRAMES * 3;
pub const BYTES: usize = WORDS * size_of::<u32>();

pub fn encode(
    magic: [u32; 3],
    calibration: [u8; 32],
    settings: &Settings,
    positions: [u32; 2],
    menu: &crate::MenuBytes,
) -> [u32; WORDS] {
    let mut words = [0; WORDS];
    words[..3].copy_from_slice(&magic);
    for (dst, bytes) in words[3..11].iter_mut().zip(calibration.as_chunks::<4>().0) {
        *dst = u32::from_le_bytes(*bytes);
    }
    for (dst, bytes) in words[11..15]
        .iter_mut()
        .zip(settings.name.as_chunks::<4>().0)
    {
        *dst = u32::from_le_bytes(*bytes);
    }
    let voice = settings
        .voice_shortcut
        .map_or(11, |digit| digit.unwrap_or(10));
    words[15] = u32::from(settings.roger_enabled)
        | (u32::from(settings.microphone_gain.unwrap_or(16)) << 1)
        | (u32::from(voice) << 6);
    words[16..18].copy_from_slice(&positions);
    for (dst, bytes) in words[18..38].iter_mut().zip(menu.as_chunks::<4>().0) {
        *dst = u32::from_le_bytes(*bytes);
    }
    words[38] = crc32(&words[..38]);
    words
}

#[cfg(any(test, feature = "simulation"))]
pub fn decode(bytes: &[u8]) -> Option<([u8; 32], Settings)> {
    let record: &[u8; BYTES] = bytes.try_into().ok()?;
    let chunks = record.as_chunks::<4>().0;
    let words: [u32; WORDS] = core::array::from_fn(|index| u32::from_le_bytes(chunks[index]));
    let flags = words[15];
    let calibration: [u8; 32] = record[12..44].try_into().ok()?;
    if record[..12] != MAGIC || words[38] != crc32(&words[..38]) || calibration == [0; 32] {
        return None;
    }
    let voice_shortcut = match flags >> 6 {
        digit @ 0..=9 => Some(Some(digit as u8)),
        10 => Some(None),
        11 => None,
        _ => return None,
    };
    Some((
        calibration,
        Settings {
            name: record[44..60].try_into().ok()?,
            roger_enabled: flags & 1 != 0,
            microphone_gain: Some(((flags >> 1) & 31) as u8),
            positions: Some([words[16], words[17]]),
            voice_shortcut,
            menu: Some(record[72..152].try_into().ok()?),
        },
    ))
}
