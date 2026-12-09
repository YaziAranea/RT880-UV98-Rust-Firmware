//! Opt-in listen-only comparison on primary BK4819. These AF choices do not
//! establish sideband rejection, carrier recovery, or synchronous demodulation.
use super::{Audio, Error, Fault, Io, Modulation, Runtime, Signal, State, Target};
use uv98_keys::Key;

const RELEASE_STABLE_MS: u32 = 16;

const REG_AF: u8 = 0x47;
const REG_VOLUME: u8 = 0x48;
const REG_IF: u8 = 0x3d;
pub(super) const REG_AFC: u8 = 0x73;
const AF_MASK: u16 = 0x0f00;
pub(super) const AFC_DISABLE: u16 = 1 << 4;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Mode {
    Af4,
    Af5,
}

impl Mode {
    pub const fn code(self) -> u32 {
        match self {
            Self::Af4 => 4,
            Self::Af5 => 5,
        }
    }

    pub const fn af_word(self) -> u16 {
        0x6040 | (self.code() as u16) << 8
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Action {
    Keep,
    Start(Mode),
    Stop,
    Blocked,
}

/// A short/held digit request cannot override failed ownership, a held PTT,
/// an unfinished tune or a concurrent RF client. Caller supplies fresh input.
#[derive(Clone, Copy)]
pub struct Controls {
    pub on_lab_page: bool,
    pub owned: bool,
    pub rf_ready: bool,
    pub input_released: bool,
    pub key: Option<Key>,
}

impl Controls {
    pub fn action(self, active: Option<Mode>) -> Action {
        let request = match self.key {
            Some(Key::Digit4) => Some(Mode::Af4),
            Some(Key::Digit5) => Some(Mode::Af5),
            _ => None,
        };
        if !self.on_lab_page || !self.owned || !self.input_released {
            if active.is_some() {
                return Action::Stop;
            }
            return if self.on_lab_page && request.is_some() {
                Action::Blocked
            } else {
                Action::Keep
            };
        }
        if matches!(self.key, Some(Key::Digit0 | Key::Exit)) && active.is_some() {
            return Action::Stop;
        }
        match request {
            Some(mode) if Some(mode) == active => Action::Keep,
            Some(mode) if self.rf_ready => Action::Start(mode),
            Some(_) if active.is_none() => Action::Blocked,
            _ => Action::Keep,
        }
    }
}

/// Keep all RF/audio transmit owners out while on the lab page, during
/// restore, and through a genuinely released sample on ordinary Home RX.
#[derive(Default)]
pub(super) struct TxInterlock {
    blocked: bool,
    release_since: Option<u32>,
}

impl TxInterlock {
    fn inhibit(&mut self) {
        self.blocked = true;
        self.release_since = None;
    }

    fn service(&mut self, now: u32, lab_owned: bool, normal_rx: bool, released: bool) -> bool {
        if lab_owned {
            self.inhibit();
        } else if self.blocked {
            if !normal_rx || !released {
                self.release_since = None;
            } else {
                let elapsed = now.wrapping_sub(*self.release_since.get_or_insert(now));
                if (RELEASE_STABLE_MS..0x8000_0000).contains(&elapsed) {
                    *self = Self::default();
                }
            }
        }
        self.blocked
    }
}

#[derive(Clone, Copy)]
pub(super) struct Lab {
    mode: Mode,
    pub(super) frequency_10hz: u32,
    baseline: Baseline,
}

#[derive(Clone, Copy)]
struct Baseline {
    af: u16,
    volume: u16,
    if_word: u16,
    afc: u16,
}

pub(super) fn readback_mask(reg: u8) -> u16 {
    match reg {
        REG_AF => AF_MASK,
        REG_VOLUME => 0x0fff,
        REG_AFC => AFC_DISABLE,
        REG_IF => 0xffff,
        _ => 0,
    }
}

impl Lab {
    /// Leave output gated off. Reset all independently restorable words even
    /// if the first transport or readback failed. AF mute is done by cleanup.
    pub(super) fn restore_muted<I: Io>(self, io: &mut I) -> bool {
        let mut ok = true;
        for (reg, word) in [
            (REG_IF, self.baseline.if_word),
            (REG_AFC, self.baseline.afc),
            (REG_VOLUME, self.baseline.volume),
        ] {
            let write_ok = io.write(reg, word).is_ok();
            let read_ok = io
                .read(reg)
                .is_ok_and(|actual| (actual ^ word) & readback_mask(reg) == 0);
            ok &= write_ok && read_ok;
        }
        ok
    }
}

impl<I: Io> Runtime<I> {
    pub fn inhibit_bk_dsb_tx(&mut self) {
        self.bk_dsb_tx.inhibit();
    }

    pub fn bk_dsb_tx_blocked(&self) -> bool {
        self.bk_dsb_tx.blocked
    }

    /// Caller admits release only for physical idle on Home with the selected
    /// profile; Runtime also requires its ordinary plan to be ready.
    pub fn service_bk_dsb_tx(
        &mut self,
        now: u32,
        lab_page: bool,
        ordinary_home_rx: bool,
        clean_release: bool,
    ) -> bool {
        self.bk_dsb_tx.service(
            now,
            lab_page || self.bk_dsb_lab.is_some(),
            ordinary_home_rx && self.state == State::Receiving && self.target == Target::Receive,
            clean_release,
        )
    }

    pub fn bk_dsb_mode(&self) -> Option<Mode> {
        self.bk_dsb_lab.map(|active| active.mode)
    }

    /// Quiesce first and set the experimental IF before the normal
    /// calibrated RX plan tunes this same frequency. The foreground restarts
    /// normal receive after this returns, through the single RX executor.
    #[inline(never)]
    pub fn start_bk_dsb(&mut self, mode: Mode, frequency_10hz: u32) -> Result<(), Fault<I::Error>> {
        if !self.bk_dsb_tx_blocked()
            || self.state != State::Receiving
            || self.target != Target::Receive
        {
            return Err(self.reject(Error::State));
        }
        if self.bk_dsb_mode() == Some(mode) {
            return Ok(());
        }
        let baseline = if let Some(lab) = self.bk_dsb_lab {
            lab.baseline
        } else {
            Baseline {
                af: self.read(REG_AF)?,
                volume: self.read(REG_VOLUME)?,
                if_word: self.read(REG_IF)?,
                afc: self.read(REG_AFC)?,
            }
        };
        self.stop()?;
        self.bk_dsb_lab = Some(Lab {
            mode,
            frequency_10hz,
            baseline,
        });
        if mode == Mode::Af5 {
            self.write(REG_IF, 0)?;
        }
        Ok(())
    }

    /// Restore exact baseline register selection with the external gate
    /// muted, then let the normal RX owner retune and handle its own squelch.
    #[inline(never)]
    pub fn stop_bk_dsb(&mut self) -> Result<(), Fault<I::Error>> {
        let Some(lab) = self.bk_dsb_lab else {
            return Ok(());
        };
        self.stop()?;
        self.write(REG_AF, lab.baseline.af)?;
        if (self.read(REG_AF)? ^ lab.baseline.af) & AF_MASK != 0 {
            return Err(self.fail(Error::State));
        }
        Ok(())
    }

    /// Explicit squelch-open listen through the existing audio owner.
    pub fn observe_bk_dsb(&mut self, audio: Audio) -> Result<Signal, Fault<I::Error>> {
        if self.bk_dsb_lab.is_none() || self.target != Target::Receive {
            return Err(self.reject(Error::State));
        }
        let status = self.receive_status(false, false)?.0;
        self.signal_at(
            Audio {
                modulation: Modulation::Fm,
                monitor: true,
                tone_required: false,
                ..audio
            },
            None,
            status,
        )
    }
}
