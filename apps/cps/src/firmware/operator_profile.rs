//! Passive capture and deterministic installation in a new personal BIN.

use super::*;
use std::sync::atomic::AtomicBool;
#[cfg(windows)]
use std::{sync::atomic::Ordering, time::Instant};
use uv98_handheld_ui_state::controller::{
    valid_saved_positions, Controller, DEFAULT_FREQUENCY_10HZ,
};
#[cfg(any(test, windows))]
use uv98_settings_store::operator_profile::{FIRST_FRAME, UNAVAILABLE_FRAME};
use uv98_settings_store::{
    journal::{self, Page, Storage, PAGE_SIZE, WORDS},
    operator_profile::{self as format, BYTES, MAGIC},
    Error, Settings,
};

const JOURNAL_START: usize = (0x0803_f000 - APPLICATION_BASE) as usize;
const JOURNAL_BYTES: usize = 2 * PAGE_SIZE;
pub(super) const FILE_NAME: &str = "operator.uv98profile";

// Target capability, separate from the unchanged V1 wire magic. An old V1
// controller rejects the entire preferences menu on an unknown binding ID.
const SQL_KEY_CAPABILITY: &[u8; 16] = b"UV98SQLKEY20V1\0\0";

pub(super) fn has_squelch_shortcut_marker(bytes: &[u8]) -> bool {
    let Ok(digest) = profile::digest_offset(bytes) else {
        return false;
    };
    let Some(app) = bytes.get(profile::VECTOR_PREFIX_BYTES..JOURNAL_START) else {
        return false;
    };
    let mut offsets = app
        .windows(SQL_KEY_CAPABILITY.len())
        .enumerate()
        .filter_map(|(at, window)| {
            (window == SQL_KEY_CAPABILITY).then_some(at + profile::VECTOR_PREFIX_BYTES)
        });
    offsets.next().is_some_and(|at| {
        offsets.next().is_none()
            && (at + SQL_KEY_CAPABILITY.len() <= digest - profile::MAGIC.len() || at >= digest + 32)
    })
}

pub(crate) fn squelch_target_error() -> LocalizedText {
    msg!(
        "Выбранный BIN не поддерживает назначение «Шумоподавитель». Снимите это назначение в копии профиля или выберите совместимый BIN.",
        "The selected BIN does not support the Squelch shortcut. Remove that assignment in a copy of the profile or select a compatible BIN.",
        "Die gewählte BIN unterstützt den Rauschsperren-Kurzbefehl nicht. Die Belegung in einer Profilkopie entfernen oder eine kompatible BIN wählen."
    )
}

pub struct OperatorProfile {
    bytes: [u8; BYTES],
    calibration: [u8; 32],
    settings: Settings,
}

fn invalid() -> LocalizedText {
    msg!(
        "Профиль настроек повреждён или его версия не поддерживается.",
        "The operator profile is corrupt or uses an unsupported version.",
        "Das Bedienprofil ist beschädigt oder verwendet eine nicht unterstützte Version."
    )
}

fn binding_error() -> LocalizedText {
    msg!(
        "Калибровки профиля и проверенного снимка вашей рации различаются.",
        "The profile and the verified radio backup have different calibration data.",
        "Das Profil und die geprüfte Funksicherung haben unterschiedliche Kalibrierdaten."
    )
}

mod editor;
pub use editor::ProfileEdits;

impl OperatorProfile {
    pub fn save_new(&self, path: &Path) -> Result<(), LocalizedText> {
        let mut file = new_file(path)?;
        if let Err(error) = durable(&mut file, self.bytes()) {
            drop(file);
            let _ = fs::remove_file(path);
            return Err(error);
        }
        Ok(())
    }

    fn parse(bytes: [u8; BYTES]) -> Result<Self, LocalizedText> {
        let (calibration, settings) = format::decode(&bytes).ok_or_else(invalid)?;
        let name = settings.name;
        if (name != [0xff; 16]
            && uv98_signaling::radio_name::RadioName::from_payload(name)
                .is_none_or(|value| value.payload() != name))
            || !settings.positions.is_some_and(valid_saved_positions)
            || settings.menu.is_none_or(|menu| {
                Controller::new(&[0; 128], DEFAULT_FREQUENCY_10HZ)
                    .restore_menu_preferences(&menu)
                    .is_none()
            })
        {
            return Err(invalid());
        }
        Ok(Self {
            bytes,
            calibration,
            settings,
        })
    }

    pub fn read(path: &Path) -> Result<Self, LocalizedText> {
        Self::parse(
            bounded_read(path, BYTES)?
                .try_into()
                .map_err(|_| invalid())?,
        )
    }

    pub(super) fn bytes(&self) -> &[u8; BYTES] {
        &self.bytes
    }

    pub(super) fn restore(
        &self,
        bytes: &mut [u8],
        calibration: &[u8],
    ) -> Result<(), LocalizedText> {
        require_supported(bytes)?;
        require_blank_journal(bytes)?;
        self.check_shortcut_support(bytes)?;
        bytes[JOURNAL_START..].copy_from_slice(&self.journal(calibration)?);
        Ok(())
    }

    fn check_shortcut_support(&self, bytes: &[u8]) -> Result<(), LocalizedText> {
        let edits = self.edits()?;
        if edits.has_squelch_key() && !has_squelch_shortcut_marker(bytes) {
            return Err(squelch_target_error());
        }
        // R60-96 also exports V1 but rejects the entire menu on action IDs 18/19.
        // Match the embedded banner of the three released builds, never the filename.
        const OLD_BANNER: &[u8] = b"UV98 RUST\x1f04C R60-96";
        if edits.has_tone_keys() && bytes.windows(OLD_BANNER.len()).any(|w| w == OLD_BANNER) {
            return Err(msg!(
                "R60-96 не принимает меню с клавишами поиска и выбора тона. Измените назначения или выберите R64.",
                "R60-96 rejects menus with tone shortcuts. Reassign those keys or select R64.",
                "R60-96 verwirft Menüs mit Ton-Kurzbefehlen. Tasten neu zuweisen oder R64 wählen."
            ));
        }
        Ok(())
    }

    pub(super) fn remove_verified_journal(
        &self,
        bytes: &mut [u8],
        calibration: &[u8],
    ) -> Result<(), LocalizedText> {
        require_supported(bytes)?;
        self.check_shortcut_support(bytes)?;
        let journal = self.journal(calibration)?;
        if bytes[JOURNAL_START..] != journal {
            return Err(invalid());
        }
        bytes[JOURNAL_START..].fill(0xff);
        Ok(())
    }

    fn journal(&self, calibration: &[u8]) -> Result<[u8; JOURNAL_BYTES], LocalizedText> {
        if calibration != self.calibration {
            return Err(binding_error());
        }
        let mut journal = Journal([0xff; JOURNAL_BYTES]);
        journal::save(&mut journal, self.settings).map_err(|_| invalid())?;
        if journal::load(&mut journal) != Ok(Some(self.settings)) {
            return Err(invalid());
        }
        Ok(journal.0)
    }
}

pub(super) fn require_supported(bytes: &[u8]) -> Result<(), LocalizedText> {
    let mut markers = bytes
        .windows(MAGIC.len())
        .enumerate()
        .filter_map(|(offset, part)| (part == MAGIC).then_some(offset));
    let calibration_offset = profile::digest_offset(bytes)?;
    let reset = (u32::from_le_bytes(bytes[4..8].try_into().unwrap()) & !1)
        .saturating_sub(APPLICATION_BASE) as usize;
    // A Thumb instruction can occupy two halfwords. Keep the entire possible
    // Reset instruction outside the mutable journal tail.
    if reset + 4 > JOURNAL_START
        || calibration_offset + 32 > JOURNAL_START
        || markers.next().is_none_or(|start| {
            let end = start + MAGIC.len();
            start < profile::VECTOR_PREFIX_BYTES
                || end > JOURNAL_START
                || (start < reset + 2 && reset < end)
                || (start < calibration_offset + 32
                    && calibration_offset - profile::MAGIC.len() < end)
        })
        || markers.next().is_some()
    {
        return Err(msg!(
            "Выберите BIN с поддержкой переноса настроек V1.",
            "Select a BIN that supports V1 operator profiles.",
            "Wählen Sie eine BIN mit Unterstützung für Bedienprofile V1."
        ));
    }
    Ok(())
}

pub(super) fn require_blank_journal(bytes: &[u8]) -> Result<(), LocalizedText> {
    if bytes[..JOURNAL_START]
        .windows(MAGIC.len())
        .any(|part| part == MAGIC)
        && bytes[JOURNAL_START..].iter().any(|&byte| byte != 0xff)
    {
        return Err(msg!(
            "В BIN уже есть журнал настроек. Откройте персональный комплект вместе с его каталогом.",
            "The BIN already contains a settings journal. Open it with the catalog from its personal package.",
            "Die BIN enthält bereits ein Einstellungsjournal. Öffnen Sie sie mit dem Katalog des persönlichen Pakets."
        ));
    }
    Ok(())
}

/// Only the reserved internal Flash journal is represented. The existing
/// commit format is generated by the same storage writer the radio uses.
struct Journal([u8; JOURNAL_BYTES]);

impl Storage for Journal {
    fn read(&mut self, page: Page, slot: usize) -> Result<[u32; WORDS], Error> {
        let chunks = self.row(page, slot)?.as_chunks::<4>().0;
        Ok(core::array::from_fn(|index| {
            u32::from_le_bytes(chunks[index])
        }))
    }

    fn erase(&mut self, _page: Page) -> Result<(), Error> {
        Err(Error::Layout)
    }

    fn program(&mut self, page: Page, slot: usize, word: usize, value: u32) -> Result<(), Error> {
        let destination = self
            .row(page, slot)?
            .as_chunks_mut::<4>()
            .0
            .get_mut(word)
            .ok_or(Error::Layout)?;
        if *destination != [0xff; 4] {
            return Err(Error::Conflict);
        }
        *destination = value.to_le_bytes();
        Ok(())
    }
}

impl Journal {
    fn row(&mut self, page: Page, slot: usize) -> Result<&mut [u8; WORDS * 4], Error> {
        let offset = usize::from(page == Page::Second) * PAGE_SIZE;
        self.0[offset..offset + PAGE_SIZE]
            .as_chunks_mut::<{ WORDS * 4 }>()
            .0
            .get_mut(slot)
            .ok_or(Error::Layout)
    }
}

#[cfg(any(test, windows))]
struct Capture {
    bytes: [u8; BYTES],
    line: [u8; 47],
    len: usize,
    next: usize,
}

#[cfg(any(test, windows))]
impl Capture {
    fn new() -> Self {
        Self {
            bytes: [0; BYTES],
            line: [0; 47],
            len: 0,
            next: 0,
        }
    }

    fn push(&mut self, byte: u8) -> Option<Result<OperatorProfile, LocalizedText>> {
        if let Some(destination) = self.line.get_mut(self.len) {
            *destination = byte;
        }
        self.len = (self.len + 1).min(self.line.len() + 1);
        if byte != b'\n' {
            return None;
        }
        let length = std::mem::take(&mut self.len);
        let frame = (length == self.line.len())
            .then(|| parse_frame(&self.line))
            .flatten();
        let Some((code, payload)) = frame else {
            self.next = 0;
            return None;
        };
        if code == UNAVAILABLE_FRAME && payload == [0; 12] {
            self.next = 0;
            return Some(Err(msg!(
                "Рация не смогла прочитать пригодный журнал настроек. Профиль не сохранён.",
                "The radio could not read a usable settings journal. No profile was saved.",
                "Das Funkgerät konnte kein gültiges Einstellungsjournal lesen. Es wurde kein Profil gespeichert."
            )));
        }
        if code == FIRST_FRAME {
            self.next = 0;
        }
        if code != FIRST_FRAME + self.next as u32 {
            self.next = 0;
            return None;
        }
        let offset = self.next * payload.len();
        self.bytes[offset..offset + payload.len()].copy_from_slice(&payload);
        self.next += 1;
        if self.next * payload.len() != self.bytes.len() {
            return None;
        }
        self.next = 0;
        Some(OperatorProfile::parse(self.bytes))
    }
}

#[cfg(any(test, windows))]
fn parse_frame(line: &[u8; 47]) -> Option<(u32, [u8; 12])> {
    if &line[..7] != b"UV98D1 "
        || line[15] != b' '
        || line[24] != b' '
        || line[33] != b' '
        || line[42] != b'*'
        || &line[45..] != b"\r\n"
    {
        return None;
    }
    let hex = |part: &[u8]| {
        if !part
            .iter()
            .all(|&byte| matches!(byte, b'0'..=b'9' | b'A'..=b'F'))
        {
            return None;
        }
        u32::from_str_radix(std::str::from_utf8(part).ok()?, 16).ok()
    };
    let sum = line[..42].iter().copied().fold(0u8, u8::wrapping_add);
    if hex(&line[43..45])? != u32::from(sum) {
        return None;
    }
    let code = hex(&line[7..15])?;
    let mut payload = [0; 12];
    for (destination, offset) in payload.as_chunks_mut::<4>().0.iter_mut().zip([16, 25, 34]) {
        *destination = hex(&line[offset..offset + 8])?.to_le_bytes();
    }
    Some((code, payload))
}

/// Returns false on cancellation. The serial handle closes before the file is
/// created or any result is returned to the UI.
pub fn capture(port: &str, path: &Path, cancel: &AtomicBool) -> Result<bool, LocalizedText> {
    #[cfg(windows)]
    {
        if cancel.load(Ordering::Relaxed) {
            return Ok(false);
        }
        let mut port = crate::firmware_windows::WindowsPort::listen(port)
            .map_err(|error| TransferError::transport(None, error).notice)?;
        let deadline = Instant::now() + Duration::from_secs(45);
        let mut decoder = Capture::new();
        let mut buffer = [0; 256];
        let result = 'read: loop {
            if cancel.load(Ordering::Relaxed) {
                break Ok(None);
            }
            if Instant::now() >= deadline {
                break Err(msg!(
                    "За 45 с не получен полный профиль. Проверьте порт, кабель и поддержку экспорта в прошивке.",
                    "No complete profile arrived in 45 s. Check the port, cable and firmware export support.",
                    "In 45 s kam kein vollständiges Profil an. Prüfen Sie Port, Kabel und Export-Unterstützung der Firmware."
                ));
            }
            let read = match port.read_chunk(&mut buffer) {
                Ok(read) => read,
                Err(error) => break Err(TransferError::transport(None, error).notice),
            };
            for &byte in &buffer[..read] {
                if let Some(result) = decoder.push(byte) {
                    break 'read result.map(Some);
                }
            }
        };
        let closed = Transport::close(&mut port)
            .map_err(|error| TransferError::transport(None, error).notice);
        let record = result?;
        closed?;
        let Some(record) = record.filter(|_| !cancel.load(Ordering::Relaxed)) else {
            return Ok(false);
        };
        record.save_new(path)?;
        Ok(true)
    }
    #[cfg(not(windows))]
    {
        let _ = (port, path, cancel);
        Err(msg!(
            "Чтение профиля по COM доступно в Windows.",
            "Serial profile capture is available on Windows.",
            "Die serielle Profilerfassung ist unter Windows verfügbar."
        ))
    }
}

#[cfg(test)]
pub(super) mod tests;

#[cfg(test)]
pub(crate) fn sample_profile() -> OperatorProfile {
    OperatorProfile::parse(tests::record([9; 32], None)).unwrap()
}
