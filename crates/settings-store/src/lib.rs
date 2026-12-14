#![no_std]
#![cfg_attr(
    not(all(feature = "hardware", target_arch = "arm")),
    forbid(unsafe_code)
)]
//! Two-page journal for explicitly saved station name, Roger setting,
//! microphone gain, opaque A/B position words and voice-call shortcut.
//! It uses reserved internal flash. External NOR is outside its address space.
//! A public firmware template contains an erased journal. A personal image can
//! include an operator profile as the first journal record.

#[cfg(all(feature = "hardware", target_arch = "arm"))]
pub mod hardware;
#[cfg(any(
    test,
    feature = "simulation",
    all(feature = "hardware", target_arch = "arm")
))]
pub mod journal;
#[cfg(any(
    test,
    feature = "simulation",
    all(feature = "hardware", target_arch = "arm")
))]
pub mod operator_profile;

/// Four versioned journal rows, each holding twenty bytes of committed menu data.
pub type MenuBytes = [u8; 80];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Settings {
    /// Exactly the stock name field width. The caller selects encoding/padding.
    pub name: [u8; 16],
    pub roger_enabled: bool,
    /// None preserves a legacy record's factory microphone setting.
    pub microphone_gain: Option<u8>,
    /// Optional opaque per-slot firmware positions, stored in an adjacent
    /// extension so the legacy 32-byte primary record stays byte-compatible.
    pub positions: Option<[u32; 2]>,
    /// None inherits the image's binding; Some(None) explicitly disables it.
    pub voice_shortcut: Option<Option<u8>>,
    pub menu: Option<MenuBytes>,
}

impl Settings {
    /// Share the derived comparison between the foreground and the journal
    /// instead of inlining two copies into the flash-constrained image.
    #[cfg_attr(target_arch = "arm", inline(never))]
    pub fn same_settings(&self, other: &Self) -> bool {
        self == other
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    Layout,
    Clock,
    Protection,
    Controller,
    Operation,
    Verify,
    Conflict,
    InvalidSettings,
}
