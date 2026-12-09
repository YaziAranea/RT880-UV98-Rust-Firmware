#[path = "../../../firmware-diagnostic/src/reply.rs"]
mod reply;
#[path = "../../../firmware-diagnostic/src/signaling.rs"]
mod signaling;

use signaling::{mdc_config, Sample, ToneInput, TransmitTones, TxKey};
use std::{cell::RefCell, convert::Infallible, rc::Rc};
use uv98_calibration::Calibration;
use uv98_handheld_ui::controller::{Controller, MdcSettings, RadioName, Slot};
use uv98_radio_runtime::{
    mdc1200::{Config, Progress},
    Io, Poll, Runtime, State, TX_TIMEOUT_MS,
};
use uv98_rf_sequence::{TxRequest, Width};

const MIC_ADC: u16 = 4;
const TX_DSP: u16 = 2;
const TX_DONE: u16 = 0x8000;

fn tone_input(key: Option<TxKey>, memory: &[u8]) -> ToneInput<'_> {
    ToneInput {
        key,
        memory,
        matrix_stable: true,
    }
}

struct Chip {
    registers: [u16; 128],
    writes: Vec<(u8, u16)>,
    irq: u16,
    acknowledged_irq: u16,
    rx_fifo: std::collections::VecDeque<u16>,
    transactions: usize,
}

#[derive(Clone)]
struct Bus(Rc<RefCell<Chip>>);

impl Bus {
    fn new() -> Self {
        Self(Rc::new(RefCell::new(Chip {
            registers: [0; 128],
            writes: Vec::new(),
            irq: 0,
            acknowledged_irq: 0,
            rx_fifo: Default::default(),
            transactions: 0,
        })))
    }

    fn reg(&self, register: u8) -> u16 {
        self.0.borrow().registers[usize::from(register)]
    }

    fn fifo_words(&self) -> usize {
        self.0
            .borrow()
            .writes
            .iter()
            .filter(|(register, _)| *register == 0x5f)
            .count()
    }

    fn finish(&self) {
        self.0.borrow_mut().irq = TX_DONE;
    }
}

impl Io for Bus {
    type Error = Infallible;

    fn read(&mut self, register: u8) -> Result<u16, Self::Error> {
        self.0.borrow_mut().transactions += 1;
        Ok(match register {
            0x02 => self.0.borrow().acknowledged_irq,
            0x5f => self
                .0
                .borrow_mut()
                .rx_fifo
                .pop_front()
                .expect("RX FIFO empty"),
            0x0c => self.reg(0x0c) | u16::from(self.0.borrow().irq != 0),
            _ => self.reg(register),
        })
    }

    fn write(&mut self, register: u8, value: u16) -> Result<(), Self::Error> {
        let mut chip = self.0.borrow_mut();
        chip.transactions += 1;
        if register == 0x02 && value == 0 {
            chip.acknowledged_irq = std::mem::take(&mut chip.irq);
        }
        chip.registers[usize::from(register)] = value;
        chip.writes.push((register, value));
        Ok(())
    }

    fn mute(&mut self, _: bool) -> Result<(), Self::Error> {
        Ok(())
    }

    fn antenna(&mut self, _: bool) -> Result<(), Self::Error> {
        Ok(())
    }

    fn hf_gates(&mut self, _: bool, _: bool) -> Result<(), Self::Error> {
        Ok(())
    }

    fn indicators(&mut self, _: bool, _: bool) -> Result<(), Self::Error> {
        Ok(())
    }

    fn backlights(&mut self, _: bool, _: bool) -> Result<(), Self::Error> {
        Ok(())
    }

    fn verify_control(&mut self) -> Result<(), Self::Error> {
        Ok(())
    }
}

fn config(mode: u8) -> Config {
    let mut view = Controller::new(&[255; 128], 14_550_000).view();
    assert_eq!(mdc_config(&view, Slot::A), Config::default());
    view.mdc[1] = MdcSettings {
        mode,
        id: Some(0x1234),
    };
    assert_eq!(view.active_slot, Slot::A);
    assert_eq!(mdc_config(&view, Slot::A), Config::default());
    mdc_config(&view, Slot::B)
}

struct Harness {
    radio: Runtime<Bus>,
    bus: Bus,
    foreground: TransmitTones,
    config: Config,
    name: Option<RadioName>,
    now: u32,
}

impl Harness {
    fn keyed(mode: u8) -> Self {
        Self::keyed_with_tone(mode, 0)
    }

    fn keyed_with_tone(mode: u8, tone: u16) -> Self {
        Self::keyed_with_limit(mode, tone, TX_TIMEOUT_MS)
    }

    fn keyed_with_limit(mode: u8, tone: u16, timeout_ms: u32) -> Self {
        let bus = Bus::new();
        let mut h = Self {
            radio: Runtime::new(bus.clone()),
            bus,
            foreground: TransmitTones::new(),
            config: config(mode),
            name: None,
            now: 0,
        };
        let cal = Calibration::parse(include_bytes!(
            "../../calibration/tests/fixtures/uv98-plus-stock-1.16.bin"
        ))
        .unwrap();
        h.radio.cold_start(&cal, h.now).unwrap();
        h.complete_configuration(false, State::Off);
        h.radio
            .transmit_with_mdc_limit(
                &cal,
                TxRequest {
                    frequency_10hz: 14_550_000,
                    width: Width::Wide,
                    tone,
                    tone_mode: 0,
                    option_nibble: 0,
                    power: 0,
                    mic_gain: 31,
                },
                h.now,
                true,
                h.config,
                timeout_ms,
            )
            .unwrap();
        h.complete_configuration(true, State::Transmitting);
        h
    }

    fn complete_configuration(&mut self, held: bool, state: State) {
        for _ in 0..300 {
            if self.radio.state() != State::Configuring {
                assert_eq!(self.radio.state(), state);
                return;
            }
            self.tick(2, held, false, None);
        }
        panic!("configuration did not finish");
    }

    fn tick(&mut self, elapsed: u32, held: bool, allow_tail: bool, key: Option<u8>) -> Poll {
        self.tick_tones(
            elapsed,
            held,
            allow_tail,
            tone_input(key.map(TxKey::Dtmf), &[]),
        )
    }

    fn tick_tones(
        &mut self,
        elapsed: u32,
        held: bool,
        allow_tail: bool,
        tones: ToneInput<'_>,
    ) -> Poll {
        self.now += elapsed;
        let keep = self
            .foreground
            .step(
                &mut self.radio,
                Sample {
                    now: self.now,
                    voice_held: held,
                    allow_tail,
                },
                tones,
                self.config,
                self.name,
            )
            .unwrap();
        self.foreground.applied_at(self.now);
        self.radio.tick(self.now, keep).unwrap()
    }

    fn assert_off(&self) {
        assert_eq!(self.radio.state(), State::Off);
        assert_eq!(self.bus.reg(0x30), 0);
        assert_eq!(self.bus.reg(0x36), 0x007f);
        assert_eq!(self.bus.reg(0x58) & 1, 0);
        assert_eq!(self.bus.reg(0x59) & 0x1800, 0);
    }

    /// Only call for an authorized TX. Terminal shutdown deliberately issues
    /// all independent off requests and uses a different transaction budget.
    fn step_authorized(&mut self, held: bool, tail: bool) {
        let before = self.bus.0.borrow().transactions;
        self.tick(1, held, tail, None);
        assert!(self.bus.0.borrow().transactions - before <= 2);
    }

    fn advance_until_air(&mut self, held: bool, tail: bool) {
        for _ in 0..300 {
            self.step_authorized(held, tail);
            if matches!(self.radio.mdc_progress(), Some(Progress::OnAir { .. })) {
                return;
            }
            assert_eq!(self.bus.reg(0x59) & 0x0800, 0);
        }
        panic!("MDC preparation did not finish");
    }

    fn finish_air(&mut self, elapsed: u32, held: bool, tail: bool) -> Poll {
        self.bus.finish();
        self.tick(elapsed, held, tail, None); // See the IRQ.
        self.step_authorized(held, tail); // Acknowledge and decode its flags.
        self.tick(1, held, tail, None) // Start restoration or unkey.
    }
}

#[test]
fn both_edges_are_once_per_real_tx() {
    let mut h = Harness::keyed(3);
    assert_eq!(h.bus.reg(0x30) & (MIC_ADC | TX_DSP), TX_DSP);
    assert_eq!(h.bus.fifo_words(), 0);
    h.tick(1, true, false, None);
    assert_eq!(h.bus.fifo_words(), 0);
    h.advance_until_air(true, false);
    assert_eq!(h.bus.reg(0x59), 0x08f8);
    assert_eq!(h.bus.fifo_words(), 11);
    h.tick(1, true, false, Some(b'5'));
    assert_eq!(h.bus.fifo_words(), 11);
    h.finish_air(279, true, false);
    assert_eq!(h.radio.mdc_progress(), Some(Progress::Restoring));
    for _ in 0..16 {
        h.step_authorized(true, false);
    }
    assert_eq!(h.bus.reg(0x30) & (MIC_ADC | TX_DSP), MIC_ADC | TX_DSP);

    h.tick(1, false, true, None);
    h.advance_until_air(false, true);
    assert_eq!(h.bus.reg(0x59), 0x0838);
    assert_eq!(h.bus.fifo_words(), 22);
    assert!(h.finish_air(200, false, true).tx_ended);
    h.assert_off();
}

#[test]
fn release_just_after_bot_restores_the_microphone_still_sends_the_end_id() {
    let name = RadioName::from_payload([b'A'; 16]).unwrap();
    for (mode, end_name, end_words) in [(3, None, 11), (1, Some(name), 8)] {
        let mut h = Harness::keyed(mode);
        h.name = end_name;
        h.tick(1, true, false, None);
        h.advance_until_air(true, false);
        h.finish_air(279, true, false);
        for _ in 0..32 {
            if h.radio.mdc_progress().is_none() {
                break;
            }
            h.step_authorized(true, false);
        }
        assert_eq!(h.radio.mdc_progress(), None);
        assert_ne!(h.bus.reg(0x30) & MIC_ADC, 0);
        assert!(!h.tick(1, false, true, None).tx_ended);
        h.advance_until_air(false, true);
        assert_eq!(h.bus.fifo_words(), 11 + end_words);
        assert!(h.finish_air(190, false, true).tx_ended);
        h.assert_off();
    }
}

#[test]
fn numeric_end_id_keeps_the_channel_access_tone_until_rf_off() {
    for tone in [0, 0x1000 | 770, 0x2000 | 0o23, 0x3000 | 0o23] {
        let mut h = Harness::keyed_with_tone(2, tone);
        h.tick(1, true, false, None);
        let css = h.bus.reg(0x51);
        assert_eq!(css != 0, tone != 0);
        let start = h.bus.0.borrow().writes.len();
        h.tick(700, false, true, None);
        h.advance_until_air(false, true);
        assert_eq!(h.bus.reg(0x51), css);
        assert!(h.bus.0.borrow().writes[start..]
            .iter()
            .all(|&(reg, val)| reg != 0x51 || val == css));
        assert_eq!(h.bus.fifo_words(), 11);
        assert!(h.finish_air(200, false, true).tx_ended);
        h.assert_off();
    }
}

#[test]
fn complete_voice_then_one_end_packet_across_physical_release_samples() {
    use uv98_radio_runtime::ptt::{EndRelease, Input, ReleaseAction, ReleaseKeys};
    for upper in [false, true] {
        for name in [None, RadioName::from_payload([b'R'; 16])] {
            for hold_ms in [750, 1500, 4000] {
                let mut h = Harness::keyed_with_tone(2, 0x1000 | 770);
                h.name = name;
                h.foreground.begin_ptt_id_trace(h.now, h.config, h.name);
                let mut owner = EndRelease::default();
                owner.arm(Input {
                    upper,
                    lower: !upper,
                    clean: true,
                });
                let stable = |pb6| ReleaseKeys::stable(pb6, true, false);
                let mut poll = |h: &mut Harness, elapsed, keys, adc| {
                    let action = owner.observe(h.now + elapsed, keys, adc, true);
                    if action == ReleaseAction::Wait {
                        h.now += elapsed;
                        assert!(!h.radio.tick(h.now, true).unwrap().tx_ended);
                    } else {
                        assert!(
                            !h.tick(
                                elapsed,
                                action == ReleaseAction::Voice,
                                action == ReleaseAction::Tail,
                                None
                            )
                            .tx_ended
                        );
                    }
                    action
                };
                let held_adc = if upper { 4092 } else { 2458 };
                let edge = if upper {
                    ReleaseKeys::UpperTransition
                } else {
                    stable(false)
                };
                let edge_adc = if upper { 4092 } else { 3820 };
                assert_eq!(
                    poll(&mut h, 1, stable(upper), held_adc),
                    ReleaseAction::Voice
                );
                // One open-contact sample during speech must not start a packet.
                assert_eq!(poll(&mut h, 40, stable(false), 4092), ReleaseAction::Wait);
                assert_eq!(
                    poll(&mut h, 3, stable(upper), held_adc),
                    ReleaseAction::Voice
                );
                assert_eq!(
                    poll(&mut h, hold_ms, stable(upper), held_adc),
                    ReleaseAction::Voice
                );
                assert_ne!(h.bus.reg(0x30) & MIC_ADC, 0);
                assert_eq!(h.bus.fifo_words(), 0);
                assert_eq!(poll(&mut h, 1, edge, edge_adc), ReleaseAction::Wait);
                assert_eq!(poll(&mut h, 2, stable(false), 4092), ReleaseAction::Wait);
                assert_eq!(poll(&mut h, 8, stable(false), 4092), ReleaseAction::Tail);
                h.advance_until_air(false, true);
                assert_ne!(h.bus.reg(0x51), 0);
                assert_eq!(h.bus.fifo_words(), if name.is_some() { 8 } else { 11 });
                assert!(h.finish_air(190, false, true).tx_ended);
                h.assert_off();
                let trace = h.foreground.take_ptt_id_trace().unwrap();
                assert_eq!(
                    trace.map(|v| v & 15),
                    if name.is_some() {
                        [0, 0, 15]
                    } else {
                        [0, 15, 0]
                    }
                );
            }
        }
    }
}

#[test]
fn release_during_dtmf_moves_directly_to_fsk_and_a_new_ptt_aborts_it() {
    let mut h = Harness::keyed(2);
    h.tick(1, true, false, Some(b'5'));
    h.tick(12, true, false, Some(b'5'));
    assert_eq!(h.bus.reg(0x30) & (MIC_ADC | TX_DSP), TX_DSP);
    assert_eq!(h.bus.reg(0x70), 0xd3d3);
    let before = h.bus.0.borrow().writes.len();

    h.tick(1, false, true, None);
    assert_eq!(h.bus.reg(0x70), 0);
    h.advance_until_air(false, true);
    assert_eq!(h.bus.reg(0x70), 0x00e0);
    assert!(!h.bus.0.borrow().writes[before..]
        .iter()
        .any(|&(reg, word)| reg == 0x30 && word & MIC_ADC != 0));
    assert_eq!(h.bus.fifo_words(), 11);
    assert!(h.tick(1, false, false, None).tx_ended);
    h.assert_off();
}

#[test]
fn release_or_chord_during_preparation_never_arms_fsk() {
    // 13 capture steps, 26 FIFO/setup operations and one arm transition.
    // Even a cancellation at the final guard must precede the FSK enable.
    for (steps, clean_release) in [(0, true), (5, false), (18, true), (40, false)] {
        let mut h = Harness::keyed(3);
        h.tick(1, true, false, None);
        for _ in 0..steps {
            h.step_authorized(true, false);
        }
        assert_eq!(h.radio.mdc_progress(), Some(Progress::Preparing));
        assert!(h.tick(1, false, clean_release, None).tx_ended);
        assert!(!h
            .bus
            .0
            .borrow()
            .writes
            .iter()
            .any(|&(reg, value)| { reg == 0x59 && value & 0x0800 != 0 }));
        h.assert_off();
    }
}

#[test]
fn release_or_tot_at_last_restore_guard_does_not_reenable_mic() {
    for elapsed in [1, TX_TIMEOUT_MS] {
        let mut h = Harness::keyed(3);
        h.tick(1, true, false, None);
        h.advance_until_air(true, false);
        h.finish_air(279, true, false);
        assert_eq!(h.radio.mdc_progress(), Some(Progress::Restoring));
        for _ in 0..14 {
            h.step_authorized(true, false);
            assert_eq!(h.bus.reg(0x30) & MIC_ADC, 0);
        }
        assert!(h.tick(elapsed, false, false, None).tx_ended);
        assert!(!h
            .bus
            .0
            .borrow()
            .writes
            .iter()
            .any(|&(reg, value)| { reg == 0x30 && value & MIC_ADC != 0 }));
        h.assert_off();
    }
}

#[test]
fn unsafe_release_and_tot_terminate_without_an_end_id() {
    for elapsed in [1, TX_TIMEOUT_MS] {
        let mut h = Harness::keyed(2);
        h.tick(1, true, false, None);
        assert!(h.tick(elapsed, false, false, None).tx_ended);
        assert_eq!(h.bus.fifo_words(), 0);
        h.assert_off();
    }
}

#[test]
fn mdc_off_releases_active_dtmf_without_an_end_burst() {
    let mut h = Harness::keyed(0);
    assert_eq!(signaling::keypad(0), None);
    h.tick(1, true, false, Some(b'5'));
    h.tick(12, true, false, Some(b'5'));
    assert_eq!(h.bus.reg(0x70), 0xd3d3);
    let before = h.bus.0.borrow().writes.len();
    assert!(h.tick(1, false, true, None).tx_ended);
    assert_eq!(h.bus.reg(0x70) & 0x8080, 0);
    assert!(!h.bus.0.borrow().writes[before..]
        .iter()
        .any(|&(reg, word)| reg == 0x30 && word & MIC_ADC != 0));
    assert_eq!(h.bus.fifo_words(), 0);
    h.assert_off();
}

#[test]
fn toneburst_keys_once_per_real_edge_and_release_keeps_tx_off() {
    let mut h = Harness::keyed(0);
    assert_eq!(signaling::keypad(0x2000), Some(TxKey::Toneburst));
    assert_eq!(signaling::keypad(0x4000), Some(TxKey::Memory));
    for chord in [0x2001, 0x6000, 0x1111, 0x8888, 0x1000, 0x8000] {
        assert_eq!(signaling::keypad(chord), None);
    }
    let up = tone_input(Some(TxKey::Toneburst), &[]);
    h.tick_tones(1, true, false, up);
    h.tick_tones(20, true, false, up);
    assert_eq!(h.bus.reg(0x70) & 0x8080, 0);
    h.tick(1, true, false, None);
    h.tick(12, true, false, None);
    h.tick_tones(1, true, false, up);
    h.tick_tones(11, true, false, up);
    assert_eq!(h.bus.reg(0x70) & 0x8080, 0);
    h.tick_tones(1, true, false, up);
    assert_eq!(h.bus.reg(0x71), 18_068);
    assert_eq!(h.bus.reg(0x72), 0);
    assert_eq!(h.bus.reg(0x70), 0xd300);
    assert_eq!(h.bus.reg(0x30) & MIC_ADC, 0);
    h.tick_tones(499, true, false, up);
    assert_eq!(h.bus.reg(0x70), 0xd300);
    h.tick_tones(1, true, false, up);
    h.tick_tones(600, true, false, up);
    assert_eq!(h.bus.reg(0x70) & 0x8080, 0);
    assert_eq!(h.bus.reg(0x30) & MIC_ADC, MIC_ADC);
    h.tick(1, true, false, None);
    h.tick(12, true, false, None);
    h.tick_tones(1, true, false, up);
    h.tick_tones(12, true, false, up);
    let before = h.bus.0.borrow().writes.len();
    assert!(h.tick(1, false, false, None).tx_ended);
    h.assert_off();
    assert!(!h.bus.0.borrow().writes[before..]
        .iter()
        .any(|&(r, w)| r == 0x30 && w & MIC_ADC != 0));
}

#[test]
fn memory_sends_both_identical_digits_and_preserves_mute_during_the_gap() {
    let mut h = Harness::keyed(0);
    h.tick(1, true, false, None);
    h.tick(12, true, false, None);
    let memory = tone_input(Some(TxKey::Memory), b"00");
    h.tick_tones(1, true, false, memory);
    h.tick_tones(12, true, false, memory);
    assert_eq!(h.bus.reg(0x70), 0xd3d3);
    assert_eq!(h.bus.reg(0x30) & MIC_ADC, 0);
    h.tick(100, true, false, None);
    assert_eq!(h.bus.reg(0x70) & 0x8080, 0);
    assert_eq!(h.bus.reg(0x30) & MIC_ADC, 0);
    h.tick(69, true, false, None);
    assert_eq!(h.bus.reg(0x70) & 0x8080, 0);
    h.tick(1, true, false, None);
    assert_eq!(h.bus.reg(0x70), 0xd3d3);
    h.tick(100, true, false, None);
    assert_eq!(h.bus.reg(0x70) & 0x8080, 0);
    assert_eq!(h.bus.reg(0x30) & MIC_ADC, 0);
    h.tick(1, true, false, None);
    assert_eq!(h.bus.reg(0x30) & MIC_ADC, MIC_ADC);
    assert_eq!(
        h.bus
            .0
            .borrow()
            .writes
            .iter()
            .filter(|&&(reg, word)| (reg, word) == (0x70, 0xd3d3))
            .count(),
        2
    );
}

#[test]
fn uncertain_matrix_does_not_start_a_new_mark_and_tot_still_stops_playback() {
    let memory = tone_input(Some(TxKey::Memory), b"12");
    let mut h = Harness::keyed(0);
    h.tick(1, true, false, None);
    h.tick(12, true, false, None);
    h.tick_tones(1, true, false, memory);
    h.tick_tones(12, true, false, memory);
    assert_eq!(h.bus.reg(0x70), 0xd3d3);
    let uncertain = ToneInput {
        matrix_stable: false,
        ..tone_input(None, &[])
    };
    h.tick_tones(1, true, false, uncertain);
    assert_eq!(h.bus.reg(0x70), 0xd3d3);
    h.tick_tones(99, true, false, uncertain);
    assert_eq!(h.bus.reg(0x70) & 0x8080, 0);
    h.tick(1, true, false, None);
    h.tick_tones(80, true, false, uncertain);
    assert_eq!(h.bus.reg(0x70) & 0x8080, 0);
    assert_eq!(h.bus.reg(0x30) & MIC_ADC, 0);
    let before = h.bus.0.borrow().writes.len();
    assert!(h.tick(TX_TIMEOUT_MS, false, false, None).tx_ended);
    h.assert_off();
    assert!(!h.bus.0.borrow().writes[before..]
        .iter()
        .any(|&(r, w)| r == 0x30 && w & MIC_ADC != 0));
}

#[test]
fn shorter_operator_limit_cuts_off_dtmf_without_starting_the_mdc_tail() {
    let mut h = Harness::keyed_with_limit(2, 0, 10_000);
    let expires = h.radio.tx_timer().unwrap().start_ms() + 10_000;
    h.tick(expires - h.now - 100, true, false, None);
    h.tick(12, true, false, None);
    let memory = tone_input(Some(TxKey::Memory), b"12");
    h.tick_tones(1, true, false, memory);
    h.tick_tones(12, true, false, memory);
    assert_eq!(h.bus.reg(0x70), 0xd3d3);
    let poll = h.tick(expires - h.now, false, false, None);
    assert!(poll.tx_timed_out && poll.tx_ended);
    assert_eq!(h.bus.fifo_words(), 0);
    h.assert_off();
}

#[test]
fn a_new_tone_or_end_burst_is_not_started_at_the_deadline_margin() {
    let mut h = Harness::keyed_with_limit(2, 0, 10_000);
    let expires = h.radio.tx_timer().unwrap().start_ms() + 10_000;
    h.tick(expires - h.now - 70, true, false, None);
    h.tick(12, true, false, None);
    let up = tone_input(Some(TxKey::Toneburst), &[]);
    h.tick_tones(26, true, false, up);
    let poll = h.tick_tones(12, true, false, up);
    assert_eq!(poll.state, State::Transmitting);
    assert_eq!(h.bus.reg(0x70) & 0x8080, 0);
    assert!(h.tick(18, false, true, None).tx_ended);
    assert_eq!(h.bus.fifo_words(), 0);
    h.assert_off();
}

fn keyed_extended(mode: u8) -> Harness {
    use uv98_calibration::{BAND_COUNT, BAND_LEN, BLOCK_LEN, GENERAL_LEN, MARKER, TABLE_LEN};
    use uv98_handheld_ui::{controller::ExtendedTxTimeout, input::InputEvent};
    use uv98_radio_runtime::{policy, ptt, tx_policy};

    // Model a distinct calibrated LOW command, never a measured PA setting.
    let mut bytes = [0; BLOCK_LEN];
    bytes[0] = MARKER;
    for band in 0..BAND_COUNT {
        let base = GENERAL_LEN + band * BAND_LEN;
        bytes[base..base + 2].copy_from_slice(&0x8000u16.to_le_bytes());
        bytes[base + 16..base + 16 + TABLE_LEN].fill(42);
        bytes[base + 32..base + 32 + TABLE_LEN].fill(12);
    }
    let cal = Calibration::parse(&bytes).unwrap();
    let empty = [0; 128];
    let mut ui = Controller::new(&empty, 14_550_000);
    ui.handle(InputEvent::Ptt(true), &empty);
    let view = ui.view();
    let profile = policy::profile(
        view,
        None,
        policy::Settings {
            squelch: 1,
            mic_gain: 31,
            fm_volume: [32, 7],
            am_volume: [32, 7],
            squelch_delay: 0,
        },
        policy::Overrides::default(),
    )
    .unwrap();
    let authorization = tx_policy::authorize(
        view,
        profile,
        ptt::Input {
            upper: true,
            lower: false,
            clean: true,
        },
    )
    .unwrap();
    let timer = authorization
        .low_manual_timer(view.tx_timeout, Some(ExtendedTxTimeout::Off))
        .unwrap();
    let mut h = Harness::keyed(mode);
    h.radio.stop().unwrap();
    h.radio
        .transmit_low_manual(&cal, timer, h.now, true, h.config)
        .unwrap();
    h.complete_configuration(true, State::Transmitting);
    assert!(h.radio.tx_timer().unwrap().remaining_ms(h.now) > TX_TIMEOUT_MS);
    h
}

#[test]
fn extended_low_does_not_admit_or_prepare_an_eot_inside_the_old_margin() {
    let name = RadioName::from_payload(*b"QRST UVWXYZ 0123").unwrap();
    for (mode, name) in [(2, None), (0, Some(name))] {
        for already_preparing in [false, true] {
            let mut h = keyed_extended(mode);
            h.name = name;
            h.tick(1, true, false, None);
            let timer = h.radio.tx_timer().unwrap();
            let legacy_end = timer.start_ms() + TX_TIMEOUT_MS;
            if already_preparing {
                // 21 ms left: legacy 20 ms start margin still permits admission.
                let poll = h.tick(legacy_end - 21 - h.now, false, true, None);
                assert_eq!(poll.state, State::Transmitting);
                assert_eq!(h.radio.mdc_progress(), Some(Progress::Preparing));
            }
            let at = legacy_end - 19;
            assert_eq!(timer.legacy_remaining_ms(at), 19);
            assert!(timer.remaining_ms(at) > 20);
            // Deliberately let the old release policy authorize a tail here,
            // so the exact foreground start/preparation margin is tested.
            assert!(h.tick(at - h.now, false, true, None).tx_ended);
            assert_eq!(h.bus.fifo_words(), 0);
            h.assert_off();
        }
    }
}

#[test]
fn a_clean_release_during_toneburst_stops_the_tone_before_mdc_tail() {
    let mut h = Harness::keyed(2);
    h.tick(1, true, false, None);
    h.tick(12, true, false, None);
    let up = tone_input(Some(TxKey::Toneburst), &[]);
    h.tick_tones(1, true, false, up);
    h.tick_tones(12, true, false, up);
    assert_eq!(h.bus.reg(0x70), 0xd300);
    let before = h.bus.0.borrow().writes.len();
    let mut at = h.now + 1;
    let first = Sample {
        now: at,
        voice_held: false,
        allow_tail: true,
    };
    let keep = h
        .foreground
        .step_pass(
            &mut h.radio,
            first,
            tone_input(None, &[]),
            h.config,
            h.name,
            || {
                at += 1;
                Some(Sample { now: at, ..first })
            },
        )
        .unwrap();
    assert!(keep);
    assert_eq!(h.bus.0.borrow().writes[before], (0x70, 0));
    h.now = at;
    h.radio.tick(h.now, keep).unwrap();
    h.advance_until_air(false, true);
    assert_eq!(h.bus.fifo_words(), 11);
}

#[test]
fn stock_name_tail_sends_the_original_fifo_words_once_after_clean_release() {
    let name = RadioName::from_payload(*b"AZ QX R0ABC\xFF\xFF\xFF\xFF\xFF").unwrap();
    let mut ui = Controller::new(&[255; 128], 14_550_000);
    ui.apply_radio_name_settings(Some(name), true);
    // Numeric PTT-ID end is configured too. The name takes that end slot.
    let mut h = Harness::keyed(2);
    h.name = ui.view().roger_name();
    h.tick(1, true, false, None);
    h.tick(1_500, true, false, None);
    assert_eq!(h.bus.fifo_words(), 0);
    assert_eq!(h.bus.reg(0x30) & MIC_ADC, MIC_ADC);

    // The accepted name belongs to this voice session, even if UI changes.
    ui.apply_radio_name_settings(Some(name), false);
    h.name = ui.view().roger_name();
    let tail_start = h.bus.0.borrow().writes.len();
    h.tick(1, false, true, None);
    h.advance_until_air(false, true);
    for (reg, word) in [
        (0x58, 0x37c3),
        (0x59, 0x2828),
        (0x5a, 0x85cf),
        (0x5b, 0xab45),
        (0x5c, 0x5665),
        (0x5d, 0x0f00),
        (0x70, 0x00e0),
        (0x72, 0x3065),
    ] {
        assert_eq!(h.bus.reg(reg), word, "register {reg:#x}");
    }
    assert_eq!(h.bus.reg(0x30) & MIC_ADC, 0);
    let fifo: Vec<_> = h.bus.0.borrow().writes[tail_start..]
        .iter()
        .copied()
        .filter(|(reg, _)| matches!(reg, 0x02 | 0x3f | 0x59 | 0x5f))
        .collect();
    assert_eq!(
        fifo,
        [
            (0x59, 0x8028),
            (0x59, 0x0028),
            (0x5f, 0x415a),
            (0x5f, 0x2051),
            (0x5f, 0x5820),
            (0x5f, 0x5230),
            (0x5f, 0x4142),
            (0x5f, 0x43ff),
            (0x5f, 0xffff),
            (0x5f, 0xffff),
            (0x02, 0x0000),
            (0x3f, TX_DONE),
            (0x59, 0x2828),
        ]
    );

    assert!(h.finish_air(167, false, true).tx_ended);
    h.assert_off();
    h.tick(1, false, true, None);
    assert_eq!(h.bus.fifo_words(), 8);
}

#[test]
fn first_foreground_sample_after_confirmed_tx_can_send_an_end_only_burst() {
    let name = RadioName::from_payload(*b"QRST UVWXYZ 0123").unwrap();
    for (mode, name, control, words, on_air_ms) in [
        (0, Some(name), 0x2828, 8, 167),
        (2, None, 0x0838, 11, 200),
        (2, Some(name), 0x2828, 8, 167),
    ] {
        let mut h = Harness::keyed(mode);
        h.name = name;
        // The prior Runtime::tick confirmed TX after the last held sample
        // seen by the foreground sequencer. The next sample is a release.
        assert!(!h.tick(1, false, true, None).tx_ended);
        h.advance_until_air(false, true);
        assert_eq!(h.bus.reg(0x59), control);
        assert_eq!(h.bus.fifo_words(), words);
        assert!(h.finish_air(on_air_ms, false, true).tx_ended);
        h.assert_off();
    }
}

#[test]
fn first_release_does_not_skip_required_bot_or_bypass_tail_permission() {
    let name = RadioName::from_payload(*b"QRST UVWXYZ 0123").unwrap();
    for (mode, name, allow_tail) in [
        (3, None, true),
        (1, Some(name), true),
        (0, None, true),
        (0, Some(name), false),
        (2, None, false),
    ] {
        let mut h = Harness::keyed(mode);
        h.name = name;
        assert!(h.tick(1, false, allow_tail, None).tx_ended);
        h.assert_off();
        assert_eq!(h.bus.fifo_words(), 0);
    }
}

#[test]
fn name_tail_aborts_on_renewed_ptt_or_missing_completion() {
    for (elapsed, held, tail) in [(1, true, false), (220, false, true)] {
        let mut h = Harness::keyed(0);
        h.name = RadioName::from_payload(*b"QRST UVWXYZ 0123");
        h.tick(1, true, false, None);
        h.tick(1, false, true, None);
        h.advance_until_air(false, true);
        assert!(h.tick(elapsed, held, tail, None).tx_ended);
        h.assert_off();
    }
}

#[test]
fn name_tail_requires_clean_release_and_remaining_tot() {
    for elapsed in [1, TX_TIMEOUT_MS] {
        let mut h = Harness::keyed(0);
        h.name = RadioName::from_payload(*b"QRST UVWXYZ 0123");
        h.tick(1, true, false, None);
        assert!(h.tick(elapsed, false, false, None).tx_ended);
        h.assert_off();
        assert_eq!(h.bus.fifo_words(), 0);
    }
}

#[test]
fn foreground_release_batches_name_before_deadline_with_a_tone_qualified_peer() {
    use uv98_handheld_ui::input::InputEvent;
    use uv98_radio_runtime::{policy, ptt, tx_policy};

    let bitmap = [0; 128];
    let mut ui = Controller::new(&bitmap, 14_550_000);
    ui.handle(InputEvent::Ptt(true), &bitmap);
    let mut keyed_view = ui.view();
    keyed_view.tx_tone_index = uv98_handheld_ui::controller::TX_CTCSS
        .iter()
        .position(|&tone| tone == 770)
        .unwrap() as u8;
    let keyed = ptt::Input {
        upper: true,
        lower: false,
        clean: true,
    };
    let released = ptt::Input {
        upper: false,
        lower: false,
        clean: true,
    };
    let profile = policy::profile(
        keyed_view,
        None,
        policy::Settings {
            squelch: 1,
            mic_gain: 31,
            fm_volume: [32, 7],
            am_volume: [32, 7],
            squelch_delay: 0,
        },
        policy::Overrides::default(),
    )
    .unwrap();
    let permit = tx_policy::authorize(keyed_view, profile, keyed).unwrap();
    let mut guard = ptt::Guard::new();
    assert!(!guard.observe(released, false));
    assert!(guard.arm(keyed));
    assert!(guard.observe(keyed, false));
    let mut h = Harness::keyed_with_tone(0, profile.transmit.unwrap().tone);
    h.name = RadioName::from_payload(*b"QRST UVWXYZ 0123");
    h.tick(1, true, false, None);
    let css = h.bus.reg(0x51);
    assert_ne!(css, 0);
    let released_at = h.now;
    let mut tail_view = keyed_view;
    tail_view.ptt_down = false;
    tail_view.ptt_slot = None;

    // A full loop is substantially slower than individual guarded SPI
    // work. Sample the guard before each operation within each slice.
    let mut fresh_count = 0;
    for _ in 0..16 {
        h.now += 30;
        let mut at = h.now;
        let mut observe = |at| {
            fresh_count += 1;
            let same_source = guard.observe(released, false);
            let allow_tail = permit.tail_configuration_valid_target(tail_view, keyed_view, profile)
                && tx_policy::hold_within_limit(released_at, at);
            Sample {
                now: at,
                voice_held: same_source,
                allow_tail,
            }
        };
        let first = observe(at);
        let keep = h
            .foreground
            .step_pass(
                &mut h.radio,
                first,
                tone_input(None, &[]),
                h.config,
                h.name,
                || {
                    // A fresh guard and one operation take 1ms in this model.
                    at += 1;
                    Some(observe(at))
                },
            )
            .unwrap();
        assert!(keep);
        h.now = at;
        h.radio.tick(h.now, keep).unwrap();
        assert_eq!(h.bus.reg(0x51), css);
        if matches!(h.radio.mdc_progress(), Some(Progress::OnAir { .. })) {
            break;
        }
    }
    let Some(Progress::OnAir { since, .. }) = h.radio.mdc_progress() else {
        panic!("Name missed the setup deadline");
    };
    assert!(since - released_at < 200);
    assert!(fresh_count >= 30);
    assert_eq!(h.bus.reg(0x59), 0x2828);
    assert_eq!(h.bus.fifo_words(), 8);
    assert!(h.finish_air(167, false, true).tx_ended);
    h.assert_off();
}

#[test]
fn fresh_guard_inside_a_name_slice_cancels_before_modem_arm() {
    let mut h = Harness::keyed(0);
    h.name = RadioName::from_payload(*b"QRST UVWXYZ 0123");
    h.tick(1, true, false, None);
    let mut failed_guard = false;
    for _ in 0..12 {
        h.now += 12;
        let first = Sample {
            now: h.now,
            voice_held: false,
            allow_tail: h.bus.fifo_words() < 8,
        };
        let keep = h
            .foreground
            .step_pass(
                &mut h.radio,
                first,
                tone_input(None, &[]),
                h.config,
                h.name,
                || {
                    h.now += 1;
                    let allow_tail = h.bus.fifo_words() < 8;
                    failed_guard |= !allow_tail;
                    Some(Sample {
                        now: h.now,
                        voice_held: false,
                        allow_tail,
                    })
                },
            )
            .unwrap();
        let result = h.radio.tick(h.now, keep).unwrap();
        if result.tx_ended {
            break;
        }
    }
    assert!(failed_guard);
    assert_eq!(h.bus.fifo_words(), 8);
    assert!(!h
        .bus
        .0
        .borrow()
        .writes
        .iter()
        .any(|&(reg, value)| reg == 0x59 && value & 0x0800 != 0));
    h.assert_off();
}

#[test]
fn post_tx_receive_burst_can_open_a_short_tone_qualified_reply() {
    use uv98_radio_runtime::Audio;
    use uv98_rf_sequence::{Modulation, RxRequest};

    let mut h = Harness::keyed(0);
    let ended = h.tick(1, false, true, None);
    assert!(ended.tx_ended);
    h.assert_off();
    let at = h.now;
    let cal = Calibration::parse(include_bytes!(
        "../../calibration/tests/fixtures/uv98-plus-stock-1.16.bin"
    ))
    .unwrap();
    let tone = 0x1000 | 770;
    let rx = RxRequest {
        frequency_10hz: 14_550_000,
        width: Width::Wide,
        level: 1,
        tone,
        tone_mode: 0,
        option_nibble: 0,
        squelch_delay: 0,
        modulation: Modulation::Fm,
    };
    let audio = Audio {
        modulation: Modulation::Fm,
        gain: 30,
        dac: 8,
        squelch: 1,
        monitor: false,
        tone_required: false,
    };
    h.radio.receive(&cal, rx, at).unwrap();
    assert_eq!(h.radio.state(), State::Configuring);
    signaling::advance_receive(&mut h.radio, || Some(at)).unwrap();
    assert_ne!(h.bus.reg(0x30), 0xbff1);
    let mut reply_window = reply::ReplyWindow::Tuning;
    let mut audible = false;
    for elapsed in 1..48 {
        let now = at + elapsed;
        signaling::advance_receive(&mut h.radio, || Some(now)).unwrap();
        if elapsed < 40 {
            assert_eq!(h.radio.state(), State::Configuring);
            assert!(!h.radio.audio_open());
            assert!(!reply_window.sample_due(now, false));
            continue;
        }
        assert_eq!(h.radio.state(), State::Receiving);
        assert_eq!(reply_window.sample_due(now, true), elapsed <= 42);
        h.bus.0.borrow_mut().registers[0x0c] = match elapsed {
            41 => 2,          // Carrier without the programmed tone.
            42..=46 => 0x402, // Qualified carrier for five milliseconds.
            _ => 0,
        };
        let signal = h
            .radio
            .observe_signaling_for_slot(audio, tone, Slot::A)
            .unwrap();
        reply_window.observed(now, signal.audio_open);
        assert_eq!(signal.audio_open, (42..=46).contains(&elapsed));
        audible |= signal.audio_open;
    }
    assert!(audible);
}
#[test]
fn home_report_carries_only_qualified_dtmf_and_crc_checked_remote_name() {
    use uv98_handheld_ui::render::{DtmfReception, NameReception, RadioState, RadioView};
    use uv98_radio_runtime::Audio;
    use uv98_rf_sequence::{Modulation, RxRequest};

    let bus = Bus::new();
    let mut radio = Runtime::new(bus.clone());
    let cal = Calibration::parse(include_bytes!(
        "../../calibration/tests/fixtures/uv98-plus-stock-1.16.bin"
    ))
    .unwrap();
    let mut now = 0;
    radio.cold_start(&cal, now).unwrap();
    for _ in 0..300 {
        now += 1;
        radio.tick(now, false).unwrap();
        if radio.state() == State::Off {
            break;
        }
    }
    assert!(radio.initialized());
    let tone = 0x1000 | 770;
    let rx = RxRequest {
        frequency_10hz: 14_550_000,
        width: Width::Wide,
        level: 1,
        tone,
        tone_mode: 0,
        option_nibble: 0,
        squelch_delay: 0,
        modulation: Modulation::Fm,
    };
    let audio = Audio {
        modulation: Modulation::Fm,
        gain: 30,
        dac: 8,
        squelch: 1,
        monitor: false,
        tone_required: true,
    };
    radio.receive(&cal, rx, now).unwrap();
    for _ in 0..300 {
        now += 1;
        signaling::advance_receive(&mut radio, || Some(now)).unwrap();
        if radio.state() == State::Receiving {
            break;
        }
    }
    assert_eq!(radio.state(), State::Receiving);
    let slot = Slot::B;
    for _ in 0..48 {
        now += 1;
        radio.tick(now, false).unwrap();
        radio.observe_signaling_for_slot(audio, tone, slot).unwrap();
    }
    assert_eq!(bus.reg(0x3f) & 0x2800, 0x2800);
    let mut report = RadioView {
        state: RadioState::Receiving,
        ..RadioView::OFF
    };
    // Coherent 77*# on B; no new symbol on stale/unrelated IRQ, closed
    // carrier or blocked RX tone. Each new accepted IRQ refreshes the text.
    for (status, cause, flags, expected) in [
        (0x402, 0, 0x0700, ""),      // no event, plausibly speech
        (0x402, 0x0080, 0x0700, ""), // unrelated IRQ; stale decoder nibble
        (0x000, 0x0800, 0x0700, ""), // no carrier
        (0x002, 0x0800, 0x0700, ""), // carrier with no matching tone
        (0x402, 0x0800, 0x0700, "7"),
        (0x402, 0, 0x0700, "7"), // held mark, no new IRQ
        (0x402, 0x0800, 0x0700, "77"),
        (0x402, 0x0800, 0x0e00, "77*"),
        (0x402, 0x0800, 0x0f00, "77*#"),
    ] {
        {
            let mut chip = bus.0.borrow_mut();
            chip.registers[0x0c] = status;
            chip.irq = cause;
            chip.registers[0x0b] = flags;
        }
        now += 80;
        radio.tick(now, false).unwrap();
        radio.observe_signaling_for_slot(audio, tone, slot).unwrap();
        signaling::report_reception(&radio, now, &mut report);
        assert_eq!(report.visible_dtmf(), DtmfReception::new(slot, expected));
        assert_eq!(report.radio_name, None);
    }
    let last_digit = now;
    // A real stock-format payload, not a lookup against our own numeric ID.
    // FSK completion at remote unkey must not depend on live RX audio or RSSI.
    let remote = RadioName::from_payload(*b"R0ABC/P         ").unwrap();
    for valid in [false, true] {
        {
            let mut chip = bus.0.borrow_mut();
            chip.registers[0x0c] = 0;
            chip.registers[0x0b] = if valid { 1 << 4 } else { 0 };
            chip.irq = 1 << 13;
            if valid {
                chip.rx_fifo.extend(remote.fifo_words());
            }
        }
        now += 10;
        radio.tick(now, false).unwrap();
        let signal = radio.observe_signaling_for_slot(audio, tone, slot).unwrap();
        assert!(!signal.audio_open);
        signaling::report_reception(&radio, now, &mut report);
        assert_eq!(
            report.radio_name,
            valid.then_some(NameReception::new(slot, remote))
        );
        assert_eq!(report.visible_dtmf(), DtmfReception::new(slot, "77*#"));
        if !valid {
            now += 1;
            radio.tick(now, false).unwrap();
            radio.observe_signaling_for_slot(audio, tone, slot).unwrap(); // rearm FSK
        }
    }
    signaling::report_reception(&radio, last_digit + 3000, &mut report);
    assert_eq!(report.visible_dtmf(), None);
    assert_eq!(report.radio_name, Some(NameReception::new(slot, remote)));
    signaling::report_reception(&radio, now + 3000, &mut report);
    assert_eq!(report.radio_name, None);
}

#[test]
fn menu_end_ids_survive_power_cycle_and_emit_the_correct_frame_on_each_ptt() {
    use uv98_handheld_ui::controller::{menu_entries, menu_location, MenuEntry, MenuItem, Screen};
    use uv98_handheld_ui::input::InputEvent;
    use uv98_keys::Key;
    use uv98_settings_store::{journal, Error, Settings};
    use uv98_signaling::mdc1200::{Edge, Packet, PttId, UnitId};

    struct Flash([[[u32; 8]; 64]; 2]);
    impl journal::Storage for Flash {
        fn read(&mut self, page: journal::Page, slot: usize) -> Result<[u32; 8], Error> {
            Ok(self.0[page as usize][slot])
        }
        fn program(
            &mut self,
            page: journal::Page,
            slot: usize,
            word: usize,
            value: u32,
        ) -> Result<(), Error> {
            let dst = &mut self.0[page as usize][slot][word];
            assert_eq!(*dst, u32::MAX);
            *dst = value;
            Ok(())
        }
        fn erase(&mut self, page: journal::Page) -> Result<(), Error> {
            self.0[page as usize] = [[u32::MAX; 8]; 64];
            Ok(())
        }
    }

    let bitmap = [0xff; 128];
    let mut flash = Flash([[[u32::MAX; 8]; 64]; 2]);
    {
        let mut ui = Controller::new(&bitmap, 14_550_000);
        for (slot, digits) in [
            (
                Slot::A,
                [Key::Digit1, Key::Digit2, Key::Digit3, Key::Digit4],
            ),
            (
                Slot::B,
                [Key::Digit5, Key::Digit6, Key::Digit7, Key::Digit8],
            ),
        ] {
            ui.select_slot(slot);
            ui.handle(InputEvent::Hold(Key::Exit), &bitmap);
            let tap = |ui: &mut Controller, key| {
                ui.handle(InputEvent::Short(key), &bitmap);
            };
            tap(&mut ui, Key::Menu);
            let (group, index) = menu_location(MenuItem::Mdc);
            let group = group.unwrap();
            let root = menu_entries(None);
            for _ in 0..root.len() {
                if root[ui.view().menu_index as usize] == MenuEntry::Group(group) {
                    break;
                }
                tap(&mut ui, Key::Down);
            }
            tap(&mut ui, Key::Menu);
            for _ in 0..index {
                tap(&mut ui, Key::Down);
            }
            tap(&mut ui, Key::Menu);
            assert_eq!(ui.view().screen, Screen::Mdc);
            for key in [
                Key::Menu,
                Key::Down,
                Key::Down,
                Key::Menu,
                Key::Down,
                Key::Menu,
            ] {
                tap(&mut ui, key);
            }
            for key in digits {
                tap(&mut ui, key);
            }
            tap(&mut ui, Key::Menu);
        }
        let record = Settings {
            name: [0xff; 16],
            roger_enabled: false,
            microphone_gain: Some(16),
            positions: Some(ui.positions()),
            voice_shortcut: None,
            menu: Some(ui.menu_preferences([0, 0])),
        };
        journal::save(&mut flash, record).unwrap();
    }
    let mut restarted = Controller::new(&bitmap, 14_550_000);
    let from_flash = journal::load(&mut flash).unwrap().unwrap();
    assert_eq!(
        restarted.restore_menu_preferences(&from_flash.menu.unwrap()),
        Some([0, 0])
    );
    for (slot, id) in [(Slot::A, 0x1234), (Slot::B, 0x5678)] {
        for hold_ms in [1, 1500] {
            let mut h = Harness::keyed(0);
            h.config = mdc_config(&restarted.view(), slot);
            if hold_ms > 1 {
                h.tick(hold_ms, true, false, None);
            }
            assert_eq!(h.bus.fifo_words(), 0);
            assert!(!h.tick(1, false, true, None).tx_ended);
            h.advance_until_air(false, true);
            let fifo: Vec<u16> = h
                .bus
                .0
                .borrow()
                .writes
                .iter()
                .filter(|w| w.0 == 0x5f)
                .map(|w| w.1)
                .collect();
            let packet = Packet::encode(PttId {
                unit: UnitId::new(id).unwrap(),
                edge: Edge::End,
            });
            assert_eq!(fifo, packet.fifo_words().collect::<Vec<_>>());
            assert!(h.finish_air(200, false, true).tx_ended);
            h.assert_off();
        }
    }
}

#[test]
fn ptt_trace_reports_the_actual_bot_and_name_arm_and_finished_events() {
    let mut h = Harness::keyed(3);
    h.name = RadioName::from_payload(*b"QRST UVWXYZ 0123");
    let started = h.radio.tx_timer().unwrap().start_ms();
    h.foreground.begin_ptt_id_trace(started, h.config, h.name);
    h.tick(1, true, false, None);
    h.advance_until_air(true, false);
    let bot_at = h.now;
    h.finish_air(280, true, false);
    for _ in 0..16 {
        h.step_authorized(true, false);
    }
    h.tick(1, false, true, None);
    h.advance_until_air(false, true);
    let name_at = h.now;
    assert!(h.finish_air(167, false, true).tx_ended);
    assert_eq!(
        h.foreground.take_ptt_id_trace(),
        Some([
            ((bot_at - started) << 16) | 15,
            0,
            ((name_at - started) << 16) | 15
        ])
    );
    assert_eq!(h.foreground.take_ptt_id_trace(), None);
}

#[test]
fn ptt_trace_distinguishes_expected_only_from_an_aborted_on_air_tail() {
    let mut no_air = Harness::keyed(2);
    assert_eq!(no_air.foreground.take_ptt_id_trace(), None);
    let started = no_air.radio.tx_timer().unwrap().start_ms();
    no_air
        .foreground
        .begin_ptt_id_trace(started, no_air.config, None);
    assert!(no_air.tick(1, false, false, None).tx_ended);
    assert_eq!(no_air.foreground.take_ptt_id_trace(), Some([0, 1, 0]));

    let mut aborted = Harness::keyed(2);
    let started = aborted.radio.tx_timer().unwrap().start_ms();
    aborted
        .foreground
        .begin_ptt_id_trace(started, aborted.config, None);
    aborted.tick(1, true, false, None);
    aborted.tick(1, false, true, None);
    aborted.advance_until_air(false, true);
    let arm_at = aborted.now;
    assert!(aborted.tick(1, true, false, None).tx_ended);
    assert_eq!(
        aborted.foreground.take_ptt_id_trace(),
        Some([0, ((arm_at - started) << 16) | 7, 0])
    );
}
