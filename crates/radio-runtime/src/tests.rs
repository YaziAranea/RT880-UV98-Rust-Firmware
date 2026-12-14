extern crate std;
use super::*;
use std::{collections::VecDeque, vec::Vec};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Event {
    Indicators(bool, bool),
    Backlights(bool, bool),
    Read(u8),
    Write(u8, u16),
    Mute(bool),
    Antenna(bool),
    Hf(bool, bool),
}
struct Mock {
    fast: bool,
    words: [u16; 128],
    events: Vec<Event>,
    fail_after: Option<usize>,
    calls: usize,
    mismatch: Option<u8>,
    flip_readback_msb_once: Option<u8>,
    ack_clears_irq: bool,
    pending_irq_cause: u16,
    fifo: VecDeque<u16>,
    fsk_arrives_at_ack: Option<u16>,
    dtmf_after_ack: Option<u8>,
    fsk_arrives_during_drain: bool,
    drop_carrier_on_ack: bool,
    muted: bool,
    hf: bool,
    fail_from: Option<usize>,
    verification_failure: bool,
}
impl Mock {
    fn new() -> Self {
        Self {
            fast: false,
            words: [0; 128],
            events: Vec::new(),
            fail_after: None,
            calls: 0,
            mismatch: None,
            flip_readback_msb_once: None,
            ack_clears_irq: false,
            pending_irq_cause: 0,
            fifo: VecDeque::new(),
            fsk_arrives_at_ack: None,
            dtmf_after_ack: None,
            fsk_arrives_during_drain: false,
            drop_carrier_on_ack: false,
            muted: true,
            hf: false,
            fail_from: None,
            verification_failure: false,
        }
    }
    fn event(&mut self, event: Event) -> Result<(), &'static str> {
        self.events.push(event);
        self.calls += 1;
        if self.fail_after == Some(self.calls)
            || self.fail_from.is_some_and(|first| self.calls >= first)
        {
            Err("injected")
        } else {
            Ok(())
        }
    }
}
impl Io for Mock {
    fn set_sweep_fast(&mut self, enabled: bool) {
        self.fast = enabled;
    }
    type Error = &'static str;
    fn read(&mut self, r: u8) -> Result<u16, Self::Error> {
        let corrupt = self.flip_readback_msb_once == Some(r)
            && matches!(self.events.last(), Some(Event::Write(reg, _)) if *reg == r);
        self.event(Event::Read(r))?;
        if corrupt {
            self.flip_readback_msb_once = None;
            return Ok(self.words[r as usize] ^ 0x8000);
        }
        if r == 0x5f {
            if self.fsk_arrives_during_drain {
                self.fsk_arrives_during_drain = false;
                self.pending_irq_cause |= radio_name::RX_FINISHED_IRQ;
                self.words[0x0c] |= 1;
            }
            return self.fifo.pop_front().ok_or("RX FIFO underflow");
        }
        Ok(self.words[r as usize] ^ u16::from(self.mismatch == Some(r)))
    }
    fn write(&mut self, r: u8, v: u16) -> Result<(), Self::Error> {
        self.event(Event::Write(r, v))?;
        self.words[r as usize] = v;
        if r == 0x59 && v & 0x4000 != 0 {
            self.fifo.clear();
        }
        if self.ack_clears_irq && (r, v) == (0x02, 0) {
            if let Some(status) = self.fsk_arrives_at_ack.take() {
                self.words[0x0b] = status;
                self.pending_irq_cause |= radio_name::RX_FINISHED_IRQ;
            }
            // Acknowledge latches the IRQ flags for the following read.
            self.words[0x02] = core::mem::take(&mut self.pending_irq_cause);
            self.words[0x0c] &= !1;
            if let Some(code) = self.dtmf_after_ack.take() {
                self.pending_irq_cause |= dtmf_rx::DTMF_IRQ;
                self.words[0x0b] = u16::from(code) << 8;
                self.words[0x0c] |= 1;
            }
            if self.drop_carrier_on_ack {
                self.words[0x0c] &= !2;
            }
        }
        Ok(())
    }
    fn mute(&mut self, m: bool) -> Result<(), Self::Error> {
        self.event(Event::Mute(m))?;
        self.muted = m;
        Ok(())
    }
    fn antenna(&mut self, h: bool) -> Result<(), Self::Error> {
        self.event(Event::Antenna(h))
    }
    fn hf_gates(&mut self, h: bool, b: bool) -> Result<(), Self::Error> {
        self.event(Event::Hf(h, b))?;
        self.hf = h;
        Ok(())
    }
    fn indicators(&mut self, rx: bool, tx: bool) -> Result<(), Self::Error> {
        self.event(Event::Indicators(rx, tx))
    }
    fn backlights(&mut self, display: bool, keys: bool) -> Result<(), Self::Error> {
        self.event(Event::Backlights(display, keys))
    }
    fn verify_control(&mut self) -> Result<(), Self::Error> {
        if self.verification_failure {
            Err("control ownership lost")
        } else {
            Ok(())
        }
    }
}
fn cal() -> Calibration<'static> {
    Calibration::parse(include_bytes!(
        "../../calibration/tests/fixtures/uv98-plus-stock-1.16.bin"
    ))
    .unwrap()
}
fn rx() -> RxRequest {
    RxRequest {
        frequency_10hz: 14_550_000,
        width: sequence::Width::Wide,
        level: 1,
        tone: 0,
        tone_mode: 0,
        option_nibble: 0,
        squelch_delay: 10,
        modulation: Modulation::Fm,
    }
}
fn tx() -> TxRequest {
    TxRequest {
        frequency_10hz: 14_550_000,
        width: sequence::Width::Wide,
        tone: 0,
        tone_mode: 0,
        option_nibble: 0,
        power: 0,
        mic_gain: 31,
    }
}
fn pump(r: &mut Runtime<Mock>, now: &mut u32, held: bool) {
    for _ in 0..300 {
        *now = now.wrapping_add(2);
        r.tick(*now, held).unwrap();
        if r.state() != State::Configuring {
            return;
        }
    }
    panic!("bounded plan did not finish");
}
fn ready() -> (Runtime<Mock>, u32) {
    let mut r = Runtime::new(Mock::new());
    let mut now = 0;
    r.cold_start(&cal(), now).unwrap();
    pump(&mut r, &mut now, false);
    assert!(r.initialized());
    r.receive(&cal(), rx(), now).unwrap();
    pump(&mut r, &mut now, false);
    assert_eq!(r.state(), State::Receiving);
    (r, now)
}

#[cfg(feature = "voice-keyer")]
#[test]
fn voice_keyer_gate_touches_only_the_speaker_after_af_is_muted() {
    let (mut radio, mut now) = ready();
    radio.io.events.clear();
    assert!(radio.signaling_keyer_speaker(true).is_err());
    assert!(!radio.io.events.contains(&Event::Mute(false)));
    radio.transmit(&cal(), tx(), now, true).unwrap();
    pump(&mut radio, &mut now, true);
    assert_eq!(radio.state(), State::Transmitting);
    radio.signaling_write(0x47, 0x6040).unwrap();
    let rf_before = radio.io.words;
    assert_ne!(rf_before[0x30] & MIC_ADC, 0);
    radio.io.events.clear();
    radio.signaling_keyer_speaker(true).unwrap();
    radio.signaling_keyer_speaker(false).unwrap();
    assert_eq!(
        &radio.io.events,
        &[Event::Read(0x47), Event::Mute(false), Event::Mute(true)]
    );
    assert_eq!(radio.io.words, rf_before);
    assert_eq!(radio.state(), State::Transmitting);
    radio.tick(now + 1, false).unwrap();
    assert_eq!(radio.state(), State::Off);
    assert!(radio.io.muted);
}

#[cfg(feature = "voice-keyer")]
#[test]
fn voice_keyer_cannot_open_the_speaker_after_ptt_releases_during_setup() {
    let (mut radio, now) = ready();
    radio.transmit(&cal(), tx(), now, true).unwrap();
    assert_eq!(radio.state(), State::Configuring);
    radio.io.events.clear();
    radio.tick(now + 1, false).unwrap();
    assert_eq!(radio.state(), State::Off);
    assert!(radio.signaling_keyer_speaker(true).is_err());
    assert!(!radio.io.events.contains(&Event::Mute(false)));
}

#[test]
fn rx_tone_search_arms_the_detector_with_tx_off_and_restores_the_rx_tone() {
    let (mut radio, now) = ready();
    let request = RxRequest {
        tone: 0x1455,
        level: 0,
        ..rx()
    };
    radio.io.events.clear();
    radio.receive_tone_search(&cal(), request, now).unwrap();
    assert!(matches!(
        radio.read_rx_tone().unwrap_err().reason,
        Error::State
    ));
    // Rejected access during configuration is a failed session. Restart on a fresh radio.
    let (mut radio, mut now) = ready();
    radio.io.events.clear();
    radio.receive_tone_search(&cal(), request, now).unwrap();
    pump(&mut radio, &mut now, false);
    let detector = radio
        .io
        .events
        .iter()
        .position(|e| *e == Event::Write(0x51, 0x0300))
        .unwrap();
    let link = radio
        .io
        .events
        .iter()
        .position(|e| *e == Event::Write(0x30, 0xbff1))
        .unwrap();
    assert!(detector < link);
    assert!(!radio.io.events.iter().any(|e| matches!(
        e, Event::Write(0x30, word) if word & 0x000e != 0
    )));
    assert!(!radio.io.events.iter().any(|e| matches!(
        e, Event::Write(0x36, word) if *word != 0x007f
    )));
    radio.io.words[0x69] = 0x8000;
    radio.io.words[0x68] = 1590;
    assert_eq!(
        radio.read_rx_tone().unwrap(),
        tone_search::Observation::NoCarrier
    );
    radio.io.words[0x0c] = 2;
    assert_eq!(
        radio.read_rx_tone().unwrap(),
        tone_search::Observation::Tone(0x1302)
    );
    radio.io.words[0x69] = 0x0763;
    radio.io.words[0x6a] = 0x0813;
    assert_eq!(
        radio.read_rx_tone().unwrap(),
        tone_search::Observation::Tone(0x2013)
    );
    radio.stop().unwrap();
    assert!(!radio.rx_active_or_starting());
    radio.receive(&cal(), request, now).unwrap();
    assert!(radio.rx_active_or_starting());
    pump(&mut radio, &mut now, false);
    assert!(radio.rx_active_or_starting());
    assert_eq!(radio.io.words[0x51], 0x9041);
    assert_eq!(radio.io.words[0x07], (0x455 * 413 / 200) as u16);
    assert!(matches!(
        radio.read_rx_tone().unwrap_err().reason,
        Error::State
    ));
}
fn assert_off(r: &Runtime<Mock>) {
    assert_eq!(r.io.words[0x33] & 0x0c, 0);
    assert_eq!(r.io.words[0x36], 0x007f);
    assert_eq!(r.io.words[0x30], 0);
    assert!(r.io.muted && !r.io.hf);
}

fn dtmf_ready() -> (Runtime<Mock>, u32) {
    let (mut r, now) = ready();
    r.io.ack_clears_irq = true;
    r.io.words[0x21] = 0x0123;
    r.io.words[0x24] = 0x001e;
    r.io.words[0x3f] = 0x0040;
    r.io.events.clear();
    for _ in 0..17 {
        r.observe_dtmf(audio(), 0).unwrap();
    }
    let coeffs: Vec<_> =
        r.io.events
            .iter()
            .filter_map(|event| match event {
                Event::Write(0x09, word) => Some(*word),
                _ => None,
            })
            .collect();
    assert_eq!(
        coeffs,
        [
            0x006f, 0x106b, 0x2067, 0x3062, 0x4050, 0x5047, 0x603a, 0x702c, 0x8041, 0x9037, 0xa025,
            0xb017, 0xc0e4, 0xd0cb, 0xe0b5, 0xf09f,
        ]
    );
    assert_eq!(r.io.words[0x21], 0x06d8);
    assert_eq!(r.io.words[0x24], 0x8b7e);
    assert_eq!(r.io.words[0x3f], 0x0840);
    (r, now)
}

#[test]
fn stock_name_rx_uses_one_finished_crc_packet_and_keeps_dtmf_live() {
    use uv98_handheld_ui::controller::Slot;

    let (mut radio, mut now) = dtmf_ready();
    let original_mode = radio.io.words[0x58];
    let original_sync = radio.io.words[0x5a];
    radio.io.words[0x0c] = 2;
    while !radio.name_rx.armed() {
        now += 1;
        radio.tick(now, false).unwrap();
        radio
            .observe_signaling_for_slot(audio(), 0, Slot::B)
            .unwrap();
        assert!(now - radio.started < 1000);
    }
    assert_eq!(radio.io.words[0x3f] & 0x2800, 0x2800);
    assert_eq!(radio.io.words[0x59], 0x3028);
    let rearm = |radio: &mut Runtime<Mock>| {
        assert_eq!(radio.io.words[0x59], 0x0028);
        radio
            .observe_signaling_for_slot(audio(), 0, Slot::B)
            .unwrap();
        assert_eq!(radio.io.words[0x59], 0x3028);
    };
    radio.io.ack_clears_irq = true;
    radio.io.words[0x0c] = 3;
    radio.io.words[0x0b] = 0x0110; // Valid-looking stale CRC plus DTMF 1.
    radio.io.pending_irq_cause = dtmf_rx::DTMF_IRQ;
    radio
        .observe_signaling_for_slot(audio(), 0, Slot::B)
        .unwrap();
    assert_eq!(radio.received_dtmf(now), "1");
    assert_eq!(radio.received_radio_name(now), None);

    radio.io.words[0x0c] = 3;
    radio.io.words[0x0b] = 0; // FSK finished, but invalid CRC.
    radio.io.pending_irq_cause = radio_name::RX_FINISHED_IRQ;
    radio
        .observe_signaling_for_slot(audio(), 0, Slot::B)
        .unwrap();
    assert_eq!(radio.received_radio_name(now), None);
    rearm(&mut radio);

    let name_words = [
        0x415a, 0x2051, 0x5820, 0x5230, 0x4142, 0x43ff, 0xffff, 0xffff,
    ];
    // A failed FSK frame arrives between the old CRC read and ACK for DTMF.
    // Its FIFO happens to contain printable text. It must not be displayed.
    radio.io.words[0x0c] = 3;
    radio.io.words[0x0b] = 0x0110;
    radio.io.pending_irq_cause = dtmf_rx::DTMF_IRQ;
    radio.io.fsk_arrives_at_ack = Some(0x0200);
    radio.io.fifo = VecDeque::from(name_words);
    radio.io.events.clear();
    radio
        .observe_signaling_for_slot(audio(), 0, Slot::B)
        .unwrap();
    assert_eq!(radio.received_radio_name(now), None);
    assert_eq!(radio.received_dtmf(now), "12");
    assert!(!radio.io.events.contains(&Event::Read(0x5f)));
    rearm(&mut radio);
    assert!(radio.io.fifo.is_empty());

    for another_irq_during_drain in [true, false] {
        radio.io.words[0x0c] = 1; // Carrier can already have ended.
        radio.io.words[0x0b] = radio_name::CRC_PASS;
        radio.io.pending_irq_cause = radio_name::RX_FINISHED_IRQ;
        radio.io.fifo = VecDeque::from(name_words);
        radio.io.fsk_arrives_during_drain = another_irq_during_drain;
        radio
            .observe_signaling_for_slot(audio(), 0, Slot::B)
            .unwrap();
        assert_eq!(
            radio.received_radio_name(now).is_none(),
            another_irq_during_drain
        );
        rearm(&mut radio);
    }
    let (slot, name) = radio.received_radio_name(now).unwrap();
    assert_eq!(slot, Slot::B);
    assert_eq!(name.as_str(), "AZ QX R0ABC");
    assert!(radio.io.fifo.is_empty());
    assert_eq!(radio.received_radio_name(now + 2999), Some((Slot::B, name)));
    assert_eq!(radio.received_radio_name(now + 3000), None);

    radio
        .observe_signaling_for_slot(audio(), 0, Slot::A)
        .unwrap();
    assert_eq!(radio.io.words[0x3f] & 0x2000, 0);
    assert_eq!(radio.io.words[0x58], original_mode);
    assert_eq!(radio.io.words[0x5a], original_sync);
    assert_eq!(radio.received_radio_name(now), None);
}

#[test]
fn dtmf_rx_updates_audio_before_warmup_and_arming() {
    let (mut r, now) = ready();
    r.io.ack_clears_irq = true;
    r.io.words[0x0c] = 2;
    r.io.events.clear();
    r.observe_dtmf(audio(), 0).unwrap();
    let unmute =
        r.io.events
            .iter()
            .position(|op| *op == Event::Mute(false))
            .unwrap();
    let coefficient =
        r.io.events
            .iter()
            .position(|op| *op == Event::Write(0x09, 0x006f))
            .unwrap();
    assert!(unmute < coefficient);

    for _ in 1..16 {
        r.observe_dtmf(audio(), 0).unwrap();
    }
    // Close the audio then open it on the observation that arms the decoder.
    r.io.words[0x0c] = 0;
    r.observe(audio(), 0).unwrap();
    r.io.words[0x0c] = 3;
    r.io.words[0x0b] = 0x1100;
    r.io.pending_irq_cause = 0x0800;
    r.io.events.clear();
    r.observe_dtmf(audio(), 0).unwrap();
    let unmute =
        r.io.events
            .iter()
            .position(|op| *op == Event::Mute(false))
            .unwrap();
    let enable =
        r.io.events
            .iter()
            .position(|op| *op == Event::Write(0x24, 0x8b7e))
            .unwrap();
    assert!(unmute < enable);
    assert!(!r.io.events.contains(&Event::Read(0x02)));
    assert_eq!(r.received_dtmf(now), "");
}

#[test]
fn dtmf_irq_arriving_after_ack_does_not_replace_the_previous_digit() {
    for combined in [false, true] {
        let (mut r, now) = dtmf_ready();
        let observe = |r: &mut Runtime<Mock>| {
            if combined {
                r.observe_signaling_for_slot(audio(), 0, uv98_handheld_ui::controller::Slot::A)
            } else {
                r.observe_dtmf(audio(), 0)
            }
            .unwrap();
        };
        for _ in 0..32 {
            observe(&mut r);
        }
        r.io.words[0x0c] = 3;
        r.io.words[0x0b] = 0x0100;
        r.io.pending_irq_cause = dtmf_rx::DTMF_IRQ;
        r.io.dtmf_after_ack = Some(2);
        observe(&mut r);
        observe(&mut r);
        assert_eq!(r.received_dtmf(now), "12");
    }
}

#[test]
fn dtmf_pending_irq_preserves_qualified_css_digit_without_opening_audio() {
    let (mut r, mut now) = dtmf_ready();
    let tone = 0x1302;
    r.io.words[0x0c] = 0x0402;
    assert!(r.observe_dtmf(audio(), tone).unwrap().audio_open);

    now += 1;
    r.tick(now, false).unwrap();
    r.io.words[0x0c] = 0x0403;
    r.io.words[0x0b] = 0x0100;
    r.io.pending_irq_cause = dtmf_rx::DTMF_IRQ;
    r.io.dtmf_after_ack = Some(2);
    let result = r.observe_dtmf(audio(), tone).unwrap();
    assert!(!result.audio_open, "do not loosen the audio gate");
    assert_eq!(r.received_dtmf(now), "1");

    now += 1;
    r.tick(now, false).unwrap();
    assert!(r.observe_dtmf(audio(), tone).unwrap().audio_open);
    assert_eq!(r.received_dtmf(now), "12");

    now += 1;
    r.tick(now, false).unwrap();
    // A CSS loss bit still disqualifies a latched digit with carrier present.
    r.io.words[0x0c] = 0x1403;
    r.io.words[0x0b] = 0x0300;
    r.io.pending_irq_cause = dtmf_rx::DTMF_IRQ;
    r.io.dtmf_after_ack = Some(4);
    assert!(!r.observe_dtmf(audio(), tone).unwrap().audio_open);
    assert_eq!(r.received_dtmf(now), "12");
    assert!(!r.observe_dtmf(audio(), tone).unwrap().audio_open);
    assert_eq!(r.received_dtmf(now), "12");

    #[cfg(feature = "rx-signaling-trace")]
    {
        assert!(r.take_rx_signaling_activity());
        assert!(!r.take_rx_signaling_activity());
        assert_eq!(r.take_rx_signaling_counts(), Some([0x0002_0002, 0]));
        assert_eq!(r.take_rx_signaling_counts(), None);
    }
}

#[test]
fn dtmf_rx_requires_the_dtmf_irq_cause_and_repeats_distinct_digits() {
    let (mut r, mut now) = dtmf_ready();
    for (status, cause, decoder, text) in [
        (0x0002, 0x0000, 0x1100, ""),  // stale REG0B, no IRQ
        (0x0003, 0x0080, 0x1100, ""),  // unrelated IRQ, stale valid-looking code
        (0x0001, 0x0800, 0x1100, ""),  // DTMF cause but no carrier at either read
        (0x0003, 0x0800, 0x0100, "1"), // bit 12 of REG0B is unnecessary
        (0x0002, 0x0000, 0x1100, "1"), // same latched symbol, no new IRQ
        (0x0003, 0x0800, 0x0100, "11"),
        (0x0003, 0x0800, 0x0f00, "11#"),
    ] {
        now += 90;
        r.tick(now, false).unwrap();
        r.io.words[0x0c] = status;
        r.io.words[0x0b] = decoder;
        r.io.pending_irq_cause = cause;
        r.io.events.clear();
        r.observe_dtmf(audio(), 0).unwrap();
        assert_eq!(r.received_dtmf(now), text);
        if status & 1 != 0 {
            assert_eq!(
                &r.io.events[..4],
                &[
                    Event::Read(0x0c),
                    Event::Read(0x0b),
                    Event::Write(0x02, 0),
                    Event::Read(0x02),
                ]
            );
            if cause & 0x0800 != 0 {
                assert_eq!(&r.io.events[4..6], &[Event::Read(0x0b), Event::Read(0x0c)]);
            } else {
                assert!(!r.io.events[4..].contains(&Event::Read(0x0b)));
                assert_eq!(r.io.events[4], Event::Read(0x0c));
            }
        }
    }
    let timeout = uv98_signaling::dtmf_rx::DISPLAY_MS;
    assert_eq!(r.received_dtmf(now + timeout - 1), "11#");
    assert_eq!(r.received_dtmf(now + timeout), "");
}

#[test]
fn dtmf_validated_edge_accepts_real_hardware_events_without_bypassing_css() {
    let (mut r, mut now) = dtmf_ready();
    let mut run = |audio, raw_tone, reg0c, code, cause, drop_after, expected: &str| {
        now += 1;
        r.tick(now, false).unwrap();
        r.io.words[0x0c] = reg0c;
        r.io.words[0x0b] = code;
        r.io.pending_irq_cause = cause;
        r.io.drop_carrier_on_ack = drop_after;
        r.observe_dtmf(audio, raw_tone).unwrap();
        assert_eq!(r.received_dtmf(now), expected);
    };
    let unlocked = Audio {
        squelch: 0,
        ..audio()
    };
    let monitor = Audio {
        monitor: true,
        ..audio()
    };
    let dtmf = dtmf_rx::DTMF_IRQ;
    run(audio(), 0, 1, 0x1700, dtmf, false, "");
    run(unlocked, 0, 1, 0x0700, dtmf, false, "");
    run(unlocked, 0, 1, 0x1700, 0x0040, false, "");
    run(unlocked, 0, 1, 0x1700, dtmf, false, "7");
    run(monitor, 0, 1, 0x1700, dtmf, false, "77");
    run(monitor, 0x1302, 1, 0x1800, dtmf, false, "77");
    run(audio(), 0x1302, 3, 0x1800, dtmf, true, "77");
    run(audio(), 0x1302, 0x0403, 0x1e00, dtmf, true, "77*");
}

#[test]
fn dtmf_rx_keeps_the_last_digit_when_carrier_drops_during_acknowledgement() {
    let (mut r, now) = dtmf_ready();
    r.io.words[0x0c] = 2;
    assert!(r.observe_dtmf(audio(), 0).unwrap().audio_open);

    r.io.words[0x0c] = 3;
    r.io.words[0x0b] = 0x0f00;
    r.io.pending_irq_cause = 0x0800;
    r.io.drop_carrier_on_ack = true;
    let result = r.observe_dtmf(audio(), 0).unwrap();
    assert!(!result.audio_open);
    assert_eq!(result.status_0c & 2, 0);
    assert_eq!(r.received_dtmf(now), "#");
}

#[test]
fn dtmf_rx_same_frequency_slot_switch_drops_old_digits_and_pending_irq() {
    use uv98_handheld_ui::controller::Slot;
    let (mut r, now) = dtmf_ready();
    r.observe_dtmf_for_slot(audio(), 0, Slot::A).unwrap();
    r.io.words[0x0c] = 3;
    r.io.words[0x0b] = 0x0100;
    r.io.pending_irq_cause = 0x0800;
    r.observe_dtmf_for_slot(audio(), 0, Slot::A).unwrap();
    assert_eq!(r.received_dtmf(now), "1");
    assert_eq!(r.received_dtmf_slot(), Some(Slot::A));
    // A second event was latched while A still owned this same-frequency RX.
    r.io.words[0x0c] = 3;
    r.io.pending_irq_cause = 0x0800;
    r.observe_dtmf_for_slot(audio(), 0, Slot::B).unwrap();
    assert_eq!(r.state(), State::Receiving);
    assert_eq!(r.received_dtmf(now), "");
    assert_eq!(r.received_dtmf_slot(), Some(Slot::B));
    r.io.words[0x0c] = 3;
    r.io.words[0x0b] = 0x0200;
    r.io.pending_irq_cause = 0x0800;
    r.observe_dtmf_for_slot(audio(), 0, Slot::B).unwrap();
    assert_eq!(r.received_dtmf(now), "2");
    r.observe(audio(), 0).unwrap();
    assert_eq!(r.received_dtmf_slot(), None);
}

#[test]
fn dtmf_rx_restores_decoder_before_tx_and_clears_on_retune() {
    let (mut r, mut now) = dtmf_ready();
    r.io.words[0x0c] = 3;
    r.io.words[0x0b] = 0x1200;
    r.io.pending_irq_cause = 0x0800;
    r.observe_dtmf(audio(), 0).unwrap();
    assert_eq!(r.received_dtmf(now), "2");

    r.transmit(&cal(), tx(), now, true).unwrap();
    assert_eq!(r.received_dtmf(now), "");
    assert_eq!(r.io.words[0x21], 0x0123);
    assert_eq!(r.io.words[0x24], 0x001e);
    assert_eq!(r.io.words[0x3f], 0x0040);
    pump(&mut r, &mut now, true);
    assert_eq!(r.state(), State::Transmitting);
    now += 1;
    assert!(r.tick(now, false).unwrap().tx_ended);
    assert_off(&r);

    r.receive(&cal(), rx(), now).unwrap();
    pump(&mut r, &mut now, false);
    r.observe_dtmf(audio(), 0).unwrap();
    assert_eq!(r.io.words[0x24], 0x8b7e);
    r.io.words[0x0c] = 3;
    r.io.words[0x0b] = 0x1300;
    r.io.pending_irq_cause = 0x0800;
    r.observe_dtmf(audio(), 0).unwrap();
    assert_eq!(r.received_dtmf(now), "3");
    r.receive(&cal(), rx(), now).unwrap();
    pump(&mut r, &mut now, false);
    r.observe_dtmf(audio(), 0).unwrap();
    assert_eq!(r.received_dtmf(now), "");
}

#[test]
fn dtmf_rx_restores_decoder_when_fm_observation_is_disabled() {
    let (mut r, now) = dtmf_ready();
    r.io.words[0x0c] = 3;
    r.io.words[0x0b] = 0x1400;
    r.io.pending_irq_cause = 0x0800;
    r.observe_dtmf(audio(), 0).unwrap();
    assert_eq!(r.received_dtmf(now), "4");
    r.observe_dtmf(
        Audio {
            modulation: Modulation::Am,
            ..audio()
        },
        0,
    )
    .unwrap();
    assert_eq!(r.io.words[0x21], 0x0123);
    assert_eq!(r.io.words[0x24], 0x001e);
    assert_eq!(r.io.words[0x3f], 0x0040);
    assert_eq!(r.received_dtmf(now), "");
}
#[test]
fn cold_start_rejects_one_bad_first_bit_before_receive() {
    for (register, expected) in [(0x33, 0), (0x36, 0x007f), (0x30, 0)] {
        let mut r = Runtime::new(Mock::new());
        r.io.flip_readback_msb_once = Some(register);
        r.cold_start(&cal(), 0).unwrap();
        let fault = (1..=8)
            .find_map(|now| r.tick(now, false).err())
            .expect("a single wrong MSB must abort cold initialization");
        assert_eq!(
            fault.reason,
            Error::Readback {
                register,
                expected,
                observed: expected ^ 0x8000
            }
        );
        assert!(fault.cleanup_attempted);
        assert_eq!(fault.cleanup_failures, 0);
        assert_eq!(r.state(), State::Failed);
        assert!(!r.initialized());
        assert_off(&r);
    }
}

#[test]
fn cold_rx_tx_release_round_trip() {
    let (mut r, mut now) = ready();
    r.transmit(&cal(), tx(), now, true).unwrap();
    pump(&mut r, &mut now, true);
    assert_eq!(r.state(), State::Transmitting);
    assert_eq!(r.io.words[0x33] & 0x0c, 8);
    assert_ne!(r.io.words[0x36] & 0x80, 0);
    let p = r.tick(now + 1, false).unwrap();
    assert!(p.tx_ended && !p.tx_timed_out);
    assert_off(&r);
    r.receive(&cal(), rx(), now + 2).unwrap();
    now += 2;
    pump(&mut r, &mut now, false);
    assert_eq!(r.state(), State::Receiving);
}

#[test]
fn cb_pseudo_am_release_restores_nominal_am_registers_and_unkeys_pa() {
    use uv98_handheld_ui::{
        cb::{CbChannel, CbGrid},
        controller::{Controller, Mode},
    };
    for grid in [CbGrid::Cept, CbGrid::Zeros] {
        let mut cb = CbChannel::default();
        cb.grid = grid;
        let nominal = cb.frequency_10hz();
        let mut view = Controller::new(&[255; 128], nominal).view();
        view.mode = Mode::Vfo;
        view.cb = Some(cb);
        view.vfo_10hz = nominal;
        let profile = policy::profile(
            view,
            None,
            policy::Settings {
                squelch: 1,
                mic_gain: 31,
                fm_volume: [58, 15],
                am_volume: [50, 12],
                squelch_delay: 10,
            },
            policy::Overrides::default(),
        )
        .unwrap();
        let receive = profile.receive.unwrap();
        let transmit = profile.transmit.unwrap();
        let (mut radio, mut now) = ready();
        radio.stop().unwrap();
        radio.receive(&cal(), receive, now).unwrap();
        pump(&mut radio, &mut now, false);
        let original = (
            radio.io.words[0x38],
            radio.io.words[0x39],
            radio.io.words[0x47],
        );
        radio.transmit(&cal(), transmit, now, true).unwrap();
        pump(&mut radio, &mut now, true);
        assert_eq!(radio.state(), State::Transmitting);
        let expected = sequence::sweep::QualifiedRange::new(
            &cal(),
            nominal + 200,
            nominal + 200,
            nominal + 200,
            1250,
        )
        .unwrap()
        .origin_words();
        assert_eq!((radio.io.words[0x38], radio.io.words[0x39]), expected);
        let result = radio.tick(now + 1, false).unwrap();
        assert!(result.tx_ended && !result.tx_timed_out);
        assert_off(&radio);
        radio.receive(&cal(), receive, now + 2).unwrap();
        now += 2;
        pump(&mut radio, &mut now, false);
        assert_eq!(radio.state(), State::Receiving);
        assert_eq!(
            (
                radio.io.words[0x38],
                radio.io.words[0x39],
                radio.io.words[0x47]
            ),
            original
        );
        assert_eq!(receive.frequency_10hz, nominal);
        assert_eq!(receive.modulation, Modulation::Am);
    }
}

#[test]
fn signaling_access_requires_live_tx_and_cannot_change_rf_registers() {
    let (mut r, mut now) = ready();
    assert!(r.signaling_write(0x70, 0).is_err());
    assert_eq!(r.state(), State::Receiving);
    r.transmit(&cal(), tx(), now, true).unwrap();
    pump(&mut r, &mut now, true);
    let rf = [
        r.io.words[0x30],
        r.io.words[0x33],
        r.io.words[0x36],
        r.io.words[0x38],
        r.io.words[0x39],
    ];
    r.signaling_write(0x71, 10324).unwrap();
    assert_eq!(r.signaling_read(0x71), Ok(10324));
    assert_eq!(
        rf,
        [
            r.io.words[0x30],
            r.io.words[0x33],
            r.io.words[0x36],
            r.io.words[0x38],
            r.io.words[0x39]
        ]
    );
    r.signaling_microphone(false).unwrap();
    assert_eq!(r.io.words[0x30], rf[0] & !4);
    assert_eq!(r.io.words[0x30] & 2, rf[0] & 2); // TX DSP remains enabled.
    r.signaling_microphone(true).unwrap();
    assert_eq!(r.io.words[0x30], rf[0]);
    let fault = r.signaling_write(0x36, 0xffff).unwrap_err();
    assert!(fault.cleanup_attempted);
    assert_off(&r);
}

#[test]
fn signaling_failed_readback_unkeys_instead_of_continuing_tones() {
    let (mut r, mut now) = ready();
    r.transmit(&cal(), tx(), now, true).unwrap();
    pump(&mut r, &mut now, true);
    r.io.mismatch = Some(0x70);
    assert!(matches!(
        r.signaling_write(0x70, 0x9c00).unwrap_err().reason,
        Error::Readback { register: 0x70, .. }
    ));
    assert_eq!(r.state(), State::Failed);
    assert_off(&r);
}

#[test]
fn interrupted_signaling_does_not_leave_tone2_in_receive() {
    for exit in 0..3 {
        let (mut r, mut now) = ready();
        r.transmit(&cal(), tx(), now, true).unwrap();
        pump(&mut r, &mut now, true);
        let baseline50 = r.io.words[0x50];
        r.signaling_microphone(false).unwrap();
        r.signaling_write(0x70, 0xd3d3).unwrap();
        r.signaling_write(0x50, baseline50 | 0x8000).unwrap();
        match exit {
            0 => r.stop().unwrap(),
            1 => {
                assert!(r.tick(now + TX_TIMEOUT_MS + 1, true).unwrap().tx_timed_out);
            }
            _ => {
                assert!(r.tick(now - 1, true).is_err());
            }
        }
        assert_off(&r);
        assert_eq!(r.io.words[0x70] & 0x8080, 0);
        assert_eq!(r.io.words[0x50], baseline50 & !0x8000);
        if exit == 0 {
            r.receive(&cal(), rx(), now + 1).unwrap();
            now += 1;
            pump(&mut r, &mut now, false);
            assert_eq!(r.state(), State::Receiving);
            assert_eq!(r.io.words[0x70] & 0x8080, 0);
        }
    }
}

#[test]
fn modulation_cleanup_failure_still_attempts_each_independent_off_request() {
    for offset in [8, 9] {
        let (mut r, mut now) = ready();
        r.transmit(&cal(), tx(), now, true).unwrap();
        pump(&mut r, &mut now, true);
        let before50 = r.io.words[0x50];
        let before70 = r.io.words[0x70];
        r.signaling_write(0x70, 0xd3d3).unwrap();
        r.signaling_write(0x50, before50 | 0x8000).unwrap();
        let event_start = r.io.events.len();
        r.io.fail_after = Some(r.io.calls + offset);
        let fault = r.stop().unwrap_err();
        assert_eq!(fault.cleanup_failures, 0x80);
        let events = &r.io.events[event_start..];
        assert_eq!(&events[..7], &OFF_REQUESTS);
        assert_eq!(
            &events[7..],
            &[
                Event::Write(0x70, before70 & !0x8080),
                Event::Write(0x50, before50 & !0x8000)
            ]
        );
        assert_off(&r);
    }
}

#[test]
fn cb_vhf_uhf_and_800_path_follow_each_frequency_without_stale_relay_cache() {
    let (mut r, mut now) = ready();
    for (frequency, mask, relay) in [
        (2_713_500, 0x0001, true),
        (14_550_000, 0x0010, false),
        (85_000_000, 0x0002, true),
        (43_350_000, 0x0020, false),
        (2_713_500, 0x0001, true),
    ] {
        let start = r.io.events.len();
        r.receive(
            &cal(),
            RxRequest {
                frequency_10hz: frequency,
                ..rx()
            },
            now,
        )
        .unwrap();
        pump(&mut r, &mut now, false);
        assert_eq!(r.state(), State::Receiving);
        assert_eq!(r.io.words[0x33] & 0x003f, mask);
        assert_eq!(r.io.words[0x36], 0x007f);
        assert!(!r.io.hf);
        assert_eq!(
            r.io.events[start..]
                .iter()
                .filter_map(|event| match event {
                    Event::Antenna(high) => Some(*high),
                    _ => None,
                })
                .last(),
            Some(relay)
        );
    }
    // The stock factory table has no 800.000 MHz entry. Never retain the
    // previous 27 MHz plan while pretending the gap was tuned successfully.
    assert!(r
        .receive(
            &cal(),
            RxRequest {
                frequency_10hz: 80_000_000,
                ..rx()
            },
            now
        )
        .is_err());
}
#[test]
fn ptt_release_cancels_every_prefix_without_later_enable() {
    for prefix in 0..100 {
        let (mut r, mut now) = ready();
        r.transmit(&cal(), tx(), now, true).unwrap();
        for _ in 0..prefix {
            now += 2;
            r.tick(now, true).unwrap();
        }
        now += 2;
        let p = r.tick(now, false).unwrap();
        assert!(p.tx_ended);
        assert_off(&r);
        let writes = r.io.events.len();
        for _ in 0..10 {
            now += 2;
            r.tick(now, false).unwrap();
        }
        assert_eq!(r.io.events.len(), writes);
    }
}
#[test]
fn timeout_equality_unkeys_and_needs_explicit_new_start() {
    let (mut r, mut now) = ready();
    let start = now;
    r.transmit(&cal(), tx(), now, true).unwrap();
    pump(&mut r, &mut now, true);
    assert_eq!(
        r.tick(start + TX_TIMEOUT_MS - 1, true).unwrap().state,
        State::Transmitting
    );
    assert!(r.tick(start + TX_TIMEOUT_MS, true).unwrap().tx_timed_out);
    assert_off(&r);
    assert_eq!(
        r.tick(start + TX_TIMEOUT_MS + 1, true).unwrap().state,
        State::Off
    );
}
#[test]
fn operator_timer_counts_down_and_unkeys_at_the_selected_limit() {
    for (requested, limit) in [
        (10_000, 10_000),
        (20_000, 20_000),
        (30_000, 30_000),
        (60_000, 30_000),
        (600_000, 30_000),
    ] {
        let (mut r, mut now) = ready();
        let start = now;
        r.transmit_with_mdc_limit(
            &cal(),
            tx(),
            now,
            true,
            mdc1200::Config::default(),
            requested,
        )
        .unwrap();
        let timer = r.tx_timer().unwrap();
        assert_eq!(timer.remaining_seconds(start), (limit / 1000) as u16);
        assert_eq!(
            timer.remaining_seconds(start + 1000),
            (limit / 1000 - 1) as u16
        );
        assert_eq!(timer.remaining_ms(start.wrapping_sub(1)), 0);
        pump(&mut r, &mut now, true);
        let before = start + limit - 1;
        assert_eq!(timer.remaining_seconds(before), 1);
        assert_eq!(r.tick(before, true).unwrap().state, State::Transmitting);
        assert_eq!(timer.remaining_seconds(before + 1), 0);
        let stopped = r.tick(before + 1, true).unwrap();
        assert!(stopped.tx_ended && stopped.tx_timed_out);
        assert_off(&r);
        assert!(r.tx_timer().is_none());
        assert_eq!(r.tick(before + 2, true).unwrap().state, State::Off);
    }
}

fn synthetic_low_calibration(high: u8, low: u8) -> [u8; uv98_calibration::BLOCK_LEN] {
    use uv98_calibration::{BAND_COUNT, BAND_LEN, BLOCK_LEN, GENERAL_LEN, MARKER, TABLE_LEN};
    let mut bytes = [0; BLOCK_LEN];
    bytes[0] = MARKER;
    for band in 0..BAND_COUNT {
        // Public layout: offset-binary zero, then separate raw PA drive
        // tables at band+16 and band+32. These are NOT measured power values.
        let base = GENERAL_LEN + band * BAND_LEN;
        bytes[base..base + 2].copy_from_slice(&0x8000u16.to_le_bytes());
        bytes[base + 16..base + 16 + TABLE_LEN].fill(high);
        bytes[base + 32..base + 32 + TABLE_LEN].fill(low);
    }
    bytes
}

fn extended_request(seconds: u16) -> tx_policy::LowManualTimer {
    tx_policy::LowManualTimer {
        request: tx(),
        fallback_ms: TX_TIMEOUT_MS,
        seconds,
    }
}

#[test]
fn only_a_verified_low_plan_can_extend_across_old_and_new_deadlines() {
    let bytes = synthetic_low_calibration(42, 12);
    let cal = Calibration::parse(&bytes).unwrap();
    for (requested_seconds, actual_seconds, wraps) in [(60, 60, false), (601, 600, true)] {
        let (mut radio, mut now) = ready();
        if wraps {
            now = u32::MAX - 20;
            radio.last_now = Some(now);
        }
        let start = now;
        radio
            .transmit_low_manual(
                &cal,
                extended_request(requested_seconds),
                now,
                true,
                mdc1200::Config::default(),
            )
            .unwrap();
        assert_eq!(radio.tx_timer().unwrap().remaining_seconds(now), 30);
        pump(&mut radio, &mut now, true);
        assert_eq!(radio.state(), State::Transmitting);
        let timer = radio.tx_timer().unwrap();
        assert_eq!(timer.remaining_seconds(start), actual_seconds);
        assert_eq!(timer.remaining_ms(start.wrapping_sub(1)), 0);
        assert_eq!(timer.legacy_remaining_ms(start.wrapping_add(29_999)), 1);
        assert!(!timer.needs_physical_hold(start.wrapping_add(29_999)));
        assert_eq!(
            radio.tick(start.wrapping_add(29_999), true).unwrap().state,
            State::Transmitting
        );
        assert!(timer.needs_physical_hold(start.wrapping_add(30_000)));
        assert_eq!(timer.legacy_remaining_ms(start.wrapping_add(30_000)), 0);
        assert_eq!(
            radio
                .tick_with_physical_hold(start.wrapping_add(30_000), true, true)
                .unwrap()
                .state,
            State::Transmitting
        );
        let deadline = u32::from(actual_seconds) * 1_000;
        assert_eq!(
            radio
                .tick_with_physical_hold(start.wrapping_add(deadline - 1), true, true)
                .unwrap()
                .state,
            State::Transmitting
        );
        let stopped = radio
            .tick_with_physical_hold(start.wrapping_add(deadline), true, true)
            .unwrap();
        assert!(stopped.tx_ended && stopped.tx_timed_out);
        assert_off(&radio);
        assert_eq!(
            radio
                .tick_with_physical_hold(start.wrapping_add(deadline + 1), true, true)
                .unwrap()
                .state,
            State::Off
        );
    }
}

#[test]
fn extended_tx_never_accepts_tail_hold_or_a_changed_pa_word() {
    let bytes = synthetic_low_calibration(42, 12);
    let cal = Calibration::parse(&bytes).unwrap();
    for (elapsed, request_held, physical, corrupt) in [
        (500, false, false, false),
        (30_000, true, false, false),
        (30_001, true, true, true),
    ] {
        let (mut radio, mut now) = ready();
        let start = now;
        radio
            .transmit_low_manual(
                &cal,
                extended_request(60),
                now,
                true,
                mdc1200::Config::default(),
            )
            .unwrap();
        pump(&mut radio, &mut now, true);
        if corrupt {
            radio.io.words[0x36] ^= 0x0400;
        }
        let result = radio.tick_with_physical_hold(start + elapsed, request_held, physical);
        if corrupt {
            let fault = result.unwrap_err();
            assert!(matches!(
                fault.reason,
                Error::Readback { register: 0x36, .. }
            ));
            assert!(fault.cleanup_attempted);
        } else {
            assert!(result.unwrap().tx_ended);
        }
        assert_off(&radio);
    }
}

#[test]
fn aliased_wrapped_or_disabled_low_codes_use_only_the_old_timer() {
    for (high, low) in [(12, 12), (64, 12), (42, 0)] {
        let bytes = synthetic_low_calibration(high, low);
        let cal = Calibration::parse(&bytes).unwrap();
        let (mut radio, mut now) = ready();
        let start = now;
        radio
            .transmit_low_manual(
                &cal,
                extended_request(60),
                now,
                true,
                mdc1200::Config::default(),
            )
            .unwrap();
        pump(&mut radio, &mut now, true);
        assert_eq!(radio.tx_timer().unwrap().remaining_seconds(start), 30);
        assert!(
            radio
                .tick_with_physical_hold(start + 30_000, true, true)
                .unwrap()
                .tx_timed_out
        );
        assert_off(&radio);
    }
}

#[test]
fn operator_expiry_precedes_any_pending_tx_enable() {
    let (mut r, now) = ready();
    r.transmit_with_mdc_limit(&cal(), tx(), now, true, mdc1200::Config::default(), 10_000)
        .unwrap();
    let before = r.io.events.len();
    let poll = r.tick(now + 10_000, true).unwrap();
    assert!(poll.tx_ended && poll.tx_timed_out);
    assert_eq!(
        &r.io.events[before..before + OFF_REQUESTS.len()],
        &OFF_REQUESTS
    );
    assert_off(&r);
}

#[test]
fn every_io_failure_is_terminal_and_attempts_all_off_requests() {
    for point in 1..100 {
        let (mut r, mut now) = ready();
        r.transmit(&cal(), tx(), now, true).unwrap();
        r.io.fail_after = Some(r.io.calls + point);
        let mut failed = false;
        for _ in 0..150 {
            now += 2;
            if r.tick(now, true).is_err() {
                failed = true;
                break;
            }
        }
        if failed {
            assert_eq!(r.state(), State::Failed);
            assert_off(&r);
            let count = r.io.events.len();
            assert!(r.tick(now + 1, true).is_err());
            assert_eq!(count, r.io.events.len());
        }
    }
}
#[test]
fn wrong_frequency_readback_and_backwards_clock_fail_closed() {
    let (mut r, mut now) = ready();
    r.io.mismatch = Some(0x38);
    r.transmit(&cal(), tx(), now, true).unwrap();
    for _ in 0..100 {
        now += 2;
        if r.tick(now, true).is_err() {
            break;
        }
    }
    assert_eq!(r.state(), State::Failed);
    assert_off(&r);
    let (mut r, now) = ready();
    assert!(r.tick(now - 1, false).is_err());
    assert_off(&r);
}
#[test]
fn unknown_tone_does_not_open_audio_but_monitor_does() {
    let (mut r, _) = ready();
    r.io.words[0x0c] = 2;
    r.io.words[0x67] = 511;
    let mut a = Audio {
        modulation: Modulation::Am,
        gain: 50,
        dac: 12,
        squelch: 1,
        monitor: false,
        tone_required: true,
    };
    assert!(!r.signal(a, None).unwrap().audio_open);
    a.monitor = true;
    assert!(r.signal(a, None).unwrap().audio_open);
    assert_eq!(r.io.words[0x47], 0x6740);
    a.monitor = false;
    assert!(!r.signal(a, Some(false)).unwrap().audio_open);
    assert!(r.io.muted);
}

#[test]
fn hardware_observation_acks_pending_irq_but_never_opens_on_stale_tone() {
    let (mut r, _) = ready();
    r.io.words[0x0c] = 0x403; // SQL+CT flag, IRQ remains pending in this mock.
    let before = r.io.events.len();
    let result = r.observe(audio(), 0x1375).unwrap();
    assert!(!result.audio_open);
    assert_eq!(
        &r.io.events[before..before + 4],
        &[
            Event::Read(0x0c),
            Event::Read(0x0b),
            Event::Write(0x02, 0),
            Event::Read(0x0c)
        ]
    );
    r.io.words[0x0c] = 0x402;
    assert!(r.observe(audio(), 0x1375).unwrap().audio_open);
    r.io.words[0x0c] = 0x802; // loss flag overrides accepted CT.
    assert!(!r.observe(audio(), 0x1375).unwrap().audio_open);
}

#[test]
fn am_observation_applies_stock_gain_update_and_retune_resets_history() {
    let (mut r, mut now) = ready();
    let mut a = audio();
    a.modulation = Modulation::Am;
    r.io.words[0x67] = 200;
    r.io.words[0x0c] = 2;
    let expected = sequence::am_agc::State::new().sample(200).unwrap();
    r.observe(a, 0).unwrap();
    assert_eq!(r.am_agc, expected.state);
    assert_eq!(r.io.words[0x13], expected.register13);
    r.stop().unwrap();
    r.receive(&cal(), rx(), now).unwrap();
    pump(&mut r, &mut now, false);
    assert_eq!(r.am_agc, sequence::am_agc::State::new());
}

#[test]
fn am_unchanged_gain_skips_only_write_not_fresh_samples_or_state_updates() {
    let (mut r, mut now) = ready();
    let mut a = audio();
    a.modulation = Modulation::Am;
    r.io.words[0x67] = 142;
    r.io.words[0x0c] = 2;
    r.observe(a, 0).unwrap();
    r.io.events.clear();
    let expected = r.am_agc.sample(142).unwrap();
    r.observe(a, 0).unwrap();
    assert_eq!(r.am_agc, expected.state);
    assert_eq!(r.io.events, [Event::Read(0x0c), Event::Read(0x67)]);
    r.stop().unwrap();
    r.receive(&cal(), rx(), now).unwrap();
    pump(&mut r, &mut now, false);
    assert_eq!(r.am_gain_word, None);
    r.io.events.clear();
    r.observe(a, 0).unwrap();
    assert!(r
        .io
        .events
        .contains(&Event::Write(0x13, expected.register13)));
}

#[test]
fn configuration_bursts_respect_delay_and_release_before_next_operation() {
    let (mut r, mut now) = ready();
    r.transmit(&cal(), tx(), now, true).unwrap();
    for _ in 0..64 {
        if r.configuration_step_ready(now) {
            r.tick(now, true).unwrap();
        } else {
            break;
        }
    }
    assert_eq!(r.state(), State::Configuring);
    assert!(r.wait.is_some());
    assert!(!r.configuration_step_ready(now));
    r.io.events.clear();
    // Release must stop even while a delay is still pending.
    assert!(r.tick(now, false).unwrap().tx_ended);
    assert_eq!(r.state(), State::Off);
    assert_eq!(r.io.words[0x36], 0x007f);
    assert_eq!(r.io.words[0x33], 0);
    assert_eq!(r.io.words[0x30], 0);
    now += 10;
    assert!(!r.configuration_step_ready(now));
}

fn scope_pass(r: &mut Runtime<Mock>, scope: &mut scope::Scope, now: &mut u32) -> scope::Completion {
    *now = now.wrapping_add(5);
    r.tick(*now, false).unwrap();
    scope.step(r, &cal(), || *now).unwrap()
}

#[test]
fn scope_read_to_tune_removes_one_foreground_turn_per_bin_without_changing_samples() {
    use uv98_spectrum::{compact::Plot, Window};

    fn frame(points: usize, foreground_ms: u32, batched: bool) -> Plot {
        let (mut radio, mut now) = ready();
        let original = rx();
        let calibration = cal();
        let step = 1_250;
        let window =
            Window::centered(original.frequency_10hz, (points as u32 - 1) * step, step).unwrap();
        let mut scope = scope::Scope::new();
        scope
            .start_window(&radio, &calibration, original, window, now)
            .unwrap();
        let mut read_count = 0;
        let mut tuned_at = None;
        for _ in 0..1_400 {
            now += foreground_ms;
            radio.io.events.clear();
            radio.io.words[0x67] = 120 + (read_count as u16 * 7) % 101;
            radio.tick(now, false).unwrap();
            if batched {
                scope
                    .step_pass(&mut radio, &calibration, || now, || scope::NextTune::Quiet)
                    .unwrap();
            } else {
                scope.step(&mut radio, &calibration, || now).unwrap();
            }
            for event in &radio.io.events {
                match event {
                    Event::Write(0x30, 0xbff1) if radio.state() == State::Sweeping => {
                        tuned_at = Some(now);
                    }
                    Event::Read(0x67) => {
                        assert!(now - tuned_at.take().unwrap() >= sweep::SETTLE_MS);
                        read_count += 1;
                    }
                    _ => {}
                }
            }
            if scope.completed_plot().sweep == 1 {
                assert_eq!(read_count, points);
                return *scope.completed_plot();
            }
        }
        panic!("complete sweep never reached the waterfall");
    }

    for foreground_ms in [1, 2, 3] {
        for points in [5, 21, 81] {
            let old = frame(points, foreground_ms, false);
            let new = frame(points, foreground_ms, true);
            let sample_ms = sweep::SETTLE_MS.div_ceil(foreground_ms) * foreground_ms;
            assert_eq!(u32::from(new.elapsed_ms), points as u32 * sample_ms);
            assert_eq!(
                u32::from(old.elapsed_ms - new.elapsed_ms),
                (points as u32 - 1) * foreground_ms
            );
            assert_eq!(
                Plot {
                    elapsed_ms: old.elapsed_ms,
                    ..new
                },
                old
            );
        }
    }
}

#[test]
fn scope_fresh_press_between_read_and_tune_restores_original_even_after_release() {
    use uv98_spectrum::compact::{Event as SweepEvent, StopReason};

    let (mut radio, mut now) = ready();
    let calibration = cal();
    let mut scope = scope::Scope::new();
    scope.start(&radio, &calibration, rx(), 1_250, now).unwrap();
    for _ in 0..140 {
        now += 2;
        radio.io.events.clear();
        radio.tick(now, false).unwrap();
        let mut observed = false;
        assert_eq!(
            scope
                .step_pass(
                    &mut radio,
                    &calibration,
                    || now,
                    || {
                        observed = true;
                        scope::NextTune::Ptt
                    }
                )
                .unwrap(),
            scope::Completion::None
        );
        if observed {
            assert!(radio.io.events.contains(&Event::Read(0x67)));
            assert!(!radio
                .io
                .events
                .iter()
                .any(|event| matches!(event, Event::Write(0x38, _))));
            assert_eq!(radio.state(), State::Configuring);
            assert_eq!(
                scope.state(),
                uv98_spectrum::compact::State::Restoring(StopReason::Ptt)
            );
            now += 1;
            scope.event(now, SweepEvent::Ptt(false));
            let restored =
                (0..200).find_map(|_| match scope_pass(&mut radio, &mut scope, &mut now) {
                    scope::Completion::None => None,
                    completion => Some(completion),
                });
            assert_eq!(
                restored,
                Some(scope::Completion::Restored {
                    request: rx(),
                    reason: StopReason::Ptt,
                })
            );
            assert_eq!(radio.state(), State::Receiving);
            return;
        }
    }
    panic!("post-read PTT guard not reached");
}

#[test]
fn scope_busy_input_defers_next_bin_and_a_held_peak_stops_followup_tunes() {
    use uv98_spectrum::{compact::State as ScopeState, Window};

    let (mut radio, mut now) = ready();
    let calibration = cal();
    let mut scope = scope::Scope::new();
    let window = Window::centered(rx().frequency_10hz, 5_000, 1_250).unwrap();
    scope
        .start_window(&radio, &calibration, rx(), window, now)
        .unwrap();
    scope.set_trigger(Some(24), true);
    let mut guard_calls = 0;
    for _ in 0..140 {
        now += 2;
        radio.io.events.clear();
        radio.io.words[0x67] = if scope.plot().fresh(2) { 120 } else { 180 };
        radio.tick(now, false).unwrap();
        let before = guard_calls;
        scope
            .step_pass(
                &mut radio,
                &calibration,
                || now,
                || {
                    guard_calls += 1;
                    if guard_calls == 1 {
                        scope::NextTune::Yield
                    } else {
                        scope::NextTune::Quiet
                    }
                },
            )
            .unwrap();
        if before == 0 && guard_calls == 1 {
            assert_eq!(scope.state(), ScopeState::Tuning);
            assert!(radio.io.events.contains(&Event::Read(0x67)));
            assert!(!radio
                .io
                .events
                .iter()
                .any(|event| matches!(event, Event::Write(0x38, _))));
        }
        if scope.completed_plot().held_bin.is_some() {
            assert_eq!(guard_calls, window.len() - 1);
            assert_eq!(scope.state(), ScopeState::SweepComplete);
            assert!(radio.io.events.contains(&Event::Read(0x67)));
            assert!(!radio
                .io
                .events
                .iter()
                .any(|event| matches!(event, Event::Write(0x38, _))));
            return;
        }
    }
    panic!("first complete sweep did not hold its peak");
}

#[test]
fn scope_actual_samples_two_sweeps_and_full_original_receive_restore() {
    let (mut r, mut now) = ready();
    let mut scope = scope::Scope::new();
    let original_filter = r.io.words[0x43];
    scope.start(&r, &cal(), rx(), 1250, now).unwrap();
    for pass in 1..=2 {
        r.io.words[0x67] = 163 + pass as u16 * 10;
        let previous = *scope.completed_plot();
        for _ in 0..1200 {
            scope_pass(&mut r, &mut scope, &mut now);
            if scope.completed_plot().sweep == pass {
                break;
            }
            assert_eq!(
                *scope.completed_plot(),
                previous,
                "partial sweep leaked to UI"
            );
        }
        let frame = scope.completed_plot();
        assert_eq!(frame.sweep, pass);
        for index in 0..81 {
            assert!(frame.fresh(index));
            assert_eq!(frame.latest[index], 163 + pass as u16 * 10);
            assert_eq!(frame.peaks[index], 163 + pass as u16 * 10);
        }
    }
    assert_eq!(r.state(), State::Sweeping);
    assert!(r.io.muted);
    scope.event(now, uv98_spectrum::compact::Event::Stop);
    let mut restored = false;
    for _ in 0..200 {
        if let scope::Completion::Restored { request, .. } =
            scope_pass(&mut r, &mut scope, &mut now)
        {
            assert_eq!(request, rx());
            restored = true;
            break;
        }
    }
    assert!(restored && !scope.active());
    assert_eq!(r.state(), State::Receiving);
    assert_eq!(r.io.words[0x43], original_filter);
    let expected = sequence::sweep::QualifiedRange::new(
        &cal(),
        rx().frequency_10hz,
        rx().frequency_10hz,
        rx().frequency_10hz,
        1250,
    )
    .unwrap()
    .origin_words();
    assert_eq!((r.io.words[0x38], r.io.words[0x39]), expected);
    assert_eq!(r.io.words[0x36], 0x007f);
    assert_eq!(r.io.words[0x33] & 0x0c, 0);
}

#[test]
fn scope_holds_a_peak_without_retuning_and_resumes_past_the_same_carrier() {
    let (mut radio, mut now) = ready();
    let mut scope = scope::Scope::new();
    scope.start(&radio, &cal(), rx(), 1_250, now).unwrap();
    scope.set_trigger(Some(24), true);
    let range = scope.window().unwrap().range();
    let peak = range.frequency_10hz(24).unwrap();
    let peak_words = sequence::sweep::QualifiedRange::new(&cal(), peak, peak, peak, 1_250)
        .unwrap()
        .origin_words();

    for sweep in 1..=4 {
        if sweep == 3 {
            scope.set_trigger(Some(24), false);
        }
        for _ in 0..1200 {
            radio.io.words[0x67] = if (radio.io.words[0x38], radio.io.words[0x39]) == peak_words {
                220
            } else {
                163
            };
            scope_pass(&mut radio, &mut scope, &mut now);
            if scope.completed_plot().sweep == sweep {
                break;
            }
        }
        assert_eq!(scope.completed_plot().sweep, sweep);
        assert!(scope.completed_plot().elapsed_ms > 0);
        assert_eq!(scope.completed_plot().latest[24], 220);
        if sweep == 1 {
            assert_eq!(scope.completed_plot().held_bin, Some(24));
            radio.io.events.clear();
            for _ in 0..50 {
                scope_pass(&mut radio, &mut scope, &mut now);
            }
            assert!(
                radio.io.events.is_empty(),
                "holding must not advance the sweep"
            );
            scope.resume();
        } else {
            assert_eq!(scope.completed_plot().held_bin, None);
            if sweep >= 3 {
                assert_eq!(scope.completed_plot().trigger_bin, Some(24));
            }
        }
    }

    scope.event(now, uv98_spectrum::compact::Event::Stop);
    for _ in 0..200 {
        if let scope::Completion::Restored { request, .. } =
            scope_pass(&mut radio, &mut scope, &mut now)
        {
            assert_eq!(request, rx());
            assert_eq!(radio.state(), State::Receiving);
            return;
        }
    }
    panic!("original RX was not restored");
}

#[test]
fn scope_autolisten_publishes_only_fresh_receive_samples_on_the_confirmed_bin() {
    use uv98_handheld_ui::controller::SpectrumModulation;
    use uv98_spectrum::compact::StopReason;

    let (mut radio, mut now) = ready();
    let mut scope = scope::Scope::new();
    let window = uv98_spectrum::Window::centered(rx().frequency_10hz, 5_000, 1_250).unwrap();
    scope
        .start_window(&radio, &cal(), rx(), window, now)
        .unwrap();
    scope.set_trigger(Some(24), true);
    let bin = 1;
    let frequency = window.range().frequency_10hz(usize::from(bin)).unwrap();
    let peak_words =
        sequence::sweep::QualifiedRange::new(&cal(), frequency, frequency, frequency, 1_250)
            .unwrap()
            .origin_words();
    for _ in 0..150 {
        radio.io.words[0x67] = if (radio.io.words[0x38], radio.io.words[0x39]) == peak_words {
            220
        } else {
            163
        };
        scope_pass(&mut radio, &mut scope, &mut now);
        if scope.completed_plot().sweep == 1 {
            break;
        }
    }
    let wide = *scope.completed_plot();
    assert_eq!(wide.sweep, 1);
    assert_eq!(wide.held_bin, Some(bin));
    scope.observe_listen_rssi(now, frequency, 300);
    assert_eq!(*scope.completed_plot(), wide, "trigger is not a listen ACK");

    assert!(scope.listen_bin(now, bin, SpectrumModulation::Auto));
    let selected = (0..200)
        .find_map(|_| match scope_pass(&mut radio, &mut scope, &mut now) {
            scope::Completion::Restored { request, reason } => {
                assert_eq!(reason, StopReason::Accepted { index: bin });
                Some(request)
            }
            scope::Completion::None => None,
        })
        .expect("selected RX restored");
    assert_eq!(selected.frequency_10hz, frequency);
    assert!(scope.begin_listen(now, true));
    scope.observe_listen_rssi(now, rx().frequency_10hz, 300);
    scope.observe_listen_rssi(now, frequency, 512);
    assert_eq!(scope.completed_plot().held_sample, None);

    let mut monitor = audio();
    monitor.monitor = true;
    monitor.squelch = 0;
    radio.io.words[0x0c] = 2;
    radio.io.words[0x67] = 300;
    let signal = radio.observe(monitor, 0).unwrap();
    assert!(signal.audio_open);
    scope.observe_listen_rssi(now, selected.frequency_10hz, signal.rssi);
    let first = scope.completed_plot().held_sample.unwrap();
    assert_eq!((first.sequence.get(), first.bin, first.raw), (1, bin, 300));

    let cadence = scope::LISTEN_SAMPLE_INTERVAL_MS;
    for (elapsed, raw, number, published) in [
        (cadence - 1, 150, 1, 300),
        (cadence, 320, 2, 320),
        (cadence * 2, 320, 3, 320),
    ] {
        let at = now + elapsed;
        radio.io.events.clear();
        radio.tick(at, false).unwrap();
        assert_eq!(
            scope.step(&mut radio, &cal(), || at).unwrap(),
            scope::Completion::None
        );
        radio.io.words[0x67] = raw;
        let signal = radio.observe(monitor, 0).unwrap();
        scope.observe_listen_rssi(at, selected.frequency_10hz, signal.rssi);
        let sample = scope.completed_plot().held_sample.unwrap();
        assert_eq!(
            (sample.sequence.get(), sample.bin, sample.raw),
            (number, bin, published)
        );
        assert_eq!(radio.io.events, [Event::Read(0x0c), Event::Read(0x67)]);
        assert!(!radio.io.muted);
    }
    let mut after = *scope.completed_plot();
    assert_eq!(after.held_sample.take().unwrap().sequence.get(), 3);
    assert_eq!(after, wide);

    let expired_at = now + scope::LISTEN_TIMEOUT_MS;
    scope.observe_listen_rssi(expired_at, selected.frequency_10hz, 350);
    assert_eq!(
        scope.completed_plot().held_sample.unwrap().sequence.get(),
        3
    );
    assert_eq!(
        scope.end_listen(&mut radio, &cal(), expired_at).unwrap(),
        None
    );
    assert!(scope.listen_restoring());
    scope.observe_listen_rssi(expired_at + cadence, selected.frequency_10hz, 350);
    assert_eq!(*scope.completed_plot(), wide);
}

#[test]
fn scope_ptt_cancels_every_initial_prefix_and_requires_release_for_restart() {
    for prefix in 0..100 {
        let (mut r, mut now) = ready();
        let mut scope = scope::Scope::new();
        scope.start(&r, &cal(), rx(), 1250, now).unwrap();
        for _ in 0..prefix {
            scope_pass(&mut r, &mut scope, &mut now);
        }
        scope.event(now, uv98_spectrum::compact::Event::Ptt(true));
        let mut restored = false;
        for _ in 0..200 {
            if let scope::Completion::Restored { request, reason } =
                scope_pass(&mut r, &mut scope, &mut now)
            {
                assert_eq!(request, rx());
                assert_eq!(reason, uv98_spectrum::compact::StopReason::Ptt);
                restored = true;
                break;
            }
        }
        assert!(restored);
        assert_eq!(r.state(), State::Receiving);
        assert_eq!(r.io.words[0x36], 0x007f);
        assert_eq!(r.io.words[0x33] & 0x0c, 0);
        assert!(matches!(
            scope.start(&r, &cal(), rx(), 1250, now),
            Err(scope::StartError::Protocol(
                uv98_spectrum::compact::StartError::PttHeld
            ))
        ));
        scope.event(now, uv98_spectrum::compact::Event::Ptt(false));
        scope.start(&r, &cal(), rx(), 1250, now).unwrap();
    }
}

#[test]
fn scope_exit_reports_the_exact_original_request_not_just_a_frequency() {
    let (mut r, mut now) = ready();
    let mut original = rx();
    original.frequency_10hz = 43_297_500;
    original.width = sequence::Width::Narrow;
    original.tone = 0x2013;
    original.tone_mode = 1;
    original.option_nibble = 1;
    original.level = 3;
    r.receive(&cal(), original, now).unwrap();
    pump(&mut r, &mut now, false);
    assert_eq!(r.state(), State::Receiving);
    let mut scope = scope::Scope::new();
    scope.start(&r, &cal(), original, 1250, now).unwrap();
    for _ in 0..150 {
        scope_pass(&mut r, &mut scope, &mut now);
        if scope.plot().valid(2) {
            break;
        }
    }
    let mut completion = None;
    scope.event(now, uv98_spectrum::compact::Event::Stop);
    for _ in 0..200 {
        let result = scope_pass(&mut r, &mut scope, &mut now);
        if matches!(result, scope::Completion::Restored { .. }) {
            completion = Some(result);
            break;
        }
    }
    assert_eq!(
        completion,
        Some(scope::Completion::Restored {
            request: original,
            reason: uv98_spectrum::compact::StopReason::Exit,
        })
    );
    assert!(!scope.active());
    assert_eq!(r.state(), State::Receiving);
    // The reported request describes what the runtime acknowledged, so caching
    // it is safe only when ordinary policy still wants these exact fields.
    assert!(policy::restored_current(Some(policy_profile(original)), original).is_some());
    let mut changed = original;
    changed.tone = 0;
    assert!(policy::restored_current(Some(policy_profile(original)), changed).is_none());
}

fn policy_profile(receive: RxRequest) -> policy::Profile {
    policy::Profile {
        receive: Some(receive),
        transmit: None,
        audio: Audio {
            modulation: receive.modulation,
            gain: 1,
            dac: 1,
            squelch: receive.level,
            monitor: false,
            tone_required: receive.tone != 0,
        },
        frequency: receive.frequency_10hz,
        route: 4,
        power: 0,
    }
}

#[test]
fn scope_explicit_window_is_validated_before_any_receiver_work() {
    use uv98_spectrum::{Window, WindowError};
    let (r, now) = ready();
    let mut scope = scope::Scope::new();
    let original = rx();
    assert_eq!(
        scope.start_window(
            &r,
            &cal(),
            original,
            Window::centered(original.frequency_10hz + 250_000, 1_000_000, 12_500).unwrap(),
            now
        ),
        Err(scope::StartError::CenterMismatch)
    );
    assert_eq!(
        Window::centered(original.frequency_10hz, 20_000, 12_500),
        Err(WindowError::TooNarrow)
    );
    assert_eq!(
        Window::centered(original.frequency_10hz + 2_000_000, 4_000_000, 2_500),
        Err(WindowError::TooWide)
    );
    let window = Window::centered(original.frequency_10hz, 500_000, 12_500).unwrap();
    scope
        .start_window(&r, &cal(), original, window, now)
        .unwrap();
    assert_eq!(scope.window(), Some(window));
    assert_eq!(scope.range().unwrap().len(), 41);
    assert_eq!(
        scope.range().unwrap().frequency_10hz(20),
        Some(original.frequency_10hz)
    );
}

#[test]
fn codex_scope_identical_window_restart_invalidates_previous_publication() {
    use crate::spectrum_flow::{bind_bin, PublishedWindow, SelectionError};
    use uv98_spectrum::Window;

    let (mut radio, mut now) = ready();
    let mut scope = scope::Scope::new();
    let window = Window::centered(rx().frequency_10hz, 100_000, 1250).unwrap();
    scope
        .start_window(&radio, &cal(), rx(), window, now)
        .unwrap();
    for _ in 0..200 {
        scope_pass(&mut radio, &mut scope, &mut now);
        if scope.plot().valid(0) {
            break;
        }
    }
    assert!(scope.plot().valid(0));
    let published = PublishedWindow {
        generation: scope.generation(),
        start_10hz: window.start_10hz(),
        step_10hz: window.step_10hz(),
        len: window.len() as u8,
    };
    scope.event(now, uv98_spectrum::compact::Event::Stop);
    let mut restored = false;
    for _ in 0..200 {
        if matches!(
            scope_pass(&mut radio, &mut scope, &mut now),
            scope::Completion::Restored { .. }
        ) {
            restored = true;
            break;
        }
    }
    assert!(restored);
    scope.discard();
    scope
        .start_window(&radio, &cal(), rx(), window, now)
        .unwrap();
    assert_ne!(scope.generation(), published.generation);
    assert_eq!(
        bind_bin(Some(published), scope.window(), scope.generation(), 0),
        Err(SelectionError::StaleWindow),
        "same frequencies do not make the previous session's measurement current"
    );
    assert!(!scope.plot().valid(0));
}

#[test]
fn codex_scope_refused_start_preserves_current_window_identity_and_receiver() {
    use uv98_spectrum::Window;

    let (radio, now) = ready();
    let mut scope = scope::Scope::new();
    let window = Window::centered(rx().frequency_10hz, 100_000, 1250).unwrap();
    let wrong_center = Window::centered(rx().frequency_10hz + 1250, 100_000, 1250).unwrap();
    let events = radio.io.events.len();
    assert_eq!(
        scope.start_window(&radio, &cal(), rx(), wrong_center, now),
        Err(scope::StartError::CenterMismatch)
    );
    assert_eq!(scope.generation(), 0);
    assert_eq!(scope.window(), None);
    scope
        .start_window(&radio, &cal(), rx(), window, now)
        .unwrap();
    let generation = scope.generation();
    assert_eq!(
        scope.start_window(&radio, &cal(), rx(), wrong_center, now),
        Err(scope::StartError::Busy)
    );
    assert_eq!(scope.generation(), generation);
    assert_eq!(scope.window(), Some(window));
    assert_eq!(radio.io.events.len(), events);
    assert_eq!(radio.state(), State::Receiving);
}

#[test]
fn delayed_accept_cannot_complete_a_newer_intent_or_bin() {
    use crate::spectrum_flow::{self, Action, Intent};
    let (mut r, mut now) = ready();
    let mut scope = scope::Scope::new();
    scope.start(&r, &cal(), rx(), 1250, now).unwrap();
    for _ in 0..150 {
        scope_pass(&mut r, &mut scope, &mut now);
        if scope.plot().valid(2) && scope.plot().valid(5) {
            break;
        }
    }
    assert!(scope.plot().valid(2) && scope.plot().valid(5));
    assert!(scope.can_accept_bin_action());
    scope.event(now, uv98_spectrum::compact::Event::Accept { index: 2 });
    assert!(
        !scope.can_accept_bin_action(),
        "an accept during Restoring must be refused by the coordinator"
    );
    assert!(!scope.can_restart());
    // A newer UI intent for bin 5 arrives before the restore ACK for bin 2.
    scope.event(now, uv98_spectrum::compact::Event::Accept { index: 5 });
    let mut reason = None;
    for _ in 0..200 {
        if let scope::Completion::Restored { reason: r, .. } =
            scope_pass(&mut r, &mut scope, &mut now)
        {
            reason = Some(r);
            break;
        }
    }
    let reason = reason.expect("old restore completes");
    assert_eq!(
        reason,
        uv98_spectrum::compact::StopReason::Accepted { index: 2 }
    );
    assert_eq!(
        spectrum_flow::completion(Some(Intent::Listen(5)), reason),
        Action::Finish,
        "new bin must not be completed by the old restore"
    );
    assert_eq!(
        spectrum_flow::completion(Some(Intent::AcceptVfo(5)), reason),
        Action::Finish
    );
    assert_eq!(
        spectrum_flow::completion(Some(Intent::Listen(2)), reason),
        Action::BeginListen,
        "only the confirmed bin may complete"
    );
}

#[test]
fn scope_refuses_window_crossing_route_before_touching_receiver() {
    use uv98_spectrum::Window;
    let (r, now) = ready();
    let mut scope = scope::Scope::new();
    let mut outside = rx();
    outside.frequency_10hz = 66_000_000;
    let window = Window::centered(66_000_000, 200_000, 2_500).unwrap();
    assert!(matches!(
        scope.start_window(&r, &cal(), outside, window, now),
        Err(scope::StartError::Qualification(_))
    ));
    assert!(!scope.active());
    assert_eq!(scope.range(), None);
}

#[test]
fn scope_temporary_listen_returns_exact_original_then_discard_removes_stale_window() {
    use uv98_handheld_ui::controller::SpectrumModulation;

    let (mut r, mut now) = ready();
    let mut scope = scope::Scope::new();
    scope.start(&r, &cal(), rx(), 1250, now).unwrap();
    assert!(!scope.begin_listen(now, false), "sweep is not restored yet");
    for _ in 0..150 {
        scope_pass(&mut r, &mut scope, &mut now);
        if scope.plot().valid(3) {
            break;
        }
    }
    assert!(scope.listen_bin(now, 3, SpectrumModulation::Am));
    let mut selected = None;
    for _ in 0..200 {
        if let scope::Completion::Restored { request, .. } =
            scope_pass(&mut r, &mut scope, &mut now)
        {
            selected = Some(request);
            break;
        }
    }
    let selected = selected.expect("selected RX restored");
    assert_eq!(
        selected.frequency_10hz,
        scope.range().unwrap().frequency_10hz(3).unwrap()
    );
    assert_eq!(selected.modulation, Modulation::Am);
    assert!(scope.begin_listen(now, false));
    assert!(scope.listening() && scope.active());
    assert_eq!(scope.listen_due(now, true), None);
    assert_eq!(scope.listen_due(now + 14_999, true), None);
    assert_eq!(
        scope.listen_due(now + 15_000, true),
        Some(spectrum_flow::AfterListen::Resume)
    );

    // Manual Listen can accept a measured bin before the first wide sweep.
    let mut monitor = audio();
    monitor.modulation = selected.modulation;
    monitor.monitor = true;
    r.io.words[0x67] = 221;
    let signal = r.observe(monitor, 0).unwrap();
    scope.observe_listen_rssi(now, selected.frequency_10hz, signal.rssi);
    let plot = scope.completed_plot();
    let sample = plot.held_sample.unwrap();
    assert_eq!((plot.sweep, plot.held_bin), (0, None));
    assert_eq!((sample.sequence.get(), sample.bin, sample.raw), (1, 3, 221));

    assert_eq!(scope.end_listen(&mut r, &cal(), now).unwrap(), None);
    assert!(scope.listen_restoring());
    pump(&mut r, &mut now, false);
    assert_eq!(
        scope.end_listen(&mut r, &cal(), now).unwrap(),
        Some(rx()),
        "listen must return the exact original receive plan"
    );
    assert!(!scope.active());
    assert_eq!(r.state(), State::Receiving);

    // A refused new window must not resurrect this finished session's data.
    scope.discard();
    assert_eq!(scope.range(), None);
    assert_eq!(scope.window(), None);
    assert!(!scope.plot().valid(0));
    assert!(!scope.active());
}

fn measure_interleaved_window(
    radio: &mut Runtime<Mock>,
    scope: &mut scope::Scope,
    now: &mut u32,
    levels: [u16; 5],
) {
    let range = scope.range().unwrap();
    let words: [(u16, u16); 5] = core::array::from_fn(|bin| {
        let frequency = range.frequency_10hz(bin).unwrap();
        sequence::sweep::QualifiedRange::new(&cal(), frequency, frequency, frequency, 1_250)
            .unwrap()
            .origin_words()
    });
    let previous = scope.completed_plot().sweep;
    for _ in 0..200 {
        let tuned = (radio.io.words[0x38], radio.io.words[0x39]);
        radio.io.words[0x67] = words
            .iter()
            .position(|&bin| bin == tuned)
            .map_or(160, |bin| levels[bin]);
        scope_pass(radio, scope, now);
        if scope.completed_plot().sweep != previous {
            assert_eq!(scope.completed_plot().sweep, previous + 1);
            assert_eq!(&scope.completed_plot().latest[..levels.len()], &levels);
            assert!((0..levels.len()).all(|bin| scope.completed_plot().fresh(bin)));
            assert!(scope.completed_plot().held_sample.is_none());
            return;
        }
    }
    panic!("fresh full sweep did not complete");
}

#[test]
fn scope_interleaved_prefers_a_sustained_bin_across_real_sweeps() {
    use crate::spectrum_flow::AfterListen;
    use uv98_handheld_ui::controller::SpectrumModulation;
    use uv98_spectrum::compact::{Event as ScopeEvent, StopReason};

    let (mut radio, mut now) = ready();
    let mut scope = scope::Scope::new();
    let window = uv98_spectrum::Window::centered(rx().frequency_10hz, 5_000, 1_250).unwrap();
    scope
        .start_window(&radio, &cal(), rx(), window, now)
        .unwrap();
    scope.set_trigger(Some(24), true);
    let generation = scope.generation();

    for (cycle, (levels, bin)) in [
        ([160, 240, 160, 160, 160], 1),
        ([160, 220, 160, 260, 160], 1),
        ([160, 210, 160, 270, 160], 1),
        ([160, 160, 160, 265, 160], 3),
    ]
    .into_iter()
    .enumerate()
    {
        if cycle == 2 {
            scope.event(now, ScopeEvent::ClearPeaks);
        }
        measure_interleaved_window(&mut radio, &mut scope, &mut now, levels);
        if cycle == 1 {
            assert_eq!(scope.completed_plot().peaks[1], 240);
        }
        if cycle == 2 {
            assert_eq!(scope.completed_plot().peaks[1], 210);
        }
        assert_eq!(scope.completed_plot().held_bin, Some(bin));
        assert!(scope.listen_bin(now, bin, SpectrumModulation::Auto));
        let selected = (0..200)
            .find_map(|_| match scope_pass(&mut radio, &mut scope, &mut now) {
                scope::Completion::Restored { request, reason } => {
                    assert_eq!(reason, StopReason::Accepted { index: bin });
                    Some(request)
                }
                scope::Completion::None => None,
            })
            .expect("selected frequency restored");
        assert_eq!(
            selected.frequency_10hz,
            window.range().frequency_10hz(bin.into()).unwrap()
        );
        assert!(scope.begin_listen(now, true));
        scope.observe_listen_rssi(now, selected.frequency_10hz, 200);
        assert_eq!(scope.completed_plot().held_sample.unwrap().bin, bin);
        assert_eq!(scope.listen_due(now.wrapping_add(999), true), None);
        assert_eq!(scope.listen_due(now.wrapping_add(1_000), false), None);
        now = now.wrapping_add(1_000);
        assert_eq!(scope.listen_due(now, true), Some(AfterListen::Refresh(bin)));
        assert_eq!(scope.end_listen(&mut radio, &cal(), now).unwrap(), None);
        assert!(scope.restart_held_window(now, bin, false).is_err());
        pump(&mut radio, &mut now, false);
        assert_eq!(
            scope.end_listen(&mut radio, &cal(), now).unwrap(),
            Some(rx())
        );
        let previous = *scope.completed_plot();
        scope.restart_held_window(now, bin, false).unwrap();
        assert_eq!(scope.generation(), generation);
        assert_eq!(scope.completed_plot().sweep, previous.sweep);
        assert_eq!(scope.completed_plot().latest, previous.latest);
        assert!(scope.completed_plot().held_bin.is_none());
        assert!(scope.completed_plot().held_sample.is_none());
    }

    // Key 0 during the refresh skips the preferred carrier rather than
    // waiting for the next handoff to claim it again.
    scope.resume();
    measure_interleaved_window(&mut radio, &mut scope, &mut now, [160, 225, 160, 265, 160]);
    assert_eq!(scope.completed_plot().held_bin, Some(1));

    // PTT at the end of the refresh restores the original plan.
    scope.event(now, ScopeEvent::Ptt(true));
    let stopped = (0..200).find_map(|_| match scope_pass(&mut radio, &mut scope, &mut now) {
        scope::Completion::Restored { request, reason } => Some((request, reason)),
        scope::Completion::None => None,
    });
    assert_eq!(stopped, Some((rx(), StopReason::Ptt)));
    assert!(!scope.active());
}

#[test]
fn scope_skips_a_pending_peak_after_confirmed_original_restore() {
    use uv98_handheld_ui::controller::SpectrumModulation;
    use uv98_spectrum::compact::{Event as ScopeEvent, StopReason};

    let (mut radio, mut now) = ready();
    let mut scope = scope::Scope::new();
    let window = uv98_spectrum::Window::centered(rx().frequency_10hz, 5_000, 1_250).unwrap();
    scope
        .start_window(&radio, &cal(), rx(), window, now)
        .unwrap();
    scope.set_trigger(Some(24), true);
    let levels = [160, 245, 160, 215, 160];
    measure_interleaved_window(&mut radio, &mut scope, &mut now, levels);
    assert_eq!(scope.completed_plot().held_bin, Some(1));
    assert!(scope.listen_bin(now, 1, SpectrumModulation::Auto));
    assert_eq!(
        scope_pass(&mut radio, &mut scope, &mut now),
        scope::Completion::None
    );
    scope.event(now, ScopeEvent::Stop);
    assert!(scope.restart_held_window(now, 1, true).is_err());
    let stopped = (0..200).find_map(|_| match scope_pass(&mut radio, &mut scope, &mut now) {
        scope::Completion::Restored { request, reason } => Some((request, reason)),
        scope::Completion::None => None,
    });
    assert_eq!(stopped, Some((rx(), StopReason::Exit)));
    scope.restart_held_window(now, 1, true).unwrap();
    measure_interleaved_window(&mut radio, &mut scope, &mut now, levels);
    assert_eq!(scope.completed_plot().held_bin, Some(3));
    #[cfg(feature = "rf-profile")]
    {
        scope.set_trigger(None, false);
        assert!(scope.completed_plot().held_bin.is_none());
        assert!(!scope.continuous_pass());
    }
}

#[test]
fn scope_manual_listen_skips_the_confirmed_bin_not_the_trigger_peak() {
    use uv98_handheld_ui::controller::SpectrumModulation;
    use uv98_spectrum::compact::StopReason;

    let (mut radio, mut now) = ready();
    let mut scope = scope::Scope::new();
    let window = uv98_spectrum::Window::centered(rx().frequency_10hz, 5_000, 1_250).unwrap();
    scope
        .start_window(&radio, &cal(), rx(), window, now)
        .unwrap();
    scope.set_trigger(Some(24), true);
    measure_interleaved_window(&mut radio, &mut scope, &mut now, [160, 245, 160, 215, 160]);
    assert_eq!(scope.completed_plot().held_bin, Some(1));
    assert!(scope.listen_bin(now, 3, SpectrumModulation::Auto));
    assert!((0..200).any(|_| matches!(
        scope_pass(&mut radio, &mut scope, &mut now),
        scope::Completion::Restored {
            reason: StopReason::Accepted { index: 3 },
            ..
        }
    )));
    assert!(scope.begin_listen(now, false));
    assert_eq!(scope.listened_bin(), Some(3));
    assert_eq!(scope.end_listen(&mut radio, &cal(), now).unwrap(), None);
    pump(&mut radio, &mut now, false);
    let skip = scope.listened_bin().unwrap();
    assert_eq!(
        scope.end_listen(&mut radio, &cal(), now).unwrap(),
        Some(rx())
    );
    scope
        .start_window(&radio, &cal(), rx(), window, now)
        .unwrap();
    scope.suppress_bin_until_below(skip);
    measure_interleaved_window(&mut radio, &mut scope, &mut now, [160, 205, 160, 260, 160]);
    assert_eq!(scope.completed_plot().held_bin, Some(1));
}

#[test]
fn scope_listen_uses_selected_bin_and_keeps_ordinary_vfo_modulation() {
    use uv98_handheld_ui::controller::SpectrumModulation;
    use uv98_spectrum::{compact::StopReason, Window};
    use Modulation::{Am, Fm};

    let settings = policy::Settings {
        squelch: 1,
        mic_gain: 0,
        fm_volume: [3, 4],
        am_volume: [5, 6],
        squelch_delay: 10,
    };
    for (center, bin, original_mode, selection, listen_mode, vfo_mode) in [
        (12_640_000, 2, Am, SpectrumModulation::Auto, Am, Am),
        (12_640_000, 2, Am, SpectrumModulation::Fm, Fm, Am),
        (11_798_750, 3, Fm, SpectrumModulation::Auto, Am, Am),
        (13_698_750, 3, Am, SpectrumModulation::Auto, Fm, Fm),
        (14_550_000, 2, Fm, SpectrumModulation::Am, Am, Fm),
        (14_550_000, 2, Am, SpectrumModulation::Auto, Fm, Am),
    ] {
        let (mut radio, mut now) = ready();
        let original = RxRequest {
            frequency_10hz: center,
            modulation: original_mode,
            ..rx()
        };
        radio.stop().unwrap();
        radio.receive(&cal(), original, now).unwrap();
        pump(&mut radio, &mut now, false);

        let mut scope = scope::Scope::new();
        let window = Window::centered(center, 5_000, 1_250).unwrap();
        scope
            .start_window(&radio, &cal(), original, window, now)
            .unwrap();
        assert!(!scope.listen_bin(now, bin, selection));
        for _ in 0..150 {
            scope_pass(&mut radio, &mut scope, &mut now);
            if scope.plot().valid(usize::from(bin)) {
                break;
            }
        }
        assert!(scope.listen_bin(now, bin, selection));
        assert!(!scope.listen_bin(now, bin, SpectrumModulation::Fm));
        let selected = (0..200)
            .find_map(|_| match scope_pass(&mut radio, &mut scope, &mut now) {
                scope::Completion::Restored { request, reason } => {
                    assert_eq!(reason, StopReason::Accepted { index: bin });
                    Some(request)
                }
                scope::Completion::None => None,
            })
            .expect("selected RX restored");
        assert_eq!(
            selected.frequency_10hz,
            window.range().frequency_10hz(bin.into()).unwrap()
        );
        assert_eq!(selected.modulation, listen_mode);
        assert!(scope.begin_listen(now, false));
        let listening = policy::listen_profile(selected, settings);
        assert!(listening.transmit.is_none());
        assert!(radio.observe(listening.audio, 0).unwrap().audio_open);
        assert_eq!(radio.io.words[0x47], sequence::audio_mode_word(listen_mode));
        assert_eq!(scope.vfo_modulation(selected.frequency_10hz), vfo_mode);

        assert_eq!(scope.end_listen(&mut radio, &cal(), now).unwrap(), None);
        pump(&mut radio, &mut now, false);
        assert_eq!(
            scope.end_listen(&mut radio, &cal(), now).unwrap(),
            Some(original)
        );
    }
}

#[test]
fn scope_accept_completes_only_after_full_receive_on_selected_frequency() {
    let (mut r, mut now) = ready();
    let mut scope = scope::Scope::new();
    scope.start(&r, &cal(), rx(), 1250, now).unwrap();
    for _ in 0..150 {
        scope_pass(&mut r, &mut scope, &mut now);
        if scope.plot().valid(3) {
            break;
        }
    }
    assert!(scope.plot().valid(3));
    let frequency = scope.range().unwrap().frequency_10hz(3).unwrap();
    scope.event(now, uv98_spectrum::compact::Event::Accept { index: 3 });
    assert_eq!(
        scope_pass(&mut r, &mut scope, &mut now),
        scope::Completion::None
    );
    assert_eq!(r.state(), State::Configuring);
    let mut selected = None;
    for _ in 0..200 {
        if let scope::Completion::Restored { request, .. } =
            scope_pass(&mut r, &mut scope, &mut now)
        {
            selected = Some(request.frequency_10hz);
            assert_eq!(request.width, sequence::Width::Wide);
            assert_eq!(
                (request.tone, request.tone_mode, request.option_nibble),
                (0, 0, 0)
            );
            assert_eq!(request.modulation, rx().modulation);
            break;
        }
    }
    assert_eq!(selected, Some(frequency));
    assert_eq!(r.state(), State::Receiving);
    let expected =
        sequence::sweep::QualifiedRange::new(&cal(), frequency, frequency, frequency, 1250)
            .unwrap()
            .origin_words();
    assert_eq!((r.io.words[0x38], r.io.words[0x39]), expected);
}

#[test]
fn scope_invalid_grid_does_not_touch_receiver_and_prepare_timeout_restores() {
    let (mut r, mut now) = ready();
    let mut scope = scope::Scope::new();
    r.io.events.clear();
    assert!(scope.start(&r, &cal(), rx(), 0, now).is_err());
    assert!(scope.start(&r, &cal(), rx(), 100_000, now).is_err());
    assert!(r.io.events.is_empty());
    scope.start(&r, &cal(), rx(), 1250, now).unwrap();
    now += 3000; // No command was executed before its preparation deadline.
    scope.step(&mut r, &cal(), || now).unwrap();
    assert!(matches!(
        scope.state(),
        uv98_spectrum::compact::State::Restoring(
            uv98_spectrum::compact::StopReason::PrepareTimeout
        )
    ));
    for _ in 0..200 {
        if matches!(
            scope_pass(&mut r, &mut scope, &mut now),
            scope::Completion::Restored { .. }
        ) {
            break;
        }
    }
    assert!(!scope.active());
    assert_eq!(r.state(), State::Receiving);
}

#[test]
fn scope_restore_timeout_is_terminal_and_cleans_up() {
    let (mut r, mut now) = ready();
    let mut scope = scope::Scope::new();
    scope.start(&r, &cal(), rx(), 1250, now).unwrap();
    scope.event(now, uv98_spectrum::compact::Event::Stop);
    scope.step(&mut r, &cal(), || now).unwrap();
    now += 3000; // The restore plan was deliberately not advanced.
    assert!(scope.step(&mut r, &cal(), || now).is_err());
    assert_eq!(r.state(), State::Failed);
    assert_off(&r);
}

fn audio() -> Audio {
    Audio {
        modulation: Modulation::Fm,
        gain: 58,
        dac: 15,
        squelch: 1,
        monitor: false,
        tone_required: false,
    }
}

const OFF_REQUESTS: [Event; 7] = [
    Event::Mute(true),
    Event::Hf(false, false),
    Event::Write(0x33, 0),
    Event::Write(0x36, 0x007f),
    Event::Write(0x30, 0),
    Event::Write(0x47, 0x6040),
    Event::Indicators(false, false),
];

#[test]
fn invalid_and_reentrant_calls_cancel_every_tx_prefix_including_live_tx() {
    for prefix in 0..100 {
        for operation in 0..7 {
            let (mut runtime, mut now) = ready();
            runtime.transmit(&cal(), tx(), now, true).unwrap();
            for _ in 0..prefix {
                now += 2;
                runtime.tick(now, true).unwrap();
            }
            assert!(runtime.tx_active_or_starting());
            let before = runtime.io.events.len();
            let fault = match operation {
                0 => {
                    let mut invalid = tx();
                    invalid.power = u8::MAX;
                    runtime.transmit(&cal(), invalid, now, true).unwrap_err()
                }
                1 => runtime.transmit(&cal(), tx(), now, false).unwrap_err(),
                2 => runtime.transmit(&cal(), tx(), now, true).unwrap_err(),
                3 => {
                    let mut invalid = rx();
                    invalid.frequency_10hz = 0;
                    runtime.receive(&cal(), invalid, now).unwrap_err()
                }
                4 => runtime.receive(&cal(), rx(), now).unwrap_err(),
                5 => runtime.cold_start(&cal(), now).unwrap_err(),
                _ => runtime.signal(audio(), None).unwrap_err(),
            };
            assert!(
                fault.cleanup_attempted,
                "prefix={prefix}, operation={operation}"
            );
            assert_eq!(fault.cleanup_failures, 0);
            assert_eq!(runtime.state(), State::Failed);
            assert_eq!(&runtime.io.events[before..], &OFF_REQUESTS);
            assert_off(&runtime);
            assert!(!runtime.tx_active_or_starting());
            let after = runtime.io.events.len();
            let next = runtime.tick(now + 1, true).unwrap_err();
            assert!(!next.cleanup_attempted);
            assert_eq!(runtime.io.events.len(), after); // Old plan cannot resume.
        }
    }
}

#[test]
fn request_rejections_before_initialization_do_not_claim_cleanup_or_rx_success() {
    let mut runtime = Runtime::new(Mock::new());
    let fault = runtime.transmit(&cal(), tx(), 0, true).unwrap_err();
    assert_eq!(fault.reason, Error::NotInitialized);
    assert!(!fault.cleanup_attempted);
    assert_eq!(runtime.state(), State::Off);
    assert!(runtime.io.events.is_empty());
    runtime.cold_start(&cal(), 0).unwrap();
    let fault = runtime.receive(&cal(), rx(), 1).unwrap_err();
    assert_eq!(fault.reason, Error::NotInitialized);
    assert!(fault.cleanup_attempted);
    assert_eq!(runtime.state(), State::Failed);
    assert_off(&runtime);
}

#[test]
fn every_cleanup_failure_is_reported_and_all_independent_requests_are_attempted() {
    for failed in 0..7 {
        let (mut runtime, mut now) = ready();
        runtime.transmit(&cal(), tx(), now, true).unwrap();
        pump(&mut runtime, &mut now, true);
        let before = runtime.io.events.len();
        runtime.io.fail_after = Some(runtime.io.calls + failed + 1);
        let fault = runtime.tick(now - 1, true).unwrap_err();
        assert_eq!(fault.reason, Error::Clock);
        assert!(fault.cleanup_attempted);
        assert_eq!(fault.cleanup_failures, 1 << failed);
        assert_eq!(&runtime.io.events[before..], &OFF_REQUESTS);
        assert_eq!(runtime.state(), State::Failed);
        assert!(!runtime.tx_active_or_starting());
    }
    let (mut runtime, mut now) = ready();
    runtime.transmit(&cal(), tx(), now, true).unwrap();
    pump(&mut runtime, &mut now, true);
    let before = runtime.io.events.len();
    runtime.io.fail_from = Some(runtime.io.calls + 1);
    let fault = runtime.stop().unwrap_err();
    assert!(fault.cleanup_attempted);
    assert_eq!(fault.cleanup_failures, 0x7f);
    assert_eq!(&runtime.io.events[before..], &OFF_REQUESTS);
    // Logical Failed cannot be mistaken for confirmed PA-off after bus failure.
    assert_eq!(runtime.state(), State::Failed);
    assert_ne!(runtime.io.words[0x36] & 0x80, 0);
    assert!(!runtime.stop().unwrap_err().cleanup_attempted);
}

#[test]
fn cold_start_and_tx_deadlines_use_wrapping_monotonic_time() {
    let mut runtime = Runtime::new(Mock::new());
    let mut now = u32::MAX - 16;
    runtime.cold_start(&cal(), now).unwrap();
    pump(&mut runtime, &mut now, false);
    assert!(now < 1000);
    assert!(runtime.initialized());
    runtime.receive(&cal(), rx(), now).unwrap();
    pump(&mut runtime, &mut now, false);
    // Move forward in two unambiguous half-range steps to just before wrap.
    now = now.wrapping_add(1_000_000_000);
    runtime.tick(now, false).unwrap();
    now = now.wrapping_add(1_000_000_000);
    runtime.tick(now, false).unwrap();
    now = now.wrapping_add(1_000_000_000);
    runtime.tick(now, false).unwrap();
    now = u32::MAX - 10;
    runtime.tick(now, false).unwrap();
    let start = now;
    runtime.transmit(&cal(), tx(), now, true).unwrap();
    pump(&mut runtime, &mut now, true);
    assert_eq!(runtime.state(), State::Transmitting);
    let before_deadline = start.wrapping_add(TX_TIMEOUT_MS - 1);
    assert_eq!(
        runtime.tick(before_deadline, true).unwrap().state,
        State::Transmitting
    );
    let expiry = runtime
        .tick(start.wrapping_add(TX_TIMEOUT_MS), true)
        .unwrap();
    assert!(expiry.tx_ended && expiry.tx_timed_out);
    assert_off(&runtime);
}

#[test]
fn timeout_and_release_precede_pending_enable_even_after_slow_polling() {
    for target in [
        Target::Cold,
        Target::Receive,
        Target::ToneSearch,
        Target::Transmit,
    ] {
        let (mut runtime, now) = if target == Target::Cold {
            (Runtime::new(Mock::new()), 0)
        } else {
            ready()
        };
        match target {
            Target::Cold => runtime.cold_start(&cal(), now).unwrap(),
            Target::Receive => runtime.receive(&cal(), rx(), now).unwrap(),
            Target::ToneSearch => runtime.receive_tone_search(&cal(), rx(), now).unwrap(),
            Target::Transmit => runtime.transmit(&cal(), tx(), now, true).unwrap(),
        }
        runtime.tick(now + CONFIG_TIMEOUT_MS - 1, true).unwrap();
        assert_eq!(runtime.state(), State::Configuring);
        let before = runtime.io.events.len();
        let fault = runtime.tick(now + CONFIG_TIMEOUT_MS, true).unwrap_err();
        assert_eq!(fault.reason, Error::ConfigurationTimeout);
        assert!(fault.cleanup_attempted);
        assert_eq!(&runtime.io.events[before..], &OFF_REQUESTS);
        assert_off(&runtime);
    }
    let (mut runtime, now) = ready();
    runtime.transmit(&cal(), tx(), now, true).unwrap();
    let before = runtime.io.events.len();
    let stopped = runtime.tick(now + CONFIG_TIMEOUT_MS + 1, false).unwrap();
    assert!(stopped.tx_ended);
    assert!(!stopped.tx_timed_out);
    assert_eq!(
        &runtime.io.events[before..before + OFF_REQUESTS.len()],
        &OFF_REQUESTS
    );
    assert_off(&runtime);
}

#[test]
fn delayed_polling_never_catches_up_multiple_plan_steps_in_one_tick() {
    let (mut runtime, now) = ready();
    runtime.transmit(&cal(), tx(), now, true).unwrap();
    let before = runtime.io.events.len();
    runtime.tick(now + 1000, true).unwrap();
    // A late tick executes only the initial mute, not a burst reaching PA enable.
    assert_eq!(&runtime.io.events[before..], &[Event::Mute(true)]);
    runtime.tick(now + 2000, true).unwrap();
    assert_eq!(runtime.state(), State::Configuring);
    assert_eq!(runtime.io.words[0x33] & 0x0c, 0);
    assert_eq!(runtime.io.words[0x36] & 0x80, 0);
    runtime.tick(now + 2001, false).unwrap();
    assert_off(&runtime);
}

#[test]
fn control_verification_fault_unkeys_before_any_next_plan_operation() {
    for prefix in 0..100 {
        let (mut runtime, mut now) = ready();
        runtime.transmit(&cal(), tx(), now, true).unwrap();
        for _ in 0..prefix {
            now += 2;
            runtime.tick(now, true).unwrap();
        }
        runtime.io.verification_failure = true;
        let before = runtime.io.events.len();
        let fault = runtime.tick(now + 1, true).unwrap_err();
        assert_eq!(fault.reason, Error::Io("control ownership lost"));
        assert!(fault.cleanup_attempted);
        assert_eq!(&runtime.io.events[before..], &OFF_REQUESTS);
        assert_off(&runtime);
    }
}

#[test]
fn lighting_is_cached_and_failure_uses_the_radio_off_path() {
    let (mut r, mut now) = ready();
    r.set_backlights(false, true).unwrap();
    let before = r.io.events.len();
    r.set_backlights(false, true).unwrap();
    assert_eq!(r.io.events.len(), before);
    r.stop().unwrap();
    r.transmit(&cal(), tx(), now, true).unwrap();
    pump(&mut r, &mut now, true);
    assert_eq!(r.state(), State::Transmitting);
    r.io.fail_after = Some(r.io.calls + 1);
    let before = r.io.events.len();
    let fault = r.set_backlights(false, false).unwrap_err();
    assert!(fault.cleanup_attempted);
    assert_eq!(r.io.events[before], Event::Backlights(false, false));
    assert_eq!(&r.io.events[before + 1..], &OFF_REQUESTS);
    assert_off(&r);
}

#[test]
fn indicators_follow_actual_audio_and_tx_and_do_not_rewrite_when_unchanged() {
    let (mut r, mut now) = ready();
    r.synchronize_indicators().unwrap();
    let before = r.io.events.len();
    r.synchronize_indicators().unwrap();
    assert_eq!(r.io.events.len(), before);
    r.io.words[0x0c] = 2;
    r.observe(audio(), 0).unwrap();
    r.synchronize_indicators().unwrap();
    assert_eq!(r.io.events.last(), Some(&Event::Indicators(true, false)));
    r.stop().unwrap();
    r.transmit(&cal(), tx(), now, true).unwrap();
    pump(&mut r, &mut now, true);
    r.synchronize_indicators().unwrap();
    assert_eq!(r.io.events.last(), Some(&Event::Indicators(false, true)));
    r.tick(now + 1, false).unwrap();
    assert!(r
        .io
        .events
        .iter()
        .rev()
        .any(|e| *e == Event::Indicators(false, false)));
}

#[test]
fn closed_am_squelch_does_not_reduce_gain_before_first_audio() {
    let (mut r, _) = ready();
    let mut a = audio();
    a.modulation = Modulation::Am;
    r.io.words[0x0c] = 0;
    r.io.words[0x67] = 170;
    let initial = r.am_agc;
    for _ in 0..300 {
        assert!(!r.observe(a, 0).unwrap().audio_open);
    }
    assert_eq!(r.am_agc, initial);
    r.io.words[0x0c] = 2;
    assert!(r.observe(a, 0).unwrap().audio_open);
    assert_ne!(r.am_agc, initial);
}

fn scope_cancel_accepted_restore(cancel: uv98_spectrum::compact::Event) {
    use uv98_handheld_ui::controller::SpectrumModulation;
    use uv98_spectrum::compact::{Event as ScopeEvent, State as ScopeState, StopReason};
    let (mut radio, mut now) = ready();
    let original_words = (radio.io.words[0x38], radio.io.words[0x39]);
    let mut scope = scope::Scope::new();
    scope.start(&radio, &cal(), rx(), 1250, now).unwrap();
    radio.io.events.clear();
    for _ in 0..150 {
        scope_pass(&mut radio, &mut scope, &mut now);
        if scope.plot().valid(3) {
            break;
        }
    }
    assert!(scope.plot().valid(3));
    assert_ne!(
        scope.range().unwrap().frequency_10hz(3),
        Some(rx().frequency_10hz)
    );
    assert!(scope.listen_bin(now, 3, SpectrumModulation::Am));
    assert_eq!(
        scope_pass(&mut radio, &mut scope, &mut now),
        scope::Completion::None
    );
    assert_eq!(radio.state(), State::Configuring);
    assert_eq!(
        scope.state(),
        ScopeState::Restoring(StopReason::Accepted { index: 3 })
    );
    // The selected-frequency restore has already started. Cancellation must
    // replace that in-flight request, not merely suppress its current UI ACK.
    scope_pass(&mut radio, &mut scope, &mut now);
    scope.event(now, cancel);
    if cancel == ScopeEvent::Ptt(true) {
        scope.event(now, ScopeEvent::Ptt(false)); // Short press ends before RX completes.
    }
    let expected_reason = if cancel == ScopeEvent::Ptt(true) {
        StopReason::Ptt
    } else {
        StopReason::Exit
    };
    let mut completion = None;
    for _ in 0..200 {
        let result = scope_pass(&mut radio, &mut scope, &mut now);
        if matches!(result, scope::Completion::Restored { .. }) {
            completion = Some(result);
            break;
        }
    }
    assert_eq!(
        completion,
        Some(scope::Completion::Restored {
            request: rx(),
            reason: expected_reason,
        })
    );
    assert!(!scope.active());
    assert_eq!(radio.state(), State::Receiving);
    assert_eq!((radio.io.words[0x38], radio.io.words[0x39]), original_words);
    assert!(radio.io.muted);
    assert!(!radio.io.events.iter().any(|event| match event {
        Event::Write(0x33, word) => word & 0x0c != 0,
        Event::Write(0x36, word) => *word != 0x007f,
        Event::Write(0x30, word) => ![0, 0x0200, 0xbff0, 0xbff1].contains(word),
        Event::Hf(hf, band50) => *hf || *band50,
        Event::Mute(false) | Event::Indicators(_, true) => true,
        _ => false,
    }));
}

#[test]
fn scope_short_ptt_cancels_in_flight_acceptance_even_after_release() {
    scope_cancel_accepted_restore(uv98_spectrum::compact::Event::Ptt(true));
}

#[test]
fn scope_exit_cancels_in_flight_acceptance_and_restores_original_frequency() {
    scope_cancel_accepted_restore(uv98_spectrum::compact::Event::Stop);
}

#[test]
fn am_hang_bridges_short_carrier_dips_and_expires() {
    let (mut r, now) = ready();
    let mut a = audio();
    a.modulation = Modulation::Am;
    a.monitor = false;
    r.io.words[0x0c] = 2;
    assert!(r.observe(a, 0).unwrap().audio_open);
    r.io.words[0x0c] = 0;
    r.tick(now + 119, false).unwrap();
    assert!(r.observe(a, 0).unwrap().audio_open);
    r.tick(now + 120, false).unwrap();
    assert!(!r.observe(a, 0).unwrap().audio_open);
}

#[test]
fn panned_spectrum_measures_new_center_but_exit_restores_original_receiver() {
    let (mut radio, mut now) = ready();
    let original = rx();
    let center = original.frequency_10hz + 50_000;
    let window = uv98_spectrum::Window::centered(center, 12_500, 1250).unwrap();
    let mut scope = scope::Scope::new();
    scope
        .start_panned_window(&radio, &cal(), original, window, now)
        .unwrap();
    for _ in 0..240 {
        scope_pass(&mut radio, &mut scope, &mut now);
        if scope.completed_plot().valid(10) {
            break;
        }
    }
    assert!(scope.completed_plot().valid(10));
    assert_eq!(scope.window().unwrap().center_10hz(), center);
    scope.event(now, uv98_spectrum::compact::Event::Stop);
    for _ in 0..240 {
        if let scope::Completion::Restored { request, .. } =
            scope_pass(&mut radio, &mut scope, &mut now)
        {
            assert_eq!(request, original);
            return;
        }
    }
    panic!("original receiver was not restored");
}

#[cfg(feature = "rf-ab")]
#[test]
fn paired_passes_keep_grid_readbacks_and_samples_then_disarm_on_error() {
    use uv98_spectrum::{compact::State as SweepState, Window};
    let (mut radio, mut now) = ready();
    let original = rx();
    let calibration = cal();
    let window = Window::centered(original.frequency_10hz, 80 * 1250, 1250).unwrap();
    let mut scope = scope::Scope::new();
    scope
        .start_window(&radio, &calibration, original, window, now)
        .unwrap();
    let mut trace = Vec::new();
    let mut reference = Vec::new();
    let mut n = 0;
    let mut bin = 0;
    for _ in 0..4000 {
        now += 1;
        radio.io.events.clear();
        radio.io.words[0x67] = 33 + 3 * bin;
        radio.tick(now, false).unwrap();
        scope
            .step_pass(&mut radio, &calibration, || now, || scope::NextTune::Quiet)
            .unwrap();
        if radio.state() != State::Sweeping {
            assert!(!radio.io.fast);
            continue;
        }
        assert_eq!(radio.io.fast, matches!(n % 4, 1 | 2));
        for &event in &radio.io.events {
            if matches!(event, Event::Read(_) | Event::Write(..)) {
                if event == Event::Read(0x67) {
                    bin += 1;
                }
                trace.push(event);
            }
        }
        if n == 5 {
            assert!(radio.io.fast);
            radio.io.mismatch = Some(0x36);
            assert!(radio.sweep_read_rssi(now + 5).is_err());
            assert_eq!(radio.state(), State::Failed);
            assert!(!radio.io.fast);
            return;
        }
        if scope.state() != SweepState::SweepComplete {
            continue;
        }
        n += 1;
        let plot = scope.completed_plot();
        assert_eq!(bin, 81);
        assert_eq!(plot.sweep, n);
        assert!(scope.continuous_pass());
        assert_eq!(plot.elapsed_ms, 405);
        for i in 0..81 {
            assert!(plot.valid(i) && plot.fresh(i));
            assert_eq!(plot.latest[i], 33 + 3 * i as u16);
        }
        if n == 1 {
            // The initial preparation also happened in this foreground turn.
            reference = trace[trace.len() - 81 * 18..].to_vec();
        } else {
            assert_eq!(trace.len(), 81 * 18);
            assert_eq!(trace, reference);
        }
        assert_eq!(
            reference
                .iter()
                .filter(|e| matches!(e, Event::Read(_)))
                .count(),
            81 * 11
        );
        trace.clear();
        bin = 0;
    }
    panic!("paired sweep stalled");
}

#[cfg(feature = "bk-dsb-lab")]
mod bk_dsb {
    use super::*;
    use crate::bk_dsb_lab::{Action, Controls, Mode};
    use uv98_keys::Key;

    fn audio() -> Audio {
        Audio {
            modulation: Modulation::Am,
            gain: 40,
            dac: 8,
            squelch: 3,
            monitor: false,
            tone_required: true,
        }
    }

    fn baseline(radio: &mut Runtime<Mock>) {
        radio.io.words[0x47] = 0x6740;
        radio.io.words[0x48] = 0xb124;
        radio.io.words[0x3d] = 0x4924;
        radio.io.words[0x73] = 0xbe25;
    }

    fn no_tx(events: &[Event]) {
        assert!(
            events.iter().all(|event| match event {
                Event::Write(0x30, word) => matches!(*word, 0 | 0x0200 | 0xbff1),
                Event::Write(0x33, word) => word & 0x000c == 0,
                Event::Write(0x36, word) => *word == 0x007f,
                Event::Hf(_, true) | Event::Indicators(_, true) => false,
                _ => true,
            }),
            "{events:?}"
        );
    }

    #[test]
    fn same_stock_rx_executor_only_changes_afc_before_link_start() {
        let mut reference = Vec::new();
        for mode in [None, Some(Mode::Af4), Some(Mode::Af5)] {
            let (mut radio, mut now) = ready();
            baseline(&mut radio);
            if let Some(mode) = mode {
                radio.inhibit_bk_dsb_tx();
                radio.start_bk_dsb(mode, rx().frequency_10hz).unwrap();
                assert_eq!(radio.state(), State::Off);
                assert!(radio.io.muted);
            } else {
                radio.stop().unwrap();
            }
            radio.io.events.clear();
            radio.receive(&cal(), rx(), now).unwrap();
            pump(&mut radio, &mut now, false);
            no_tx(&radio.io.events);
            let mut normalized = Vec::new();
            let mut seen_afc = false;
            for &event in &radio.io.events {
                match event {
                    Event::Read(_) => {}
                    Event::Write(0x73, word) => {
                        assert!(!seen_afc);
                        seen_afc = true;
                        assert_eq!(word, 0xbe25 | if mode.is_some() { 0x10 } else { 0 });
                        normalized.push(Event::Write(0x73, 0xbe25));
                    }
                    Event::Write(0x30, 0xbff1) => {
                        assert!(seen_afc);
                        normalized.push(event);
                    }
                    Event::Write(0x3d, _) => panic!("IF written during normal tune"),
                    _ => normalized.push(event),
                }
            }
            assert!(seen_afc);
            if mode.is_some() {
                assert_eq!(normalized, reference);
            } else {
                reference = normalized;
            }
        }
    }

    #[test]
    fn two_candidates_confirm_and_restore_then_normal_rx_works() {
        let (mut radio, mut now) = ready();
        radio.inhibit_bk_dsb_tx();
        baseline(&mut radio);
        radio.io.events.clear();
        for (mode, if_word, af) in [
            (Mode::Af4, 0x4924, 0x6440),
            (Mode::Af5, 0, 0x6540),
            (Mode::Af4, 0x4924, 0x6440),
        ] {
            radio.io.events.clear();
            radio.start_bk_dsb(mode, rx().frequency_10hz).unwrap();
            assert_eq!(radio.state(), State::Off);
            radio.receive(&cal(), rx(), now).unwrap();
            pump(&mut radio, &mut now, false);
            assert_eq!(radio.state(), State::Receiving);
            assert_eq!(radio.io.words[0x3d], if_word);
            assert_eq!(radio.io.words[0x73], 0xbe35);
            assert!(radio.io.muted);
            assert_eq!(radio.io.words[0x47], 0x6040);
            let start = radio
                .io
                .events
                .iter()
                .position(|e| *e == Event::Write(0x30, 0xbff1))
                .unwrap();
            if mode == Mode::Af5 {
                let if_at = radio
                    .io
                    .events
                    .iter()
                    .position(|e| *e == Event::Write(0x3d, if_word))
                    .unwrap();
                let tune_at = radio
                    .io
                    .events
                    .iter()
                    .position(|e| matches!(e, Event::Write(0x38, _)))
                    .unwrap();
                assert!(if_at < tune_at && tune_at < start);
            }
            assert!(radio.io.events[..start].contains(&Event::Write(0x73, 0xbe35)));
            assert!(radio.observe_bk_dsb(audio()).unwrap().audio_open);
            assert!(!radio.io.muted);
            assert_eq!(radio.io.words[0x47], af);
            let completed = radio.io.events.len();
            radio.start_bk_dsb(mode, rx().frequency_10hz).unwrap();
            assert_eq!(radio.io.events.len(), completed, "idempotent selection");
            no_tx(&radio.io.events);
        }
        radio.io.events.clear();
        radio.stop_bk_dsb().unwrap();
        assert_eq!(radio.bk_dsb_mode(), None);
        assert_eq!(radio.state(), State::Off);
        assert!(radio.io.muted);
        assert_eq!(radio.io.words[0x3d], 0x4924);
        assert_eq!(radio.io.words[0x73], 0xbe25);
        assert_eq!(radio.io.words[0x48], 0xb124);
        assert_eq!(radio.io.words[0x47], 0x6740);
        no_tx(&radio.io.events);

        radio.io.events.clear();
        radio.receive(&cal(), rx(), now).unwrap();
        pump(&mut radio, &mut now, false);
        radio
            .observe(
                Audio {
                    modulation: Modulation::Fm,
                    monitor: true,
                    ..audio()
                },
                0,
            )
            .unwrap();
        assert_eq!(radio.io.words[0x47], 0x6140);
        assert!(!radio
            .io
            .events
            .iter()
            .any(|e| matches!(e, Event::Write(0x3d, _))));
        no_tx(&radio.io.events);
    }

    #[test]
    fn guarded_keys_never_enter_with_ptt_or_competing_rf_owner() {
        let enabled = Controls {
            on_lab_page: true,
            owned: true,
            rf_ready: true,
            input_released: true,
            key: Some(Key::Digit4),
        };
        assert_eq!(enabled.action(None), Action::Start(Mode::Af4));
        assert_eq!(enabled.action(Some(Mode::Af4)), Action::Keep);
        assert_eq!(
            Controls {
                key: Some(Key::Digit5),
                ..enabled
            }
            .action(Some(Mode::Af4)),
            Action::Start(Mode::Af5)
        );
        for controls in [
            Controls {
                input_released: false,
                ..enabled
            },
            Controls {
                owned: false,
                ..enabled
            },
            Controls {
                rf_ready: false,
                ..enabled
            },
        ] {
            assert_eq!(controls.action(None), Action::Blocked);
        }
        for controls in [
            Controls {
                input_released: false,
                key: Some(Key::Ptt),
                ..enabled
            },
            Controls {
                input_released: false,
                key: Some(Key::Aux16),
                ..enabled
            },
            Controls {
                owned: false,
                ..enabled
            },
            Controls {
                on_lab_page: false,
                ..enabled
            },
            Controls {
                key: Some(Key::Exit),
                ..enabled
            },
            Controls {
                key: Some(Key::Digit0),
                ..enabled
            },
        ] {
            assert_eq!(controls.action(Some(Mode::Af5)), Action::Stop);
        }
        assert_eq!(
            Controls {
                on_lab_page: false,
                ..enabled
            }
            .action(None),
            Action::Keep
        );
    }

    #[test]
    fn ordinary_tx_works_until_lab_is_explicitly_entered() {
        let (mut radio, mut now) = ready();
        radio.io.events.clear();
        assert!(!radio.service_bk_dsb_tx(now, false, true, false));
        assert!(radio.start_bk_dsb(Mode::Af4, rx().frequency_10hz).is_err());
        assert!(
            radio.io.events.is_empty(),
            "not enabled in ordinary runtime"
        );
        radio.transmit(&cal(), tx(), now, true).unwrap();
        pump(&mut radio, &mut now, true);
        assert_eq!(radio.state(), State::Transmitting);
        radio.synchronize_indicators().unwrap();
        assert!(radio.io.events.contains(&Event::Indicators(false, true)));
    }

    #[test]
    fn lab_ptt_cancel_requires_home_rx_clean_release_and_a_fresh_press() {
        for mode in [Mode::Af4, Mode::Af5] {
            for before_confirmation in [false, true] {
                let (mut radio, mut now) = ready();
                baseline(&mut radio);
                radio.io.events.clear();
                assert!(radio.service_bk_dsb_tx(now, true, false, true));
                assert!(radio.transmit(&cal(), tx(), now, true).is_err());
                assert!(radio.io.events.is_empty());
                radio.start_bk_dsb(mode, rx().frequency_10hz).unwrap();
                radio.receive(&cal(), rx(), now).unwrap();
                if before_confirmation {
                    now += 1;
                    radio.tick(now, false).unwrap();
                    assert_eq!(radio.state(), State::Configuring);
                } else {
                    pump(&mut radio, &mut now, false);
                    assert!(radio.observe_bk_dsb(audio()).unwrap().audio_open);
                }
                assert!(radio.transmit(&cal(), tx(), now, true).is_err());
                radio.stop_bk_dsb().unwrap();
                assert_eq!(radio.state(), State::Off);
                assert!(radio.io.muted);
                assert_eq!(radio.io.words[0x3d], 0x4924);
                // Home alone is not a successful stock restore.
                now += 32;
                assert!(radio.service_bk_dsb_tx(now, false, true, true));
                assert!(radio.transmit(&cal(), tx(), now, true).is_err());

                radio.receive(&cal(), rx(), now).unwrap();
                pump(&mut radio, &mut now, false);
                assert_eq!(radio.state(), State::Receiving);
                assert!(radio.service_bk_dsb_tx(now, false, false, true));
                assert!(radio.service_bk_dsb_tx(now + 1, false, true, false));
                assert!(radio.service_bk_dsb_tx(now + 2, false, true, true));
                assert!(radio.service_bk_dsb_tx(now + 17, false, true, true));
                // An ambiguous/matrix-active sample breaks the release streak.
                assert!(radio.service_bk_dsb_tx(now + 18, false, true, false));
                assert!(radio.service_bk_dsb_tx(now + 19, false, true, true));
                assert!(radio.service_bk_dsb_tx(now + 34, false, true, true));
                assert!(radio.transmit(&cal(), tx(), now + 34, true).is_err());
                no_tx(&radio.io.events);

                let mut physical = ptt::Guard::new();
                let released = ptt::Input {
                    upper: false,
                    lower: false,
                    clean: true,
                };
                let renewed = ptt::Input {
                    upper: before_confirmation,
                    lower: !before_confirmation,
                    clean: true,
                };
                assert!(!physical.arm(renewed));
                assert!(!radio.service_bk_dsb_tx(now + 35, false, true, true));
                assert!(!physical.observe(released, false));
                assert!(!physical.observe(renewed, false), "hold alone is not TX");
                assert!(physical.arm(renewed), "a new debounced edge owns TX");
                now += 36;
                radio.transmit(&cal(), tx(), now, true).unwrap();
                pump(&mut radio, &mut now, true);
                assert_eq!(radio.state(), State::Transmitting);
            }
        }
    }

    #[test]
    fn shared_tx_gates_fail_closed_while_interlocked() {
        for route in 1..=5 {
            let (mut radio, _) = ready();
            radio.inhibit_bk_dsb_tx();
            radio.io.events.clear();
            assert!(radio.gates(route).unwrap_err().cleanup_attempted);
            assert!(radio.bk_dsb_tx_blocked());
            assert!(radio.io.muted);
            no_tx(&radio.io.events);
        }
    }

    #[test]
    fn failed_if_readback_and_wrong_audio_owner_fail_closed() {
        for bad_if in [false, true] {
            let (mut radio, mut now) = ready();
            radio.inhibit_bk_dsb_tx();
            baseline(&mut radio);
            radio.io.events.clear();
            if bad_if {
                radio.io.flip_readback_msb_once = Some(0x3d);
                let failure = radio
                    .start_bk_dsb(Mode::Af5, rx().frequency_10hz)
                    .unwrap_err();
                assert!(matches!(
                    failure.reason,
                    Error::Readback { register: 0x3d, .. }
                ));
                assert!(failure.cleanup_attempted);
                assert_eq!(failure.cleanup_failures, 0);
            } else {
                radio.start_bk_dsb(Mode::Af5, rx().frequency_10hz).unwrap();
                radio.receive(&cal(), rx(), now).unwrap();
                pump(&mut radio, &mut now, false);
                assert!(radio.observe_bk_dsb(audio()).unwrap().audio_open);
                assert!(radio.observe(audio(), 0).unwrap_err().cleanup_attempted);
            }
            assert_eq!(radio.state(), State::Failed);
            assert_eq!(radio.bk_dsb_mode(), None);
            assert!(radio.service_bk_dsb_tx(now + 100, false, true, true));
            assert!(radio.service_bk_dsb_tx(now + 116, false, true, true));
            assert!(radio.transmit(&cal(), tx(), now + 116, true).is_err());
            assert_eq!(radio.io.words[0x30], 0);
            assert_eq!(radio.io.words[0x47], 0x6040);
            assert_eq!(radio.io.words[0x3d], 0x4924);
            assert_eq!(radio.io.words[0x73], 0xbe25);
            assert_eq!(radio.io.words[0x48], 0xb124);
            assert!(radio.io.muted);
            no_tx(&radio.io.events);
        }
    }
}
