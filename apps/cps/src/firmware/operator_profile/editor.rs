//! Edit three V1 menu ranges and the optional voice override. Preserve opaque menu bytes and the radio binding.
use super::*;
use uv98_handheld_ui_state::controller::{
    LightMode, ShortcutAction, SpectrumCapture, SpectrumModulation,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProfileEdits {
    /// None inherits the BIN, Some(None) explicitly disables the override.
    pub voice: Option<Option<u8>>,
    pub bindings: [ShortcutAction; 10],
    pub display_light: LightMode,
    pub key_light: LightMode,
    pub span: u8,
    pub step: u8,
    pub trigger: u8,
    pub capture: SpectrumCapture,
    pub modulation: SpectrumModulation,
}

impl ProfileEdits {
    pub fn has_tone_keys(&self) -> bool {
        self.bindings.iter().any(|action| {
            matches!(
                action,
                ShortcutAction::RxToneSearch | ShortcutAction::TxTone
            )
        })
    }

    pub fn has_squelch_key(&self) -> bool {
        self.bindings.contains(&ShortcutAction::Squelch)
    }

    pub fn voice_key(&self, image_key: Option<u8>) -> Option<u8> {
        self.voice.unwrap_or(image_key)
    }
}

impl OperatorProfile {
    pub fn edits(&self) -> Result<ProfileEdits, LocalizedText> {
        let mut controller = Controller::new(&[0; 128], DEFAULT_FREQUENCY_10HZ);
        controller
            .restore_menu_preferences(&self.settings.menu.ok_or_else(invalid)?)
            .ok_or_else(invalid)?;
        let v = controller.view_ref();
        Ok(ProfileEdits {
            voice: self.settings.voice_shortcut,
            bindings: v.bindings,
            display_light: v.display_light,
            key_light: v.key_light,
            span: v.spectrum_span_index,
            step: v.spectrum_step_index,
            trigger: v.spectrum_trigger,
            capture: v.spectrum_capture,
            modulation: v.spectrum_modulation,
        })
    }

    pub fn edited(&self, edits: ProfileEdits) -> Result<Self, LocalizedText> {
        // V1 layout from handheld-ui-state/controller/preferences.rs.
        // The order in SHORTCUT_ACTIONS differs from the stable wire IDs.
        let mut menu = self.settings.menu.ok_or_else(invalid)?;
        menu[12] = edits.display_light as u8;
        menu[13] = edits.key_light as u8;
        menu[21..31].copy_from_slice(&edits.bindings.map(|action| action as u8));
        menu[35..40].copy_from_slice(&[
            edits.span,
            edits.step,
            edits.trigger,
            edits.capture as u8,
            edits.modulation as u8,
        ]);
        let marker = MAGIC.as_chunks::<4>().0;
        let settings = Settings {
            voice_shortcut: edits.voice,
            ..self.settings
        };
        let words = format::encode(
            core::array::from_fn(|i| u32::from_le_bytes(marker[i])),
            self.calibration,
            &settings,
            self.settings.positions.ok_or_else(invalid)?,
            &menu,
        );
        let mut bytes = [0; BYTES];
        for (dst, word) in bytes.as_chunks_mut::<4>().0.iter_mut().zip(words) {
            *dst = word.to_le_bytes();
        }
        let updated = Self::parse(bytes)?;
        if updated.edits()? != edits {
            return Err(invalid());
        }
        Ok(updated)
    }
}
