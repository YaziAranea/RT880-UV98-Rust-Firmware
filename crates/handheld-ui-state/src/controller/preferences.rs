use super::*;
use uv98_settings_store::MenuBytes;

// V1 payload in the journal. Every index is part of the on-flash format.
// Keep volatile RF ownership, RX history and unconfirmed editor buffers out.
const MDC: usize = 0;
const TUNING: usize = 6;
const DISPLAY: usize = 12;
const KEYPAD: usize = 13;
const TIMEOUT: usize = 14;
const BAUD: usize = 15;
const FLAGS: usize = 16;
const RF: usize = 17;
const SIDE: usize = 19;
const DIGITS: usize = 21;
const AUX: usize = 31;
const SPECTRUM: usize = 35;
const DTMF: usize = 40;
const LENGTHS: usize = 76;
const ACTIVE_MEMORY: usize = 79;

const AUX_KEYS: [Option<Key>; 4] = [None, Some(Key::Aux16), Some(Key::Aux17), Some(Key::Aux18)];
const CAPTURE: [SpectrumCapture; 3] = [
    SpectrumCapture::Audio,
    SpectrumCapture::Sweep,
    SpectrumCapture::Interleaved,
];
const MODULATION: [SpectrumModulation; 3] = [
    SpectrumModulation::Auto,
    SpectrumModulation::Am,
    SpectrumModulation::Fm,
];

impl Controller {
    /// Capture committed values, including the slot hidden behind a temporary CB session.
    pub fn menu_preferences(&self, rf: [u8; 2]) -> MenuBytes {
        let v = &self.view;
        let mut out = [0; 80];
        for (i, slot) in [Slot::A, Slot::B].into_iter().enumerate() {
            let m = v.mdc[i];
            let at = MDC + 3 * i;
            out[at] = m.mode;
            out[at + 1..at + 3].copy_from_slice(&m.id.unwrap_or(0).to_le_bytes());
            let context = if slot == Slot::A {
                self.cb_before
            } else {
                None
            }
            .unwrap_or_else(|| self.context(slot));
            let at = TUNING + 3 * i;
            // Fine VFO steps and the menu cursor are intentionally never
            // serialized into the existing V1 step field.
            out[at..at + 3].copy_from_slice(&[
                context.step_index,
                context.shift_index,
                context.tx_tone_index,
            ]);
            out[SIDE + i] = v.side_bindings[i] as u8;
        }
        out[DISPLAY] = v.display_light as u8;
        out[KEYPAD] = v.key_light as u8;
        out[TIMEOUT] = v.tx_timeout as u8;
        out[BAUD] = v.gps_baud;
        out[FLAGS] = u8::from(v.gps_enabled) | u8::from(v.dtmf_enabled) << 1;
        out[RF..RF + 2].copy_from_slice(&rf);
        for (byte, action) in out[DIGITS..DIGITS + 10].iter_mut().zip(v.bindings) {
            // Stable discriminants, independent of the menu's display order.
            *byte = action as u8;
        }
        for (i, (key, action)) in [(v.top_key, v.top_action), (v.bottom_key, v.bottom_action)]
            .into_iter()
            .enumerate()
        {
            out[AUX + 2 * i] = AUX_KEYS.iter().position(|&k| k == key).unwrap_or(0) as u8;
            out[AUX + 2 * i + 1] = action;
        }
        out[SPECTRUM..SPECTRUM + 5].copy_from_slice(&[
            v.spectrum_span_index,
            v.spectrum_step_index,
            v.spectrum_trigger,
            v.spectrum_capture as u8,
            v.spectrum_modulation as u8,
        ]);
        out[DTMF..LENGTHS].copy_from_slice(self.dtmf_memories.as_flattened());
        out[LENGTHS..ACTIVE_MEMORY].copy_from_slice(&self.dtmf_memory_lengths);
        out[ACTIVE_MEMORY] = self.active_dtmf_memory;
        out
    }

    /// Validate the whole record before changing either slot or any key assignment.
    pub fn restore_menu_preferences(&mut self, b: &MenuBytes) -> Option<[u8; 2]> {
        let display = *LIGHT_MODES.get(b[DISPLAY] as usize)?;
        let keys = *LIGHT_MODES.get(b[KEYPAD] as usize)?;
        let timeout = *TxTimeout::CHOICES.get(b[TIMEOUT] as usize)?;
        let capture = *CAPTURE.get(b[SPECTRUM + 3] as usize)?;
        let modulation = *MODULATION.get(b[SPECTRUM + 4] as usize)?;
        let top = *AUX_KEYS.get(b[AUX] as usize)?;
        let bottom = *AUX_KEYS.get(b[AUX + 2] as usize)?;
        if b[BAUD] >= 10
            || b[FLAGS] > 3
            || b[AUX + 1] > 3
            || b[AUX + 3] > 3
            || (top.is_none() && b[AUX + 1] != 0)
            || (bottom.is_none() && b[AUX + 3] != 0)
            || (top.is_some() && top == bottom)
            || b[SPECTRUM] as usize >= SPECTRUM_INTERVALS.len()
            || b[SPECTRUM + 1] as usize >= STEP_10HZ.len()
            || !(4..=96).contains(&b[SPECTRUM + 2])
            || b[ACTIVE_MEMORY] >= 3
        {
            return None;
        }
        let mut bindings = DEFAULT_BINDINGS;
        for (dst, &code) in bindings.iter_mut().zip(&b[DIGITS..DIGITS + 10]) {
            // VoiceCall uses the existing optional CPS/journal override.
            *dst = *SHORTCUT_ACTIONS
                .iter()
                .find(|action| **action as u8 == code && code != 17)?;
        }
        let mut mdc = [MdcSettings { mode: 0, id: None }; 2];
        let mut sides = [SideAction::None; 2];
        for i in 0..2 {
            let at = MDC + 3 * i;
            let id = u16::from_le_bytes([b[at + 1], b[at + 2]]);
            let at_tune = TUNING + 3 * i;
            if b[at] > 3
                || (id != 0 && UnitId::new(id).is_none())
                || b[at_tune] as usize >= STEP_10HZ.len()
                || b[at_tune + 1] as usize >= SHIFT_10HZ.len()
                || b[at_tune + 2] as usize >= TX_CTCSS.len()
                || b[RF + i] > 8
            {
                return None;
            }
            mdc[i] = MdcSettings {
                mode: b[at],
                id: (id != 0).then_some(id),
            };
            sides[i] = *SIDE_ACTIONS.get(b[SIDE + i] as usize)?;
        }
        for (i, &len) in b[LENGTHS..ACTIVE_MEMORY].iter().enumerate() {
            let data = b[DTMF + i * DTMF_MEMORY_LENGTH..].get(..len as usize)?;
            if len as usize > DTMF_MEMORY_LENGTH
                || !data
                    .iter()
                    .all(|&c| matches!(c, b'0'..=b'9' | b'A'..=b'D' | b'*' | b'#'))
            {
                return None;
            }
        }
        for (i, slot) in [Slot::A, Slot::B].into_iter().enumerate() {
            let at = TUNING + 3 * i;
            let mut context = self.context(slot);
            context.step_index = b[at];
            context.shift_index = b[at + 1];
            context.tx_tone_index = b[at + 2];
            if slot == Slot::A && self.cb_before.is_some() {
                let saved = self.cb_before.as_mut().unwrap();
                saved.step_index = context.step_index;
                saved.shift_index = context.shift_index;
                saved.tx_tone_index = context.tx_tone_index;
            } else if slot == self.view.active_slot {
                self.view.step_index = context.step_index;
                self.view.shift_index = context.shift_index;
                self.view.tx_tone_index = context.tx_tone_index;
            } else {
                self.contexts[i] = context;
            }
        }
        let v = &mut self.view;
        v.mdc = mdc;
        v.bindings = bindings;
        v.side_bindings = sides;
        v.top_key = top;
        v.top_action = b[AUX + 1];
        v.bottom_key = bottom;
        v.bottom_action = b[AUX + 3];
        v.display_light = display;
        v.key_light = keys;
        v.tx_timeout = timeout;
        v.tx_extended_timeout = None;
        v.gps_baud = b[BAUD];
        v.gps_enabled = b[FLAGS] & 1 != 0;
        v.dtmf_enabled = b[FLAGS] & 2 != 0;
        v.spectrum_span_index = b[SPECTRUM];
        v.spectrum_step_index = b[SPECTRUM + 1];
        v.spectrum_trigger = b[SPECTRUM + 2];
        v.spectrum_capture = capture;
        v.spectrum_modulation = modulation;
        self.dtmf_memories
            .as_flattened_mut()
            .copy_from_slice(&b[DTMF..LENGTHS]);
        self.dtmf_memory_lengths
            .copy_from_slice(&b[LENGTHS..ACTIVE_MEMORY]);
        self.active_dtmf_memory = b[ACTIVE_MEMORY];
        if let Some(page) = self.view.dtmf_memory_page.filter(|page| !page.editing) {
            self.view.dtmf_memory_page = Some(self.dtmf_memory_page(page.slot));
        }
        Some([b[RF], b[RF + 1]])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn committed_preferences_round_trip_in_a_fresh_controller_without_resuming_rf_tools() {
        let bitmap = [0; 128];
        let mut original = Controller::new(&bitmap, DEFAULT_FREQUENCY_10HZ);
        original.view.mdc = [
            MdcSettings {
                mode: 2,
                id: Some(0x1234),
            },
            MdcSettings {
                mode: 3,
                id: Some(0xdeee),
            },
        ];
        original.view.shift_index = 2;
        original.view.tx_tone_index = 19;
        original.view.step_index = 1;
        original.contexts[1].step_index = 5;
        original.contexts[1].tx_tone_index = 37;
        original.view.tx_timeout = TxTimeout::Seconds10;
        original.view.display_light = LightMode::Seconds10;
        original.view.key_light = LightMode::Off;
        original.view.gps_enabled = true;
        original.view.gps_baud = 7;
        original.view.dtmf_enabled = true;
        original.set_side_binding(1, SideAction::Active);
        original.set_binding(0, ShortcutAction::Crossband);
        original.view.spectrum_modulation = SpectrumModulation::Am;
        original.view.spectrum_trigger = 40;
        original.dtmf_memories[2][..4].copy_from_slice(b"*123");
        original.dtmf_memory_lengths[2] = 4;
        original.active_dtmf_memory = 2;
        original.view.dual_watch = true;
        original.view.aprs_auto_armed = true;

        let mut restored = Controller::new(&bitmap, DEFAULT_FREQUENCY_10HZ);
        let bytes = original.menu_preferences([4, 8]);
        assert_eq!(restored.restore_menu_preferences(&bytes), Some([4, 8]));
        assert_eq!(restored.view.mdc, original.view.mdc);
        assert_eq!(restored.view.tx_timeout, TxTimeout::Seconds10);
        assert_eq!(restored.view.key_light, LightMode::Off);
        assert_eq!(restored.view.display_light, LightMode::Seconds10);
        assert_eq!(restored.view.shift_index, 2);
        assert_eq!(restored.view.tx_tone_index, 19);
        assert_eq!(restored.view.step_index, 1);
        assert_eq!(restored.context(Slot::B).tx_tone_index, 37);
        assert_eq!(restored.context(Slot::B).step_index, 5);
        assert_eq!(restored.binding(0), Some(ShortcutAction::Crossband));
        assert_eq!(restored.view.side_bindings[1], SideAction::Active);
        assert_eq!(restored.dtmf_memory(), b"*123");
        assert!(!restored.view.aprs_auto_armed && !restored.view.dual_watch);
        assert_eq!(restored.menu_preferences([4, 8]), bytes);
    }

    #[test]
    fn fine_steps_leave_v1_bytes_and_automatic_scan_grids_unchanged() {
        let bitmap = [0; 128];
        let mut ui = Controller::new(&bitmap, DEFAULT_FREQUENCY_10HZ);
        ui.view.step_index = 2;
        ui.contexts[Slot::B.index()].step_index = 5;
        let legacy = ui.menu_preferences([0, 0]);
        assert_eq!((legacy[TUNING], legacy[TUNING + 3]), (2, 5));
        ui.view.vfo_fine_steps = [Some(FineVfoStep::Hz50), Some(FineVfoStep::Hz100)];
        assert_eq!(ui.menu_preferences([0, 0]), legacy);
        for (active, fine, coarse) in [(Slot::A, VFO_FINE_50, 2), (Slot::B, VFO_FINE_100, 5)] {
            ui.select_slot(active);
            assert_eq!(ui.view.manual_vfo_step_index(), fine);
            let grid = ScanRange::automatic(ui.view.vfo_10hz, ui.view.step_index).unwrap();
            assert_eq!(grid.step_10hz, STEP_10HZ[coarse]);
            assert_eq!(
                ScanRange {
                    step_10hz: ui.view.manual_vfo_step_10hz(),
                    ..grid
                }
                .validate(),
                Err(ScanRangeError::Grid)
            );
            let mut invalid_v1 = legacy;
            invalid_v1[TUNING + 3 * active.index()] = fine;
            assert_eq!(ui.restore_menu_preferences(&invalid_v1), None);
        }

        let mut restored = Controller::new(&bitmap, DEFAULT_FREQUENCY_10HZ);
        assert_eq!(restored.restore_menu_preferences(&legacy), Some([0, 0]));
        assert_eq!(restored.view.manual_vfo_step_index(), 2);
        restored.select_slot(Slot::B);
        assert_eq!(restored.view.manual_vfo_step_index(), 5);
        assert_eq!(restored.menu_preferences([0, 0]), legacy);
    }

    #[test]
    fn drafts_and_bad_saved_values_cannot_change_committed_preferences() {
        let bitmap = [0; 128];
        let mut ui = Controller::new(&bitmap, DEFAULT_FREQUENCY_10HZ);
        let original = ui.menu_preferences([0, 0]);
        ui.view.step_draft = Some(1);
        ui.view.mdc_draft = Some(MdcDraft::Timing(2));
        assert_eq!(ui.menu_preferences([0, 0]), original);
        for code in [17, 21, u8::MAX] {
            let mut bad = original;
            bad[DIGITS + 9] = code;
            assert_eq!(ui.restore_menu_preferences(&bad), None);
            assert_eq!(ui.menu_preferences([0, 0]), original);
        }
        for offset in [
            MDC,
            MDC + 3,
            TUNING,
            TUNING + 2,
            DISPLAY,
            TIMEOUT,
            BAUD,
            RF,
            SIDE,
            DIGITS,
            AUX,
            SPECTRUM,
            LENGTHS,
            ACTIVE_MEMORY,
        ] {
            let mut bad = original;
            bad[offset] = 255;
            assert_eq!(ui.restore_menu_preferences(&bad), None);
            assert_eq!(ui.menu_preferences([0, 0]), original);
        }
    }
}
