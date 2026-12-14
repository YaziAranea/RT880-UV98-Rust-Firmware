#![no_std]
#![no_main]
#![deny(unsafe_op_in_unsafe_fn)]
//! Experimental executable for the related RT880/UV98 AT32F423 profile.
//! RX by default. Explicit features select the historical EXO trial or normal
//! FM channel/VFO TX. NOR remains read-only; the channel-TX profile supports
//! both physical PTTs using the investigated board's isolated key ladder.
//! A successful register check does not establish physical board/RF safety.

mod aprs_rx;
#[cfg(feature = "pa5-audio")]
mod audio_capture;
mod beacon;
#[cfg(not(feature = "pa5-audio"))]
mod operator_profile;
#[cfg(not(feature = "pa5-audio"))]
mod position_save;
#[cfg(not(feature = "pa5-audio"))]
mod ptt_reports;
mod reply;
mod scan_flow;
#[path = "shortwave.rs"]
mod shortwave_bus;
mod signaling;
#[cfg(feature = "voice-keyer")]
mod voice_clip;
#[cfg(feature = "voice-keyer")]
mod voice_keyer;
#[cfg(feature = "voice-keyer")]
mod voice_keyer_logic;
use at32f4xx_pac::at32f423::interrupt;

#[at32f4xx_pac::at32f423::interrupt]
fn USART2() {
    unsafe {
        uv98_gps_at32::on_interrupt();
    }
}

#[cfg(feature = "voice-keyer")]
#[at32f4xx_pac::at32f423::interrupt]
fn TMR2() {
    voice_keyer::on_interrupt();
}

use uv98_radio_runtime::shortwave;

use core::{fmt::Debug, num::NonZeroU32, panic::PanicInfo};
use cortex_m::peripheral::DWT;
use cortex_m_rt::entry;
#[cfg(feature = "verbose-faults")]
use uv98_boot_log::error_text::ErrorText;
use uv98_boot_log::hardware::{RawMmio, TxLogger};
use uv98_boot_log::{Frame, Logger, RegisterIo};
use uv98_diag_startup::{hardware as startup, FixedCycleMillis, CORE_NOMINAL_HZ, CORE_UPPER_HZ};
use uv98_display::DisplayBus;
#[cfg(not(feature = "voice-keyer"))]
use uv98_handheld_app::PRESERVED_CALIBRATION_SHA256;
use uv98_handheld_app::{App, InputSample, SpectrumSnapshot};
use uv98_handheld_ui::{
    controller::{
        CrossbandProbe, Request, RxToneSource, ScanState, Screen, ShortwaveStatus, Slot,
        SpectrumCapture, View, SPECTRUM_INTERVALS, STEP_10HZ,
    },
    render,
    render::{Modulation as UiModulation, RadioRoute, RadioState, RadioView, SpectrumState},
};
use uv98_nor_read::Bus;
#[cfg(feature = "bk-dsb-lab")]
use uv98_radio_runtime::bk_dsb_lab;
use uv98_radio_runtime::{
    crossband, lighting, policy, ptt, scope, spectrum_flow, tone_search, tx_policy, tx_trial,
    Runtime, State as RfState, TxTimer,
};
use uv98_rf_sequence::Modulation;
use uv98_smart_beacon::SmartBeacon;
use uv98_spectrum::compact as spectrum;

// Default remains RX-only; each published image declares one exact profile.
#[cfg(all(feature = "upper-exo-tx-trial", feature = "channel-tx"))]
compile_error!("Select exactly one TX profile");
#[cfg(all(
    feature = "pa5-audio",
    any(feature = "channel-tx", feature = "upper-exo-tx-trial")
))]
compile_error!("PA5 capture is an RX-only diagnostic; TX profiles are incompatible");
#[cfg(all(feature = "voice-keyer", not(feature = "channel-tx")))]
compile_error!("voice-keyer requires the explicit channel-tx profile");
#[cfg(all(feature = "bk-dsb-lab", feature = "pa5-audio"))]
compile_error!("BK DSB LAB and PA5 audio use different About screens");
const LIVE_TX: bool = cfg!(any(feature = "upper-exo-tx-trial", feature = "channel-tx"));
const LIVE_RELAY: bool = cfg!(feature = "channel-tx");
const LOWER_PTT_ENABLED: bool = cfg!(feature = "channel-tx");
// Keep the same first 32 UI events as the radio logger's per-boot quota.
const UI_LOG_LIMIT: usize = 32;
const LCD_BATCH_ADMISSION_CYCLES: u32 = CORE_NOMINAL_HZ / 500;

/// CPS may personalize only this digest, after verifying two identical stock
/// NOR reads. Calibration itself stays in the radio and is never overwritten.
/// Volatile access is intentional: a personalized BIN must use the bytes in
/// flash, not a compiler-folded copy of the original owner's expected digest.
#[used]
#[no_mangle]
pub static UV98_CALIBRATION_PROFILE: [u8; 48] = {
    let mut profile = [0; 48];
    let magic = *b"UV98CALPROFILE1\0";
    let mut index = 0;
    while index < 16 {
        profile[index] = magic[index];
        index += 1;
    }
    // Public voice-keyer images are templates. CPS supplies the radio-specific digest.
    #[cfg(not(feature = "voice-keyer"))]
    {
        index = 0;
        while index < 32 {
            profile[16 + index] = PRESERVED_CALIBRATION_SHA256[index];
            index += 1;
        }
    }
    profile
};

#[inline(never)]
fn expected_calibration_digest() -> [u8; 32] {
    // SAFETY: the immutable 48-byte object is allocated in readable application
    // flash; offset16..48 is exactly one byte-aligned [u8;32] array.
    unsafe {
        core::ptr::read_volatile(
            core::ptr::addr_of!(UV98_CALIBRATION_PROFILE)
                .cast::<u8>()
                .add(16)
                .cast::<[u8; 32]>(),
        )
    }
}

/// What the operator asked the spectrum session to become after the sweep
/// owner finishes its current restore. The allowed follow-up is decided by the
/// tested `spectrum_flow` policy, not by the restore reason alone.
use uv98_radio_runtime::spectrum_flow::{
    Action as SpectrumAction, AfterListen, Intent as SpectrumIntent,
};

fn spectrum_error(error: scope::StartError) -> render::SpectrumError {
    use render::SpectrumError as Ui;
    use scope::StartError as E;
    match error {
        E::NotReceiving | E::Receive(_) => Ui::Receiver,
        E::Busy | E::Protocol(spectrum::StartError::Busy) => Ui::Busy,
        E::Window(_) | E::Grid | E::CenterMismatch => Ui::Window,
        E::Qualification(_) => Ui::Route,
        E::Protocol(_) => Ui::Receiver,
    }
}

#[used]
#[no_mangle]
pub static UV98_RELEASE_POLICY: [u32; 4] = [
    0x108,
    LIVE_TX as u32,
    if LOWER_PTT_ENABLED { 0x16 } else { 0xffff_ffff },
    if cfg!(feature = "voice-keyer") {
        0x564b_3033 // VK03, configurable voice lead-in
    } else if cfg!(feature = "channel-tx") {
        0x464d_5431
    } else if LIVE_TX {
        0x4558_4f31
    } else {
        0x5258_4331
    },
];

// CPS can distinguish templates that can safely restore the new long key.
#[used]
static UV98_SQL_KEY_20: [u8; 16] = *b"UV98SQLKEY20V1\0\0";

// Optional debugger observation, NOT a requirement for ordinary cable updates.
// Written only after .bss initialization. Early ASM never touches this word.
#[no_mangle]
pub static mut UV98_DIAG_STATUS: u32 = 0;

fn status(code: u32) {
    // SAFETY: foreground has masked interrupts; terminal exception writes never
    // return to foreground. No mutable reference or concurrent logger exists.
    unsafe { core::ptr::write_volatile(core::ptr::addr_of_mut!(UV98_DIAG_STATUS), code) };
}

#[cold]
#[inline(never)]
fn stop(code: u32) -> ! {
    status(code);
    // SAFETY: all live owners are abandoned; this path never resumes them.
    // Low requests precede a bounded, best-effort error transmission.
    let _ = unsafe { startup::terminal_radio_off_requests() };
    let mut log = Logger::new(unsafe { RawMmio::new() });
    let _ = log.configure_for_current_clock();
    let _ = log.emit(Frame::new(code, [0; 3]));
    // SAFETY: terminal path abandons all owned drivers and never resumes them.
    unsafe { startup::terminal_fail_stop() }
}

trait Events {
    fn record(&mut self, frame: Frame);
}
impl<I: RegisterIo> Events for Logger<I> {
    fn record(&mut self, frame: Frame) {
        let _ = self.emit(frame);
    }
}
impl Events for TxLogger {
    fn record(&mut self, frame: Frame) {
        let _ = self.emit(frame);
    }
}
fn event(log: &mut impl Events, code: u32, details: [u32; 3]) {
    status(code);
    log.record(Frame::new(code, details));
}
fn checked<T, E: Debug>(log: &mut impl Events, result: Result<T, E>, fault: u32) -> T {
    match result {
        Ok(value) => value,
        Err(_error) => checked_fault(
            log,
            fault,
            #[cfg(feature = "verbose-faults")]
            &_error,
        ),
    }
}

#[cold]
#[inline(never)]
fn checked_fault(
    log: &mut impl Events,
    fault: u32,
    #[cfg(feature = "verbose-faults")] error: &impl Debug,
) -> ! {
    // SAFETY: terminal takeover; owned peripherals never resume.
    let _ = unsafe { startup::terminal_radio_off_requests() };
    #[cfg(feature = "verbose-faults")]
    {
        let text = ErrorText::format(error);
        event(log, fault, text.metadata());
        for frame in text.frames() {
            log.record(frame);
        }
    }
    #[cfg(not(feature = "verbose-faults"))]
    event(log, fault, [0; 3]);
    unsafe { startup::terminal_fail_stop() }
}

// Keep the same terminal shutdown and error code. Compact builds also
// report the failing register or error class instead of three zero words.
fn checked_tick<T, E: Debug>(
    log: &mut impl Events,
    result: Result<T, uv98_radio_runtime::Fault<uv98_radio_runtime::hardware::Error<E>>>,
) -> T {
    #[cfg(feature = "verbose-faults")]
    {
        checked(log, result, 0xE056)
    }
    #[cfg(not(feature = "verbose-faults"))]
    match result {
        Ok(value) => value,
        Err(fault) => tick_fault(log, fault),
    }
}

#[cfg(not(feature = "verbose-faults"))]
#[cold]
#[inline(never)]
fn tick_fault<E>(
    log: &mut impl Events,
    fault: uv98_radio_runtime::Fault<uv98_radio_runtime::hardware::Error<E>>,
) -> ! {
    use uv98_radio_runtime::{hardware::Error as Io, Error};
    // SAFETY: as for checked_fault, all foreground owners are abandoned.
    let _ = unsafe { startup::terminal_radio_off_requests() };
    let details = match fault.reason {
        Error::Readback {
            register,
            expected,
            observed,
        } => [0x100 | register as u32, expected as u32, observed as u32],
        other => {
            let code = match other {
                Error::Io(Io::Bus(_)) => 1,
                Error::Io(Io::Control(_)) => 2,
                Error::Clock => 3,
                Error::ConfigurationTimeout => 4,
                Error::State => 5,
                _ => 6,
            };
            [
                // 1..=96 is reserved for the verbose ErrorText length.
                0x80 | code,
                fault.cleanup_attempted as u32,
                fault.cleanup_failures as u32,
            ]
        }
    };
    event(log, 0xE056, details);
    unsafe { startup::terminal_fail_stop() }
}

fn require<T, E>(result: Result<T, E>, fault: u32) -> T {
    match result {
        Ok(value) => value,
        Err(_) => stop(fault),
    }
}

// Keep one clock conversion and terminal error path for the foreground.
// Callers still sample at each RF, input, and rendering deadline.
#[inline(never)]
fn sample_time(time: &mut FixedCycleMillis<CORE_NOMINAL_HZ>) -> u32 {
    require(time.sample(DWT::cycle_count()), 0xE016)
}

fn feed() {
    // SAFETY: startup validated both watchdogs. The foreground owns their configuration;
    // the USART2 and TMR2 handlers touch neither watchdog. Reload never starts it.
    require(unsafe { startup::feed_watchdog() }, 0xE001);
}

#[inline(never)]
fn service_aprs_rx<N: Bus, L: DisplayBus, D: uv98_display::Delay>(
    app: &mut App<N, L, D>,
    receiver: &mut aprs_rx::Receiver,
    beacon: &mut beacon::Beacon<uv98_signaling::cmx868::hardware::CBus>,
    now: u32,
    open: bool,
    frequency: Option<u32>,
) -> Result<(), uv98_handheld_app::Error<N::Error, L::Error>> {
    let was_listening = receiver.listening();
    if let Some(packet) = receiver.service(beacon.idle_modem(), now, open, frequency) {
        app.push_aprs_packet(packet.source(), packet.information())?;
    }
    if open {
        if let Some(stats) = receiver.stats_due(now) {
            app.set_aprs_rx_stats(stats)?;
        }
    }
    if was_listening != receiver.listening() {
        app.set_aprs_rx_available(receiver.listening())?;
    }
    Ok(())
}

struct Timing;
impl Timing {
    fn new() -> Self {
        Self
    }

    fn wait_us<const US: u32>(&mut self) {
        // Startup selects nominal 150 MHz. Use the same assumed 154 MHz upper
        // bound as before, expressed in whole cycles per microsecond.
        let cycles = const {
            assert!(CORE_UPPER_HZ % 1_000_000 == 0 && US > 0);
            (CORE_UPPER_HZ / 1_000_000) * US
        };
        cortex_m::asm::delay(cycles);
    }

    fn us<const US: u32>(&mut self) {
        feed();
        self.wait_us::<US>();
    }
}
impl uv98_display::Delay for Timing {
    fn delay_ms(&mut self, ms: u32) {
        for _ in 0..ms {
            self.us::<1000>();
        }
    }
}
impl uv98_lcd_at32::BusTiming for Timing {
    fn wait(&mut self, _: uv98_lcd_at32::TimingPhase) {
        // Serviced feeds once before each bounded LCD transaction. Keep the
        // same minimum CS/DC timing without rereading watchdog state at each
        // of the three bus phases.
        self.wait_us::<1>();
    }
}
impl uv98_keyscan_at32::ScanTiming for Timing {
    fn settle(&mut self, _: uv98_keyscan_at32::SettlePhase) {
        self.us::<100>();
    }
}
impl uv98_rf_bus::Delay for Timing {
    // Experimental minimum 10 us; stock's delay(10) is NOT proven to be 10 us.
    fn wait(&mut self, _: uv98_rf_bus::Phase) {
        // Keep the same delay cycles, but do not perform watchdog register
        // checks at every bit edge. Transactions are bounded (at most 50
        // waits); the foreground feeds between bounded operations. A stuck
        // transaction must remain visible to the independent watchdog.
        self.wait_us::<10>();
    }
}

impl uv98_sidekeys_at32::PollTiming for Timing {
    fn wait_poll(&mut self) -> Result<(), uv98_sidekeys_at32::Error> {
        self.us::<1>();
        Ok(())
    }
}

fn tx_permitted<N: Bus, L: DisplayBus, D: uv98_display::Delay>(
    app: &App<N, L, D>,
    target: &View,
    profile: policy::Profile,
    input: ptt::Input,
) -> bool {
    if cfg!(feature = "channel-tx") {
        #[cfg(feature = "voice-keyer")]
        let operator = app.view_ref();
        #[cfg(not(feature = "voice-keyer"))]
        let operator = app.view_ref();
        tx_policy::authorize_target(operator, target, profile, input).is_ok()
    } else {
        tx_trial::permits(*app.view_ref(), profile, input)
            && app
                .snapshot()
                .is_some_and(|s| s.index() == 1 && tx_trial::record_permitted(s.channel))
    }
}

fn tx_hold_within_limit(timer: TxTimer, now: u32) -> bool {
    if cfg!(feature = "channel-tx") {
        timer.remaining_ms(now) != 0
    } else {
        tx_trial::hold_within_limit(timer.start_ms(), now)
    }
}

// All three immediate physical guards use the same read order and reject
// uncertain matrix and side-ladder samples, including the extended LOW path.
#[inline(never)]
fn fresh_manual_ptt(
    log: &mut TxLogger,
    side: &mut uv98_sidekeys_at32::hardware::SideAdc<Timing>,
    keys: &mut uv98_keyscan_at32::hardware::KeyScanner<Timing>,
) -> ptt::Input {
    let adc = checked(log, side.sample(), 0xE055).raw;
    let guard = keys.guard_scan();
    let lower = LOWER_PTT_ENABLED && ptt::lower_pressed(adc);
    ptt::Input {
        upper: guard.as_ref().is_ok_and(|scan| scan.ptt_pressed()),
        lower,
        clean: guard.as_ref().is_ok_and(|scan| scan.matrix_clear())
            && (ptt::side_idle(adc) || lower),
    }
}

#[cfg(feature = "voice-keyer")]
fn voice_digit(scan: Option<uv98_keyscan_at32::Scan>, adc: u16) -> Option<u8> {
    let scan = scan?;
    if scan.ptt_pressed() || !ptt::side_idle(adc) {
        return None;
    }
    match uv98_keys::stock_matrix_code(scan.matrix_raw()) {
        digit @ 0..=9 => Some(digit),
        _ => None,
    }
}

#[cfg(feature = "voice-keyer")]
#[inline(never)]
fn fresh_voice_digit(
    log: &mut TxLogger,
    side: &mut uv98_sidekeys_at32::hardware::SideAdc<Timing>,
    keys: &mut uv98_keyscan_at32::hardware::KeyScanner<Timing>,
) -> Option<u8> {
    let adc = checked(log, side.sample(), 0xE055).raw;
    voice_digit(keys.scan_idle_or_full().ok(), adc)
}

#[cfg(any(not(feature = "pa5-audio"), feature = "rf-profile"))]
#[inline(never)]
fn fresh_quiet_input(
    log: &mut TxLogger,
    side: &mut uv98_sidekeys_at32::hardware::SideAdc<Timing>,
    keys: &mut uv98_keyscan_at32::hardware::KeyScanner<Timing>,
) -> bool {
    keys.guard_scan()
        .is_ok_and(|sample| sample.matrix_clear() && !sample.ptt_pressed())
        && ptt::side_idle(checked(log, side.sample(), 0xE055).raw)
}

#[cfg(feature = "voice-keyer")]
fn voice_authorized(
    authorization: Option<tx_policy::Authorization>,
    operator: &View,
    target: Option<&(View, policy::Profile)>,
    physical_digit: Option<u8>,
) -> bool {
    match (authorization, target, physical_digit) {
        (Some(authorization), Some((target, profile)), Some(digit))
            if authorization.voice_key() == Some(digit) =>
        {
            tx_policy::authorize_voice(operator, target, profile, digit) == Ok(authorization)
        }
        _ => false,
    }
}

#[inline(never)]
fn radio_settings<N: Bus, L: DisplayBus, D: uv98_display::Delay>(
    app: &App<N, L, D>,
) -> Option<policy::Settings> {
    app.radio_config().map(|cfg| policy::Settings {
        squelch: cfg.squelch,
        mic_gain: app.view_ref().microphone_gain,
        fm_volume: cfg.fm_volume,
        am_volume: cfg.am_volume,
        squelch_delay: cfg.squelch_delay,
    })
}

#[cfg(not(feature = "pa5-audio"))]
#[inline(never)]
fn apply_saved_name<N: Bus, L: DisplayBus, D: uv98_display::Delay>(
    app: &mut App<N, L, D>,
    settings: &mut uv98_settings_store::Settings,
    stock_microphone_gain: u8,
    #[cfg(feature = "voice-keyer")] image_voice_key: Option<u8>,
) {
    let name = uv98_signaling::radio_name::RadioName::from_payload(settings.name);
    app.apply_radio_name_settings(name, settings.roger_enabled);
    app.apply_microphone_gain(settings.microphone_gain.unwrap_or(stock_microphone_gain));
    #[cfg(feature = "voice-keyer")]
    app.restore_voice_shortcut(image_voice_key, settings.voice_shortcut);
    settings.microphone_gain = Some(app.view_ref().microphone_gain);
    // Keep unsupported stock encodings untouched in external NOR.
    settings.name = name.map_or([0xff; 16], |name| name.payload());
}

#[cfg(not(feature = "pa5-audio"))]
fn rf_preferences(settings: &[policy::Overrides; 2]) -> [u8; 2] {
    settings.map(|s| {
        s.power
            + 3 * match s.modulation {
                None => 0,
                Some(Modulation::Fm) => 1,
                Some(Modulation::Am) => 2,
            }
    })
}

#[cfg(not(feature = "pa5-audio"))]
#[inline(never)]
fn restore_menu<N: Bus, L: DisplayBus, D: uv98_display::Delay>(
    app: &mut App<N, L, D>,
    bytes: &uv98_settings_store::MenuBytes,
    settings: &mut [policy::Overrides; 2],
    lights: &mut lighting::Lights,
    now: u32,
) -> bool {
    if let Some(rf) = app.restore_menu_preferences(bytes) {
        for (slot, value) in settings.iter_mut().zip(rf) {
            slot.power = value % 3;
            slot.modulation = match value / 3 {
                1 => Some(Modulation::Fm),
                2 => Some(Modulation::Am),
                _ => None,
            };
        }
        lights.set_display(app.view_ref().display_light, now);
        lights.set_keys(app.view_ref().key_light, now);
        return true;
    }
    false
}

#[inline(never)]
fn profile<N: Bus, L: DisplayBus, D: uv98_display::Delay>(
    app: &App<N, L, D>,
    settings: &[policy::Overrides; 2],
) -> Result<policy::Profile, policy::Error> {
    let cfg = radio_settings(app).ok_or(policy::Error::Settings)?;
    let view = *app.view_ref();
    let index = if view.active_slot == Slot::A { 0 } else { 1 };
    policy::profile(view, app.selected_channel(), cfg, settings[index])
        .map(|profile| profile.with_rx_tone_override(app.rx_tone_override(view)))
}

/// Project the requested slot without changing the editing/RX selection.
/// The peer's immutable record and RAM settings remain distinct from the
/// selected channel, including RX-only permission, duplex tone and power.
fn profile_for_slot<N: Bus, L: DisplayBus, D: uv98_display::Delay>(
    app: &App<N, L, D>,
    settings: &[policy::Overrides; 2],
    slot: Slot,
) -> Result<(View, policy::Profile), policy::Error> {
    let operator = *app.view_ref();
    let (target, channel) = if operator.active_slot == slot {
        (operator, app.selected_channel())
    } else {
        app.peer_radio_selection()
    };
    let cfg = radio_settings(app).ok_or(policy::Error::Settings)?;
    let profile = policy::profile(target, channel, cfg, settings[usize::from(slot == Slot::B)])?
        .with_rx_tone_override(app.rx_tone_override(target));
    Ok((target, profile))
}

#[inline(never)]
fn crossband_session<N: Bus, L: DisplayBus, D: uv98_display::Delay>(
    app: &App<N, L, D>,
    settings: &[policy::Overrides; 2],
    incoming: policy::Profile,
) -> Option<crossband::Session> {
    let (view, channel) = app.peer_radio_selection();
    let index = if view.active_slot == Slot::A { 0 } else { 1 };
    let outgoing = policy::profile(view, channel, radio_settings(app)?, settings[index])
        .ok()?
        .with_rx_tone_override(app.rx_tone_override(view));
    if view.active_slot == Slot::B {
        crossband::Session::arm(incoming, outgoing, Slot::A)
    } else {
        crossband::Session::arm(outgoing, incoming, Slot::B)
    }
}

fn relay_carrier(signal: uv98_radio_runtime::Signal) -> crossband::Carrier {
    if signal.audio_open {
        crossband::Carrier::Open
    } else if signal.squelch_open {
        crossband::Carrier::PendingTone
    } else {
        crossband::Carrier::Closed
    }
}

fn crossband_status(session: &crossband::Session, relaying: bool) -> CrossbandProbe {
    CrossbandProbe::Ready {
        a_rx: session.pair(Slot::A).receive().frequency_10hz,
        b_rx: session.pair(Slot::B).receive().frequency_10hz,
        traffic: relaying.then(|| {
            let slot = session.slot();
            let pair = session.pair(slot);
            (
                slot,
                pair.receive().frequency_10hz,
                pair.transmit().frequency_10hz,
            )
        }),
        live: LIVE_RELAY,
    }
}

#[inline(never)]
fn probe_secondary_frequency<B: uv98_diag_quiesce::RegisterIo>(
    bus: &mut B,
    words: [u16; 2],
) -> Result<bool, B::Error> {
    if bus.profile() != uv98_rf_bus::Profile::B {
        return Ok(false);
    }
    for (address, mask, expected) in [(0x33, 0x001f, 0), (0x36, 0xffff, 0x007f), (0x30, 0xffff, 0)]
    {
        if bus.read(address)? & mask != expected {
            return Ok(false);
        }
    }
    bus.write(0x38, words[0])?;
    bus.write(0x39, words[1])?;
    Ok(bus.read(0x38)? == words[0] && bus.read(0x39)? == words[1])
}

fn write_relay_register<B: uv98_diag_quiesce::RegisterIo>(
    bus: &mut B,
    address: u8,
    value: u16,
) -> Result<bool, B::Error> {
    bus.write(address, value)?;
    if matches!(address, 0x30 | 0x33 | 0x36 | 0x38 | 0x39) {
        return Ok(bus.read(address)? == value);
    }
    Ok(true)
}

#[inline(never)]
fn apply_secondary_plan<B: uv98_diag_quiesce::RegisterIo>(
    bus: &mut B,
    plan: &uv98_rf_sequence::Plan,
) -> Result<bool, B::Error> {
    use uv98_rf_sequence::Step;
    for &step in plan.operations() {
        let (register, value) = match step {
            Step::WriteA { register, value } => (register, value),
            Step::UpdateA {
                register,
                keep_mask,
                value,
            } => (register, (bus.read(register)? & keep_mask) | value),
            Step::DelayMs(ms) => {
                uv98_display::Delay::delay_ms(&mut Timing::new(), u32::from(ms));
                continue;
            }
            _ => return Ok(false),
        };
        if !write_relay_register(bus, register, value)? {
            return Ok(false);
        }
    }
    Ok(true)
}

#[inline(never)]
fn stop_relay<A: uv98_diag_quiesce::RegisterIo, B: uv98_diag_quiesce::RegisterIo>(
    radio: &mut Runtime<uv98_radio_runtime::hardware::RadioIo<A>>,
    secondary: &mut B,
) {
    // Drop the external V/U gate before touching any B register. If either
    // bus fails, the independent terminal writer still attempts both chips.
    if radio.relay_route(None).is_err() {
        stop(0xE065);
    }
    stop_secondary(secondary);
}

fn stop_secondary<B: uv98_diag_quiesce::RegisterIo>(secondary: &mut B) {
    for (reg, value) in [(0x33, 0), (0x36, 0x007f), (0x30, 0), (0x37, 0x1d00)] {
        if !matches!(write_relay_register(secondary, reg, value), Ok(true)) {
            stop(0xE065);
        }
    }
}

/// Build the volatile spectrum window from the UI's independent span/step.
/// The window is always centred on the confirmed receive frequency; refused
/// combinations never reach the protocol engine.
fn spectrum_window(
    view: &uv98_handheld_ui::controller::View,
    center_10hz: u32,
) -> Option<uv98_spectrum::Window> {
    let step = STEP_10HZ
        .get(usize::from(view.spectrum_step_index))
        .copied()?;
    let intervals = u32::from(*SPECTRUM_INTERVALS.get(usize::from(view.spectrum_span_index))?);
    let span = step.checked_mul(intervals)?;
    uv98_spectrum::Window::centered(center_10hz, span, step).ok()
}

// Keep inherited supported watchdogs fed during long foreground screen/read
// operations. These wrappers add no protocol commands and retain bus errors.
struct Serviced<T>(T);
impl<T: Bus> Bus for Serviced<T> {
    type Error = T::Error;
    fn select(&mut self) -> Result<(), Self::Error> {
        feed();
        self.0.select()
    }
    fn write(&mut self, bytes: &[u8]) -> Result<(), Self::Error> {
        feed();
        self.0.write(bytes)
    }
    fn read(&mut self, destination: &mut [u8]) -> Result<(), Self::Error> {
        for chunk in destination.chunks_mut(64) {
            feed();
            self.0.read(chunk)?;
        }
        Ok(())
    }
    fn deselect(&mut self) -> Result<(), Self::Error> {
        feed();
        self.0.deselect()
    }
}
// Only the foreground display writer updates this counter. No locking or
// timing instrumentation in the ordinary voice-keyer image.
#[cfg(feature = "lcd-profile")]
static PIXEL_CYCLES: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

impl<T: DisplayBus> DisplayBus for Serviced<T> {
    type Error = T::Error;
    fn reset(&mut self, high: bool) -> Result<(), Self::Error> {
        feed();
        self.0.reset(high)
    }
    fn command(&mut self, command: u8) -> Result<(), Self::Error> {
        feed();
        self.0.command(command)
    }
    fn data(&mut self, bytes: &[u8]) -> Result<(), Self::Error> {
        feed();
        self.0.data(bytes)
    }
    fn pixels_rgb565(&mut self, pixels: &[u16]) -> Result<(), Self::Error> {
        feed();
        self.0.pixels_rgb565(pixels)
    }
    fn queue_pixels_rgb565(&mut self, pixels: &[u16]) -> Result<(), Self::Error> {
        feed();
        self.pixel_operation(|bus| bus.queue_pixels_rgb565(pixels))
    }
    fn flush_pixels(&mut self) -> Result<(), Self::Error> {
        self.pixel_operation(|bus| bus.flush_pixels())
    }
}

impl<T: DisplayBus> Serviced<T> {
    // DMA overlaps drawing. Count the foreground cost of packing, queueing
    // and draining, never add background time twice to a batch.
    #[inline(always)]
    fn pixel_operation(
        &mut self,
        op: impl FnOnce(&mut T) -> Result<(), T::Error>,
    ) -> Result<(), T::Error> {
        #[cfg(feature = "lcd-profile")]
        let started = DWT::cycle_count();
        let result = op(&mut self.0);
        #[cfg(feature = "lcd-profile")]
        {
            use core::sync::atomic::Ordering::Relaxed;
            let delta = DWT::cycle_count().wrapping_sub(started);
            PIXEL_CYCLES.store(PIXEL_CYCLES.load(Relaxed).wrapping_add(delta), Relaxed);
        }
        result
    }
}

fn nz(value: u32) -> NonZeroU32 {
    match NonZeroU32::new(value) {
        Some(v) => v,
        None => stop(0xE002),
    }
}

#[entry]
fn main() -> ! {
    // SAFETY: startup crate provides the assembly-only __pre_init hook before
    // RAM initialization. Repeat and check takeover now that Rust RAM is valid;
    // no PAC owner/driver exists yet, and interrupts remain masked.
    {
        // SAFETY: no PAC owners exist; IRQs masked. No retained MMIO reference.
        // Each frame drains TDC; no transmission spans the clock transition.
        let mut log = Logger::new(unsafe { RawMmio::new() });
        let _ = log.configure_for_current_clock();
        event(&mut log, 0x100, [0x0000_0108, 0, 0]);
        checked(&mut log, unsafe { startup::early_quiesce() }, 0xE00F);
        event(&mut log, 0x101, [0; 3]);
        event(&mut log, 0x102, [0; 3]);
        let clocks = unsafe { startup::initialize() };
        // Even a partial transition can change APB2. Re-derive before logging.
        let _ = log.configure_for_current_clock();
        checked(&mut log, clocks, 0xE010);
        event(
            &mut log,
            0x103,
            [
                CORE_NOMINAL_HZ,
                uv98_clock_profile::APB1_HZ,
                uv98_clock_profile::APB2_HZ,
            ],
        );
    }
    let mut p = match at32f4xx_pac::at32f423::Peripherals::take() {
        Some(p) => p,
        None => stop(0xE011),
    };
    let mut core = match cortex_m::Peripherals::take() {
        Some(p) => p,
        None => stop(0xE012),
    };
    core.DCB.enable_trace();
    if !DWT::has_cycle_counter() {
        stop(0xE013);
    }
    core.DWT.set_cycle_count(0);
    core.DWT.enable_cycle_counter();
    let start = DWT::cycle_count();
    cortex_m::asm::delay(1000);
    if !DWT::cycle_counter_enabled() || DWT::cycle_count() == start {
        stop(0xE014);
    }
    let mut time = FixedCycleMillis::<CORE_NOMINAL_HZ>::new(DWT::cycle_count());

    let pins = uv98_board_pins::BoardPins::split(p.GPIOA, p.GPIOB, p.GPIOC, p.GPIOD);
    let rf = pins.reserved.with_rf(p.GPIOF);
    let diagnostic = rf.reserved.with_diagnostic(rf.control);
    let cable = diagnostic.reserved.with_boot_log();
    // SAFETY: pre-init qualified the family; clocks now stable, IRQs masked,
    // PA11/USART6 exclusively transferred from the temporary raw logger.
    let mut log = require(
        TxLogger::new_radio(p.USART6, cable.tx, uv98_clock_profile::APB2_HZ),
        0xE040,
    );
    event(&mut log, 0x104, [DWT::cycle_count(), 0, 0]);

    // SAFETY: this experimental image explicitly selects the related reference
    // pin map. Startup checked MCU identity, stopped DMA/IRQs and applied low
    // requests. PCB/electrical compatibility is NOT inferred from those checks.
    // Ownership is disjoint and shared register RMW is serialized throughout.
    let mut control = unsafe {
        uv98_diag_quiesce::hardware::Control::from_early_low_requests(
            diagnostic.control,
            &mut p.CRM,
        )
    };
    let mut primary = unsafe {
        uv98_rf_at32::hardware::PrimaryPins::from_diagnostic_takeover(rf.primary, &mut p.CRM)
    }
    .into_bus(Timing::new());
    let mut secondary = unsafe {
        uv98_rf_at32::hardware::SecondaryPins::from_diagnostic_takeover(rf.secondary, &mut p.CRM)
    }
    .into_bus(Timing::new());
    event(&mut log, 0x110, [0; 3]);
    let mut shutdown = checked(
        &mut log,
        uv98_diag_quiesce::Shutdown::new(&mut primary, &mut secondary, &mut control),
        0xE020,
    );
    checked(&mut log, shutdown.run_once(), 0xE021);
    event(&mut log, 0x111, [0; 3]);

    // SAFETY: startup deasserted CS/released matrix, stopped inherited masters,
    // and selected the checked 150/37.5/75 MHz profile. Reference wiring/mode/strap
    // and timing remain experimental hardware assumptions, stated in the README.
    let nor = unsafe {
        uv98_board_at32::hardware::Spi2Nor::from_quiescent(
            p.SPI2,
            pins.nor,
            &mut p.CRM,
            uv98_board_at32::Config {
                // Diagnostic timing experiment: APB1 37.5 MHz / 8 = 4.6875 MHz, below stock 12 MHz.
                divider: uv98_board_at32::Divider::Div8,
                mode: uv98_board_at32::Mode::Mode0,
                poll_budget: nz(10_000),
            },
        )
    };
    let lcd = unsafe {
        uv98_lcd_at32::hardware::Spi3Lcd::from_quiescent(
            p.SPI3,
            pins.lcd,
            &mut p.CRM,
            uv98_lcd_at32::Config {
                // Stay below the stock LCD clock (12 MHz) on unknown panel revisions.
                // APB1 / 4 = 9.375 MHz. Panel throughput needs a physical test.
                divider: uv98_lcd_at32::Divider::Div4,
                mode: uv98_lcd_at32::Mode::Mode0,
                poll_budget: nz(10_000),
            },
            Timing::new(),
        )
    };
    #[cfg(feature = "lcd-dma")]
    let lcd = {
        let mut lcd = lcd;
        // SAFETY: startup quiesced inherited bus masters, interrupts are
        // masked, DMA1 is moved exclusively to LCD, no other DMA1 users.
        checked(
            &mut log,
            unsafe { lcd.enable_dma(p.DMA1, &mut p.CRM) },
            0xE034,
        );
        // SAFETY: CS is still high, SPI3 and DMA1 exclusively held by lcd.
        let probe = checked(&mut log, unsafe { lcd.qualify_dma() }, 0xE034);
        event(&mut log, 0x17b, probe);
        lcd
    };
    let mut keys = unsafe {
        uv98_keyscan_at32::hardware::KeyScanner::from_quiescent(
            pins.keyscan,
            &mut p.CRM,
            Timing::new(),
        )
    };
    // Read-only observations after all pin constructors, while every driver is
    // idle and IRQs/DMA remain disabled. No raw register reference is retained.
    // The STS read is diagnostic only; no DT/receive register is touched here.
    let (spi2_registers, gpiob_registers, gpiob_levels) = unsafe {
        (
            [
                core::ptr::read_volatile(0x4000_3800 as *const u32),
                core::ptr::read_volatile(0x4000_3804 as *const u32),
                core::ptr::read_volatile(0x4000_3808 as *const u32),
            ],
            [
                core::ptr::read_volatile(0x4002_0400 as *const u32),
                core::ptr::read_volatile(0x4002_0408 as *const u32),
                core::ptr::read_volatile(0x4002_0424 as *const u32),
            ],
            [
                core::ptr::read_volatile(0x4002_0410 as *const u32),
                core::ptr::read_volatile(0x4002_0414 as *const u32),
                core::ptr::read_volatile(0x4002_040c as *const u32),
            ],
        )
    };
    event(&mut log, 0x152, spi2_registers);
    event(&mut log, 0x153, gpiob_registers);
    event(&mut log, 0x154, gpiob_levels);
    // SAFETY: fixed read-only SPI3/GPIO samples after construction. Drivers
    // are idle in this foreground context; neither RX data nor latches change.
    let (spi3_registers, lcd_pin_levels) = unsafe {
        (
            [
                core::ptr::read_volatile(0x4000_3c00 as *const u32),
                core::ptr::read_volatile(0x4000_3c04 as *const u32),
                core::ptr::read_volatile(0x4000_3c08 as *const u32),
            ],
            [
                core::ptr::read_volatile(0x4002_0410 as *const u32),
                core::ptr::read_volatile(0x4002_0010 as *const u32),
                core::ptr::read_volatile(0x4002_0810 as *const u32),
            ],
        )
    };
    event(&mut log, 0x160, spi3_registers);
    event(&mut log, 0x161, lcd_pin_levels);
    let mut nor = Serviced(nor);
    let mut prefix = [0u8; 24];
    checked(
        &mut log,
        uv98_nor_read::read(&mut nor, 0, &mut prefix),
        0xE033,
    );
    for (index, bytes) in prefix.chunks_exact(12).enumerate() {
        let words = [
            u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]),
            u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]),
            u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]),
        ];
        event(&mut log, 0x150 + index as u32, words);
    }
    let mut app = App::new(
        nor,
        Serviced(lcd),
        Timing::new(),
        require(uv98_keys::Timing::new(30, 600), 0xE030),
        expected_calibration_digest(),
    );
    event(&mut log, 0x120, [0; 3]);
    event(&mut log, 0x121, [0; 3]);
    let started = app.start_observed(0, |stage| {
        use uv98_handheld_app::StartStage::*;
        let code = match stage {
            DisplayBegin => 0x140,
            CalibrationBegin => 0x141,
            ChannelBegin => 0x142,
            RenderBegin => 0x143,
            Complete => 0x144,
        };
        event(&mut log, code, [0; 3]);
    });
    #[cfg(all(feature = "lcd-bench", feature = "lcd-dma"))]
    if let Err(uv98_handheld_app::Error::Render(uv98_handheld_ui::render::RenderError::Display(
        uv98_display::Error::Bus(e),
    ))) = &started
    {
        use uv98_lcd_at32::Error::*;
        let kind = match e {
            DmaTimeout => 1,
            DmaFault => 2,
            DmaChannelStillEnabled => 3,
            Timeout(_) => 4,
            Status(s) => 0x10000 | s,
            Poisoned => 5,
            DmaUnavailable => 6,
        };
        // SAFETY: read-only after the first failed frame, before termination.
        event(&mut log, 0x17c, unsafe {
            [
                kind,
                core::ptr::read_volatile(0x40026034 as *const u32),
                core::ptr::read_volatile(0x40003c08 as *const u32),
            ]
        });
    }
    checked(&mut log, started, 0xE031);
    // UI must distinguish an editable lower-key assignment from a physically
    // identified input source. The constant stays None until the board trace
    // proves which ADC code belongs to that key.
    checked(
        &mut log,
        app.set_lower_side_mapped(LOWER_PTT_ENABLED),
        0xE032,
    );
    event(
        &mut log,
        0x122,
        [
            app.status()
                .calibration_matches_backup
                .map(u32::from)
                .unwrap_or(2),
            0,
            0,
        ],
    );
    event(&mut log, 0x123, [0; 3]);
    checked(&mut log, shutdown.verify_off(), 0xE022);
    // Drop the diagnostic owner while all paths are off, then transfer every
    // GPIO token into the operational driver. Chip B remains asleep throughout.
    drop(shutdown);
    if app.status().calibration_matches_backup != Some(true) {
        stop(0xE050);
    }
    // Physical SPI3 + DWT, same 81-bin input on every run. RF is still
    // quiescent, the backlight is off and UART emission is outside timing.
    #[cfg(feature = "lcd-bench")]
    {
        use core::sync::atomic::Ordering::Relaxed;
        let start = core::cell::Cell::new(0u32);
        let measured = app.benchmark_graph(
            || {
                PIXEL_CYCLES.store(0, Relaxed);
                start.set(DWT::cycle_count());
            },
            || {
                let cycles = DWT::cycle_count().wrapping_sub(start.get());
                event(&mut log, 0x17a, [60, cycles, PIXEL_CYCLES.load(Relaxed)]);
            },
        );
        checked(&mut log, measured, 0xE035);
    }
    let radio_pins = cable.reserved.with_radio(control.into_pins());
    let radio_control = checked(
        &mut log,
        unsafe {
            uv98_radio_runtime::hardware::Control::from_shutdown(radio_pins.control, &mut p.CRM)
        },
        0xE051,
    );
    let (tuner_pins, reserved) = radio_pins.reserved.with_shortwave();
    let (gps_pins, modem_pins, _reserved) = reserved.with_auxiliary();
    #[cfg(feature = "voice-keyer")]
    let voice_config = voice_clip::config();
    #[cfg(feature = "voice-keyer")]
    let image_voice_key = voice_config.and_then(|config| config.key);
    #[cfg(feature = "voice-keyer")]
    let voice_delay_ms = voice_config.map_or(0, |config| config.delay_ms);
    #[cfg(feature = "voice-keyer")]
    let mut voice_keyer = {
        let (pins, _reserved) = _reserved.with_rx_audio();
        voice_keyer::Keyer::new(
            pins,
            p.DAC,
            p.TMR2,
            &mut p.CRM,
            &mut core.NVIC,
            voice_config.and_then(|_| voice_clip::samples()),
        )
        .unwrap_or_else(|| stop(0xE068))
    };
    #[cfg(feature = "pa5-audio")]
    let mut audio_capture = {
        let (audio_pins, _reserved) = _reserved.with_rx_audio();
        // PA5/DAC are exclusively owned by the passive diagnostic. GPS IRQ
        // accesses USART2 only and cannot modify GPIOA/CRM or ADC1.
        let input = checked(
            &mut log,
            unsafe {
                uv98_sidekeys_at32::hardware::RxAudioInput::prepare(audio_pins, p.DAC, &mut p.CRM)
            },
            0xE05E,
        );
        audio_capture::Capture::new(input)
    };
    let mut gps = unsafe { uv98_gps_at32::Gps::new(gps_pins) };
    let mut aprs_raw = [0xffu8; 198];
    let read_aprs_config = app.read_auxiliary_config(3120, &mut aprs_raw);
    let aprs_config = if read_aprs_config {
        uv98_signaling::aprs::Config::from_stock_tail(&aprs_raw).ok()
    } else {
        None
    };
    if let Some(config) = aprs_config {
        app.set_aprs_identity(*config.source.callsign(), config.source.ssid());
    }
    let mut beacon = unsafe { beacon::Beacon::new(modem_pins, aprs_config, aprs_raw[193].min(7)) };
    let mut smart = SmartBeacon::new();
    let mut packet_rx = aprs_rx::Receiver::new(if read_aprs_config { aprs_raw[194] } else { 0 });
    let mut gps_configuration = (false, 1u8);
    let mut gps_ui_at = 0u32;
    let mut tuner_bus = shortwave_bus::Bus::new(p.I2C1, tuner_pins, &mut p.CRM);
    let mut tuner_session: Option<shortwave::Session> = None;
    let mut tuner_mode_switch = shortwave::ModeSwitch::default();
    let mut tuner_sweep = uv98_radio_runtime::shortwave_scope::Sweep::default();
    let mut tuner_failed = None;
    let mut tuner_function = 0;
    let mut tuner_repower_at: Option<u32> = None;
    let mut side = checked(
        &mut log,
        unsafe {
            uv98_sidekeys_at32::hardware::SideAdc::from_prepared(
                radio_pins.side_adc,
                radio_pins.battery_adc,
                p.ADC1,
                p.ADCCOM,
                &mut p.CRM,
                Timing::new(),
                10_000,
            )
        },
        0xE052,
    );
    checked(
        &mut log,
        unsafe { startup::arm_independent_watchdog() },
        0xE053,
    );
    // Watchdog setup leaves PRIMASK set. Both runtime IRQ owners now exist,
    // and preinit cleared the NVIC. Drivers unmask their own lines on demand.
    unsafe {
        cortex_m::interrupt::enable();
    }
    // Load the stock name only; never write the external NOR/configuration.
    // The isolated internal journal supersedes it after an explicit menu save.
    let mut stock_name = [0xff; 16];
    let mut stock_roger = [0u8; 1];
    let _ = app.read_auxiliary_config(76, &mut stock_name);
    let _ = app.read_auxiliary_config(166, &mut stock_roger);
    let stock_microphone_gain = app
        .radio_config()
        .map(|cfg| cfg.mic_gain)
        .filter(|&gain| gain <= 31)
        .unwrap_or(16);
    app.apply_microphone_gain(stock_microphone_gain);
    #[cfg(not(feature = "pa5-audio"))]
    let mut name_store = match unsafe { uv98_settings_store::hardware::FlashStore::new(p.FLASH) } {
        Err(error @ uv98_settings_store::Error::Protection) => {
            event(&mut log, 0x125, [0, error as u32, 0]);
            None
        }
        result => Some(checked(&mut log, result, 0xE060)),
    };
    #[cfg(not(feature = "pa5-audio"))]
    let (mut saved_name_settings, journal_has_record) = {
        let loaded = name_store.as_mut().map_or(Ok(None), |store| store.load());
        // An ambiguous or protected journal cannot be repaired automatically.
        // Keep the radio usable, but disable all journal writes for this boot.
        let stored = match loaded {
            Err(error @ uv98_settings_store::Error::Conflict) => {
                event(&mut log, 0x125, [0, error as u32, 0]);
                name_store = None;
                None
            }
            result => checked(&mut log, result, 0xE061),
        };
        let settings = stored.unwrap_or(uv98_settings_store::Settings {
            name: stock_name,
            roger_enabled: stock_roger[0] == 3,
            microphone_gain: Some(app.view_ref().microphone_gain),
            positions: None,
            voice_shortcut: None,
            menu: None,
        });
        (settings, stored.is_some())
    };
    #[cfg(not(feature = "pa5-audio"))]
    {
        apply_saved_name(
            &mut app,
            &mut saved_name_settings,
            stock_microphone_gain,
            #[cfg(feature = "voice-keyer")]
            image_voice_key,
        );
        if let Some(positions) = saved_name_settings.positions {
            checked(&mut log, app.restore_positions(positions), 0xE032);
        }
    }
    #[cfg(feature = "pa5-audio")]
    app.apply_radio_name_settings(
        uv98_signaling::radio_name::RadioName::from_payload(stock_name),
        stock_roger[0] == 3,
    );
    let mut radio = Runtime::new(uv98_radio_runtime::hardware::RadioIo::new(
        primary,
        radio_control,
    ));
    let now = sample_time(&mut time);
    #[cfg(not(feature = "pa5-audio"))]
    let mut position_save = position_save::PositionSave::new(app.positions(), now);
    let calibration = match app.calibration_view() {
        Some(c) => c,
        None => stop(0xE050),
    };
    checked(&mut log, radio.cold_start(&calibration, now), 0xE054);
    // A volatile read roots the complete marker in the linked image.
    unsafe { core::ptr::read_volatile(core::ptr::addr_of!(UV98_SQL_KEY_20).cast::<u8>()) };
    // Volatile load retains this linked, inspectable release-policy record.
    let release_policy =
        unsafe { core::ptr::read_volatile(core::ptr::addr_of!(UV98_RELEASE_POLICY)) };
    event(
        &mut log,
        0x124,
        [
            release_policy[1],
            side.calibration_value() as u32,
            release_policy[2],
        ],
    );
    let mut settings = [policy::Overrides::default(); 2];
    let mut lights = lighting::Lights::new(now);
    #[cfg(not(feature = "pa5-audio"))]
    let (mut pending_menu, journal_menu_valid) = {
        let valid = saved_name_settings
            .menu
            .as_ref()
            .is_none_or(|bytes| restore_menu(&mut app, bytes, &mut settings, &mut lights, now));
        // Blank/legacy journals inherit startup defaults until an actual edit.
        let menu = app.menu_preferences(rf_preferences(&settings));
        saved_name_settings.menu = Some(menu);
        (menu, valid)
    };
    #[cfg(not(feature = "pa5-audio"))]
    if keys.scan_idle_or_full().is_ok_and(|sample| {
        !sample.ptt_pressed()
            && uv98_keys::matrix_key(sample.matrix_raw()) == Some(uv98_keys::Key::Exit)
    }) && side.sample().is_ok_and(|sample| ptt::side_idle(sample.raw))
    {
        if journal_menu_valid
            && name_store
                .as_ref()
                .is_some_and(|store| journal_has_record || store.is_erased())
        {
            operator_profile::emit(
                &mut log,
                &saved_name_settings,
                app.positions(),
                &pending_menu,
            );
        } else {
            operator_profile::unavailable(&mut log);
        }
    }
    #[cfg(not(feature = "pa5-audio"))]
    let mut menu_changed = false;
    let mut current = None;
    #[cfg(feature = "bk-dsb-lab")]
    let mut lab_status = render::BkDsbLabStatus::Reference;
    #[cfg(feature = "bk-dsb-lab")]
    let mut lab_blocked = false;
    let mut scanner = scan_flow::Scanner::new();
    let mut scope = scope::Scope::new();
    // Set only by an explicit span/step change while a sweep is active. The
    // restart waits for the acknowledged RX restoration instead of retuning an
    // owned sweep; PTT and EXIT never inherit it.
    let mut restart_spectrum = false;
    let mut spectrum_center = None;
    let mut spectrum_edge: Option<(u32, bool)> = None;
    // Pending action after the sweep's selected/original restore completes.
    let mut spectrum_intent: Option<SpectrumIntent> = None;
    let mut listen_after: Option<AfterListen> = None;
    // Publish one final stopped snapshot after the sweep ends, then stop
    // rewriting an identical snapshot every 250 ms while the scope is idle.
    let mut publish_spectrum_final = false;
    let mut spectrum_published_at = now;
    let mut tx_slot = None;
    let mut tx_authorization: Option<tx_policy::Authorization> = None;
    let mut ptt_guard = ptt::Guard::new();
    let mut end_release = ptt::EndRelease::default();
    #[cfg(feature = "voice-keyer")]
    let mut voice_hold = voice_keyer_logic::Hold::default();
    #[cfg(feature = "voice-keyer")]
    let mut voice_tx_confirmed_cycle = None;
    let mut relay_session = None;
    let mut second_rx = None;
    let mut watch_config = None;
    let mut dual_watch = None;
    let mut relay_active = false;
    let mut last_signal = None;
    let mut css = tone_search::Search::default();
    let mut css_receive = false;
    let mut css_rearm = false;
    let mut reply_window = reply::ReplyWindow::Idle;
    #[cfg(feature = "voice-keyer")]
    let mut reply_hold = voice_keyer_logic::ReplyHold::default();
    let mut signal_at = now;
    #[cfg(feature = "rx-signaling-trace")]
    let mut rx_trace_quiet_at: Option<u32> = None;
    #[cfg(feature = "rx-signaling-trace")]
    let mut rx_trace_carrier = false;
    let mut meter_floor = uv98_handheld_ui::meter::NoiseFloor::default();
    let mut meter_receive = None;
    let mut ui_rssi_at = now;
    let mut telemetry_at = now;
    let mut telemetry_samples = 4u8;
    // Reserve some of the finite logger quota for AM even after the operator
    // spends time browsing FM channels. UI/key events cannot consume it.
    let mut fm_signal_records = 0u8;
    let mut am_signal_records = 0u8;
    let mut fm_register_records = 0u8;
    let mut am_register_records = 0u8;
    let mut heartbeat_at = now;
    let mut idle = Timing::new();
    let mut adc_previous = None;
    let mut battery = uv98_sidekeys_at32::BatteryMonitor::default();
    let mut battery_sag = uv98_sidekeys_at32::BatterySag::default();
    let mut battery_at = now.wrapping_sub(250);
    let mut ui_aux = uv98_handheld_ui::input::AuxFilter::default();
    app.enable_fast_matrix_input();
    if LOWER_PTT_ENABLED {
        app.enable_fast_ptt_input();
    }
    let mut tx_tones = signaling::TransmitTones::new();
    #[cfg(not(feature = "pa5-audio"))]
    let mut ptt_reports = ptt_reports::Reports::new(uv98_boot_log::RADIO_PTT_REPORT_FRAMES);
    let mut tx_key_latched = false;
    let mut uncertain_tx_since: Option<u32> = None;
    let mut programmed_uncertain_since: Option<u32> = None;
    let mut max_loop_cycles = 0;
    let mut max_render_cycles = 0;
    let mut render_rows = 0;
    let mut loop_count = 0u32;
    let mut active_loop_us = 0u32;
    let mut redraw_since = None;
    let mut max_redraw_ms = 0u32;
    let mut ui_log = [[0; 3]; UI_LOG_LIMIT];
    let mut ui_log_len = 0;
    let mut ui_log_sent = 0;
    let mut throughput_log = None;
    // Time page changes on the actual board. A newer page supersedes an
    // unfinished one. Send one record after the last LCD batch, while idle.
    #[cfg(feature = "rf-profile")]
    let mut sweep_reports = 12u8;
    let mut page_timing = None;
    let mut completed_page = None;
    #[cfg(feature = "lcd-profile")]
    let mut lcd_meter = uv98_boot_log::lcd_profile::Meter::default();
    loop {
        let loop_started = DWT::cycle_count();
        feed();
        let mut adc = checked(&mut log, side.sample(), 0xE055);
        let key_sample = if radio.rx_active_or_starting() && ptt::side_idle(adc.raw) {
            keys.scan_with_ptt_recheck(|| {
                adc = checked(&mut log, side.sample(), 0xE055);
                ptt::side_idle(adc.raw)
            })
        } else {
            keys.scan_idle_or_full()
        };
        let adc_code = uv98_keys::stock_auxiliary_code(adc.raw);
        let mut raw = key_sample
            .as_ref()
            .ok()
            .map(|s| (s.matrix_raw(), s.ptt_pressed()));
        let input_at = sample_time(&mut time);
        // A keypad contact can change between forward/reverse scans. During
        // established voice TX, retain only fresh physical PTT for <=32 ms.
        // Never arm from this fallback or turn uncertain data into a DTMF key.
        if radio.state() == RfState::Transmitting
            && matches!(
                key_sample,
                Err(uv98_keyscan_at32::Error::UnstableMatrix { .. })
            )
        {
            let since = *uncertain_tx_since.get_or_insert(input_at);
            if input_at.wrapping_sub(since) < 32 {
                if let Ok(guard) = keys.guard_scan() {
                    raw = Some((0, guard.ptt_pressed()));
                }
            }
        } else {
            uncertain_tx_since = None;
        }
        let matrix = raw.map(|(matrix, _)| matrix);
        let view = *app.view_ref();
        #[cfg(feature = "voice-keyer")]
        let voice_session = tx_authorization.and_then(tx_policy::Authorization::voice_key);
        let tx_key = matrix.and_then(signaling::keypad).filter(|key| {
            radio.state() == RfState::Transmitting
                && (view.dtmf_enabled || *key == signaling::TxKey::Toneburst)
        });
        #[cfg(feature = "voice-keyer")]
        let tx_key = tx_key.filter(|_| voice_session.is_none());
        if tx_key.is_some() {
            tx_key_latched = true;
        }
        if matrix == Some(0) && uncertain_tx_since.is_none() {
            tx_key_latched = false;
        }
        let upper = raw.is_some_and(|(_, p)| p);
        let lower = LOWER_PTT_ENABLED && ptt::lower_pressed(adc.raw);
        let raw_ptt = ptt::Input {
            upper,
            lower,
            clean: raw.is_some_and(|(m, _)| m == 0 || tx_key.is_some())
                && (ptt::side_idle(adc.raw) || lower),
        };
        if relay_active && (upper || lower) {
            stop_relay(&mut radio, &mut secondary);
            relay_active = false;
        }
        let receive_tool_blocks_tx = matches!(
            view.screen,
            Screen::Shortwave
                | Screen::Crossband
                | Screen::RxToneSearch
                | Screen::ScanRange
                | Screen::ScanJournal
                | Screen::DtmfMemory
                | Screen::AprsRx
        ) || tuner_repower_at.is_some();
        #[cfg(feature = "bk-dsb-lab")]
        let lab_tx_blocked = {
            let ordinary_home_rx = radio.bk_dsb_tx_blocked()
                && view.screen == Screen::Home
                && view.entry.is_none()
                && !view.locked
                && view.scan == ScanState::Stopped
                && !scanner.active()
                && !scope.active()
                && !css_receive
                && !beacon.active()
                && !reply_window.active()
                && !relay_active
                && second_rx.is_none()
                && tuner_session.is_none()
                && !receive_tool_blocks_tx
                && current.and_then(|p: policy::Profile| p.receive).is_some();
            let clean_release = raw == Some((0, false))
                && !view.ptt_down
                && view.ptt_slot.is_none()
                && uncertain_tx_since.is_none()
                && ptt::side_idle(adc.raw);
            radio.service_bk_dsb_tx(
                input_at,
                view.screen == Screen::About,
                ordinary_home_rx,
                clean_release,
            )
        };
        #[cfg(not(feature = "bk-dsb-lab"))]
        let lab_tx_blocked = false;
        let tx_context_blocked =
            lab_tx_blocked || scanner.active() || scope.active() || receive_tool_blocks_tx;
        if lab_tx_blocked {
            ptt_guard.disarm();
        }
        #[cfg(feature = "bk-dsb-lab")]
        if radio.bk_dsb_mode().is_some()
            && (upper
                || ptt::lower_pressed(adc.raw)
                || matches!(key_sample, Err(uv98_keyscan_at32::Error::UnstablePtt)))
        {
            checked(&mut log, radio.stop_bk_dsb(), 0xE05B);
            lab_blocked = true;
            current = None;
            last_signal = None;
        }
        let physical_source_held = ptt_guard.observe(raw_ptt, tx_context_blocked);
        let gps_changed = gps_configuration != (view.gps_enabled, view.gps_baud);
        if gps_changed {
            gps.configure(view.gps_enabled, view.gps_baud);
            gps_configuration = (view.gps_enabled, view.gps_baud);
        }
        gps.poll(input_at, 96);
        if gps_changed || input_at.wrapping_sub(gps_ui_at) >= 500 {
            gps_ui_at = input_at;
            let status = match gps.fix(input_at) {
                Some(fix) => uv98_handheld_ui::controller::GpsStatus {
                    valid: true,
                    latitude_e7: fix.position.latitude_e7,
                    longitude_e7: fix.position.longitude_e7,
                    satellites: gps.satellites(input_at),
                    age_seconds: input_at.wrapping_sub(fix.report.received_at_ms) / 1000,
                },
                // Don't repaint the no-fix screen every second for an invisible age.
                None => uv98_handheld_ui::controller::GpsStatus::default(),
            };
            checked(&mut log, app.set_gps_status(status), 0xE032);
        }
        let guarded_target = if cfg!(feature = "channel-tx") {
            profile_for_slot(&app, &settings, tx_slot.unwrap_or(view.active_slot)).ok()
        } else {
            current.map(|p| (view, p))
        };
        let guarded_profile = guarded_target.map(|(_, profile)| profile);
        let now = sample_time(&mut time);
        let tx_timer = tx_slot.and(radio.tx_timer());
        // Stop on raw release/chord/source handoff before UI/NOR work.
        let physical_held = LIVE_TX
            && !lab_tx_blocked
            && physical_source_held
            && tx_slot.is_some()
            && tx_slot == view.ptt_slot
            && tx_timer.is_some_and(|timer| tx_hold_within_limit(timer, now))
            && !view.locked
            && guarded_target.as_ref().is_some_and(|(target, p)| {
                tx_permitted(&app, target, *p, raw_ptt)
                    && (!cfg!(feature = "channel-tx")
                        || tx_authorization.is_some_and(|a| {
                            tx_policy::authorize_target(&view, target, *p, raw_ptt) == Ok(a)
                        }))
            });
        // The extended hold never lengthens the original EOT/Roger window.
        if tx_timer.is_some_and(|timer| timer.needs_physical_hold(now)) {
            end_release.finish();
        }
        let mut tail_view = view;
        tail_view.ptt_down = false;
        tail_view.ptt_slot = None;
        let tail_permitted = LIVE_TX
            && !tx_context_blocked
            && tx_timer.is_some_and(|timer| timer.legacy_remaining_ms(now) != 0)
            && guarded_target.is_some_and(|(target, profile)| {
                tx_authorization
                    .is_some_and(|a| a.tail_configuration_valid_target(tail_view, target, profile))
            });
        let allow_tail = tail_permitted
            && !upper
            && !lower
            && matrix == Some(0)
            && uncertain_tx_since.is_none()
            && ptt::side_idle(adc.raw);
        let release_action = if end_release.active() && radio.state() == RfState::Transmitting {
            let keys = if matches!(key_sample, Err(uv98_keyscan_at32::Error::UnstablePtt)) {
                ptt::ReleaseKeys::UpperTransition
            } else if let Some((matrix, upper)) = raw {
                // Preserve the existing bounded matrix bridge only for a
                // still-held source. It cannot prove a clean release.
                ptt::ReleaseKeys::stable(
                    upper,
                    matrix == 0 && uncertain_tx_since.is_none(),
                    tx_key.is_some() || uncertain_tx_since.is_some(),
                )
            } else {
                ptt::ReleaseKeys::Invalid
            };
            Some(end_release.observe(now, keys, adc.raw, tail_permitted))
        } else {
            None
        };
        // An automatic session belongs to the operator-selected simplex channel.
        // Re-evaluate ownership before every RF tick, even during modem startup.
        let auto_channel_ready = cfg!(feature = "channel-tx")
            && !lab_tx_blocked
            && view.screen == Screen::Aprs
            && !view.locked
            && !upper
            && !lower
            && !scanner.active()
            && !scope.active()
            && !relay_active
            && second_rx.is_none()
            && tuner_session.is_none()
            && !reply_window.active()
            && guarded_profile.as_ref().is_some_and(beacon::auto_channel);
        let motion = if auto_channel_ready {
            gps.motion_fix(now)
        } else {
            None
        };
        let arm_available = motion.is_some()
            && (beacon.active()
                || (radio.state() == RfState::Receiving && current == guarded_profile));
        checked(&mut log, app.set_aprs_auto_available(arm_available), 0xE032);
        let auto_target = (view.aprs_auto_armed && auto_channel_ready).then(|| {
            (
                view.active_slot,
                view.mode,
                view.channel,
                view.zone,
                guarded_profile.map(|p| p.frequency),
            )
        });
        let auto_allowed = smart.update_arm(auto_target);
        if view.aprs_auto_armed && !auto_allowed {
            checked(&mut log, app.disarm_aprs_auto(), 0xE032);
        }
        let auto_packet_valid = smart.packet_valid(now, motion);
        let mut ptt_at_keying = false;
        let calibration = app.calibration_view().unwrap_or_else(|| stop(0xE050));
        let beacon_held = checked(
            &mut log,
            beacon.step(
                &mut radio,
                &calibration,
                now,
                guarded_profile,
                !lab_tx_blocked && view.screen == Screen::Aprs && auto_packet_valid,
                upper,
                lower,
                ptt::side_idle(adc.raw),
                if smart.pending() {
                    key_sample.as_ref().ok().map(|s| s.matrix_raw())
                } else {
                    matrix
                },
                || {
                    let side_now = side.sample().ok();
                    let keys_now = keys.guard_scan().ok();
                    ptt_at_keying = side_now.as_ref().is_some_and(|a| ptt::lower_pressed(a.raw))
                        || keys_now.as_ref().is_some_and(|s| s.ptt_pressed());
                    side_now.is_some_and(|a| ptt::side_idle(a.raw))
                        && keys_now.is_some_and(|s| s.matrix_clear() && !s.ptt_pressed())
                },
            ),
            0xE066,
        );
        if ptt_at_keying {
            checked(&mut log, app.disarm_aprs_auto(), 0xE032);
            smart.update_arm(None);
        }
        if beacon.take_finished() {
            smart.complete(
                now,
                beacon.status() == uv98_handheld_ui::controller::AprsStatus::Sent,
            );
            current = None;
            last_signal = None;
        }
        beacon.refresh(
            gps.fix(now).is_some(),
            guarded_profile.is_none_or(|profile| profile.audio.squelch != 0),
            now,
        );
        checked(&mut log, app.set_aprs_status(beacon.status()), 0xE032);
        #[cfg(feature = "voice-keyer")]
        let (voice_context, voice_held, playback) = {
            let context = !tx_context_blocked
                && !beacon.active()
                && !relay_active
                && second_rx.is_none()
                && tuner_session.is_none()
                && !reply_window.active();
            let scan = key_sample.as_ref().ok().copied();
            let digit = voice_digit(scan, adc.raw);
            let released = scan.is_some_and(|s| s.matrix_raw() == 0 && !s.ptt_pressed())
                && ptt::side_idle(adc.raw);
            let ready = context
                && view.screen == Screen::Home
                && view.entry.is_none()
                && !view.locked
                && !view.dual_watch
                && radio.state() == RfState::Receiving
                && voice_keyer.available();
            voice_hold.observe(
                now,
                if ready { view.voice_shortcut } else { None },
                digit,
                released,
            );
            let held = context
                && voice_session.is_some()
                && tx_timer.is_some_and(|timer| tx_hold_within_limit(timer, now))
                && voice_authorized(tx_authorization, &view, guarded_target.as_ref(), digit);
            let playback = checked(&mut log, voice_keyer.maintain(&mut radio, held), 0xE068);
            (ready, held, playback)
        };
        let tx_held = if beacon.active() {
            beacon_held
        } else {
            let modem_active = radio.mdc_progress().is_some();
            let programmed = !modem_active
                && radio.state() == RfState::Transmitting
                && uncertain_tx_since.is_none()
                && tx_tones.programmed_pending(tx_key);
            if !programmed && uncertain_tx_since.is_none() {
                programmed_uncertain_since = None;
            }
            let fresh_first = programmed
                || modem_active
                || (radio.state() == RfState::Transmitting && allow_tail)
                || matches!(
                    release_action,
                    Some(ptt::ReleaseAction::Wait | ptt::ReleaseAction::Tail)
                );
            #[cfg(feature = "voice-keyer")]
            let fresh_first = fresh_first
                || (voice_session.is_some() && playback == voice_keyer::Playback::Complete);
            let mut tx_sample = |fresh: bool, programmed: bool, admitted_tail: bool| {
                #[cfg(feature = "voice-keyer")]
                if let Some(digit) = voice_session {
                    use voice_keyer::Playback;
                    let held = voice_held
                        && (!fresh
                            || fresh_voice_digit(&mut log, &mut side, &mut keys) == Some(digit));
                    let now = sample_time(&mut time);
                    let held =
                        held && tx_timer.is_some_and(|timer| tx_hold_within_limit(timer, now));
                    return (
                        signaling::Sample {
                            now,
                            voice_held: held
                                && matches!(playback, Playback::Pending | Playback::Playing),
                            allow_tail: held && playback == Playback::Complete,
                        },
                        None,
                        true,
                        false,
                    );
                }
                let mut signal_voice = physical_held;
                let mut signal_tail = admitted_tail;
                let mut key = tx_key;
                let mut matrix_stable = uncertain_tx_since.is_none();
                let mut release = release_action;
                if fresh {
                    // A programmed tone or modem operation needs a fresh
                    // physical guard before it can change the RF signal.
                    let fresh_adc = checked(&mut log, side.sample(), 0xE055);
                    let release_keys = if programmed && tx_key.is_some() {
                        match keys.scan_idle_or_full() {
                            Ok(scan) => {
                                programmed_uncertain_since = None;
                                let matrix = scan.matrix_raw();
                                key = signaling::keypad(matrix);
                                ptt::ReleaseKeys::stable(
                                    scan.ptt_pressed(),
                                    matrix == 0,
                                    key == tx_key,
                                )
                            }
                            Err(uv98_keyscan_at32::Error::UnstableMatrix { .. }) => {
                                matrix_stable = false;
                                let at = sample_time(&mut time);
                                let since = *programmed_uncertain_since.get_or_insert(at);
                                match keys.guard_scan() {
                                    Ok(guard) if at.wrapping_sub(since) < 32 => {
                                        ptt::ReleaseKeys::stable(guard.ptt_pressed(), false, true)
                                    }
                                    _ => ptt::ReleaseKeys::Invalid,
                                }
                            }
                            Err(uv98_keyscan_at32::Error::UnstablePtt) => {
                                ptt::ReleaseKeys::UpperTransition
                            }
                            Err(_) => ptt::ReleaseKeys::Invalid,
                        }
                    } else {
                        match keys.guard_scan() {
                            Ok(guard) => {
                                if programmed && guard.matrix_clear() {
                                    programmed_uncertain_since = None;
                                }
                                ptt::ReleaseKeys::stable(
                                    guard.ptt_pressed(),
                                    guard.matrix_clear(),
                                    false,
                                )
                            }
                            Err(uv98_keyscan_at32::Error::UnstablePtt) => {
                                ptt::ReleaseKeys::UpperTransition
                            }
                            Err(_) => ptt::ReleaseKeys::Invalid,
                        }
                    };
                    let input = release_keys.immediate(fresh_adc.raw, LOWER_PTT_ENABLED);
                    let same_source = ptt_guard.observe(input, tx_context_blocked);
                    signal_voice &= same_source && input.clean;
                    if programmed {
                        signal_tail = tail_permitted
                            && (admitted_tail || physical_held)
                            && matrix_stable
                            && key.is_none();
                    }
                    signal_tail &= input.clean
                        && !input.upper
                        && !input.lower
                        && ptt::side_idle(fresh_adc.raw);
                    if release.is_some() {
                        let at = sample_time(&mut time);
                        release = Some(end_release.observe(
                            at,
                            release_keys,
                            fresh_adc.raw,
                            tail_permitted,
                        ));
                    }
                }
                if let Some(action) = release {
                    signal_voice = action == ptt::ReleaseAction::Voice && tx_slot == view.ptt_slot;
                    signal_tail = action == ptt::ReleaseAction::Tail;
                }
                let now = sample_time(&mut time);
                let within_limit = tx_timer.is_some_and(|timer| tx_hold_within_limit(timer, now));
                let within_tail = tx_timer.is_some_and(|timer| timer.legacy_remaining_ms(now) != 0);
                (
                    signaling::Sample {
                        now,
                        voice_held: signal_voice && within_limit,
                        allow_tail: signal_tail && within_tail,
                    },
                    key,
                    matrix_stable,
                    within_tail && release == Some(ptt::ReleaseAction::Wait),
                )
            };
            let (first, key, matrix_stable, waiting) =
                tx_sample(fresh_first, programmed, allow_tail);
            // A release observed by the newer programmed-key check may start
            // an end burst. Carry that permission through its fresh slices.
            let admitted_tail = first.allow_tail;
            let slice_at = DWT::cycle_count();
            let result = if waiting {
                Ok(true)
            } else {
                tx_tones.step_pass(
                    &mut radio,
                    first,
                    signaling::ToneInput {
                        key,
                        memory: app.dtmf_memory(),
                        matrix_stable,
                    },
                    signaling::mdc_config(&view, tx_slot.unwrap_or(view.active_slot)),
                    view.roger_name(),
                    || {
                        if DWT::cycle_count().wrapping_sub(slice_at) >= CORE_NOMINAL_HZ / 125 {
                            return None;
                        }
                        feed();
                        let (sample, _, _, waiting) = tx_sample(true, false, admitted_tail);
                        (!waiting).then_some(sample)
                    },
                )
            };
            checked(&mut log, result, 0xE065)
        };
        #[cfg(feature = "voice-keyer")]
        let tx_held = if tx_held
            && playback == voice_keyer::Playback::Pending
            && radio.state() == RfState::Transmitting
            && voice_keyer_logic::lead_in_ready(
                voice_tx_confirmed_cycle,
                voice_delay_ms,
                DWT::cycle_count(),
                voice_held,
                radio.mdc_progress().is_none() && tx_tones.voice_path_idle(),
            ) {
            let fresh = fresh_voice_digit(&mut log, &mut side, &mut keys);
            let at = sample_time(&mut time);
            fresh == voice_session
                && checked(
                    &mut log,
                    voice_keyer.start(&mut radio, tx_timer.map_or(0, |t| t.remaining_ms(at))),
                    0xE068,
                )
        } else {
            tx_held
        };
        // Foreground signaling may perform bounded SPI work. Re-evaluate TOT
        // against elapsed time rather than the timestamp before that work.
        let now = sample_time(&mut time);
        let (now, same_physical_ptt) =
            if physical_held && tx_timer.is_some_and(|timer| timer.needs_physical_hold(now)) {
                // The extra interval accepts only fresh evidence of the SAME
                // hardware PTT, never the release bridge, modem or voice keyer.
                let input = fresh_manual_ptt(&mut log, &mut side, &mut keys);
                let held = ptt_guard.observe(input, tx_context_blocked);
                (sample_time(&mut time), held)
            } else {
                (now, false)
            };
        tx_tones.applied_at(now);
        let mut tx_ended = checked_tick(
            &mut log,
            radio.tick_with_physical_hold(now, tx_held && !lab_tx_blocked, same_physical_ptt),
        )
        .tx_ended;
        if !tx_ended && (end_release.waiting() || release_action == Some(ptt::ReleaseAction::Wait))
        {
            // Even if the fresh guard recovered a held button, the earlier
            // ambiguous scan must not force a PTT-up event in the UI tracker.
            idle.us::<100>();
            continue;
        }
        // Keep the short TX configuration slice and fresh guard per operation.
        let burst_started = DWT::cycle_count();
        for _ in 0..7 {
            let now = sample_time(&mut time);
            if beacon.active()
                || !radio.tx_active_or_starting()
                || !radio.configuration_step_ready(now)
                || DWT::cycle_count().wrapping_sub(burst_started) >= CORE_NOMINAL_HZ / 500
            {
                break;
            }
            feed();
            #[cfg(feature = "voice-keyer")]
            if let Some(digit) = voice_session {
                let fresh = fresh_voice_digit(&mut log, &mut side, &mut keys);
                let held = voice_held && fresh == Some(digit);
                let now = sample_time(&mut time);
                let held = held && tx_timer.is_some_and(|t| tx_hold_within_limit(t, now));
                tx_ended = checked_tick(&mut log, radio.tick(now, held)).tx_ended;
                continue;
            }
            let input = fresh_manual_ptt(&mut log, &mut side, &mut keys);
            let same_source = ptt_guard.observe(input, tx_context_blocked);
            let now = sample_time(&mut time);
            let guarded_target = if cfg!(feature = "channel-tx") {
                profile_for_slot(&app, &settings, tx_slot.unwrap_or(view.active_slot)).ok()
            } else {
                current.map(|p| (view, p))
            };
            let held = LIVE_TX
                && !lab_tx_blocked
                && same_source
                && tx_slot.is_some()
                && tx_slot == view.ptt_slot
                && tx_timer.is_some_and(|timer| tx_hold_within_limit(timer, now))
                && !view.locked
                && guarded_target.as_ref().is_some_and(|(target, p)| {
                    tx_permitted(&app, target, *p, input)
                        && (!cfg!(feature = "channel-tx")
                            || tx_authorization.is_some_and(|a| {
                                tx_policy::authorize_target(&view, target, *p, input) == Ok(a)
                            }))
                });
            let now = sample_time(&mut time);
            tx_ended = checked_tick(&mut log, radio.tick(now, held)).tx_ended;
        }
        #[cfg(feature = "voice-keyer")]
        if voice_session.is_some()
            && voice_tx_confirmed_cycle.is_none()
            && radio.state() == RfState::Transmitting
        {
            // The executor completed the TX plan and its readbacks, including
            // the setup slice above. The TOT was armed before that plan.
            voice_tx_confirmed_cycle = Some(DWT::cycle_count());
        }
        if tx_ended {
            end_release.finish();
            #[cfg(not(feature = "pa5-audio"))]
            if let Some(report) = tx_tones.take_ptt_id_trace() {
                ptt_reports.push(report);
            }
            #[cfg(feature = "voice-keyer")]
            {
                voice_tx_confirmed_cycle = None;
                let completed_held = voice_session.filter(|&digit| {
                    if !voice_held || playback != voice_keyer::Playback::Complete {
                        return false;
                    }
                    let scan = keys.scan_idle_or_full().ok();
                    let adc = checked(&mut log, side.sample(), 0xE055).raw;
                    voice_digit(scan, adc) == Some(digit)
                });
                reply_hold = voice_keyer_logic::ReplyHold::new(completed_held);
            }
            #[cfg(feature = "voice-keyer")]
            if voice_session.is_some() {
                checked(&mut log, voice_keyer.maintain(&mut radio, false), 0xE068);
                voice_keyer.reset();
            }
            ptt_guard.disarm();
            if tx_slot.is_some() {
                battery_sag.end_tx();
            }
            tx_slot = None;
            tx_authorization = None;
            current = None;
            last_signal = None;
            reply_window = reply::ReplyWindow::Idle;
            if view.screen == Screen::Home
                && !tx_context_blocked
                && !relay_active
                && second_rx.is_none()
                && !beacon.active()
                && tuner_session.is_none()
            {
                if let Some(profile) = profile(&app, &settings).ok() {
                    if let Some(rx) = profile.receive {
                        let calibration = app.calibration_view().unwrap_or_else(|| stop(0xE050));
                        if uv98_rf_sequence::receive(&calibration, rx).is_ok() {
                            let now = sample_time(&mut time);
                            checked(&mut log, radio.receive(&calibration, rx, now), 0xE058);
                            current = Some(profile);
                            reply_window = reply::ReplyWindow::Tuning;
                            telemetry_samples = 4;
                        }
                    }
                }
            }
        }
        let started_release_rx = tx_ended && reply_window.active();
        // A just-unkeyed receiver can execute its first non-transmitting
        // operations in this same pass. Preserve all explicit settle waits.
        if !beacon.active() && radio.state() == RfState::Configuring {
            let burst_started = DWT::cycle_count();
            let advanced = signaling::advance_receive(&mut radio, || {
                if DWT::cycle_count().wrapping_sub(burst_started) >= CORE_NOMINAL_HZ / 125 {
                    return None;
                }
                feed();
                Some(sample_time(&mut time))
            });
            checked_tick(&mut log, advanced);
        }
        let quiet_input = raw == Some((0, false))
            && uncertain_tx_since.is_none()
            && !lower
            && ptt::side_idle(adc.raw);
        #[cfg(feature = "voice-keyer")]
        let reply_held = reply_window.active()
            && reply_hold.observe(voice_digit(key_sample.as_ref().ok().copied(), adc.raw));
        #[cfg(feature = "voice-keyer")]
        let reply_input_quiet = quiet_input || reply_held;
        #[cfg(not(feature = "voice-keyer"))]
        let reply_input_quiet = quiet_input;
        let mut observed_release_rx = false;
        if reply_window.active() {
            let now = sample_time(&mut time);
            if reply_window.sample_due(now, radio.state() == RfState::Receiving)
                && reply_input_quiet
            {
                if let Some(p) = current {
                    let tone = p.receive.map_or(0, |rx| rx.tone);
                    let observed = if p.audio.modulation == Modulation::Fm {
                        radio.observe_signaling_for_slot(p.audio, tone, view.active_slot)
                    } else {
                        radio.observe(p.audio, tone)
                    };
                    let signal = checked(&mut log, observed, 0xE05A);
                    reply_window.observed(now, signal.audio_open);
                    last_signal = Some(signal);
                    signal_at = now;
                    observed_release_rx = true;
                }
            }
        }
        // UART logging can block for a frame; physical TX release is handled
        // first. Side-button identities are still telemetry, not inferred PTTs.
        if !radio.tx_active_or_starting()
            && !beacon.active()
            && !reply_window.active()
            && view.screen != Screen::AprsRx
            && adc_previous != Some((adc_code, upper))
        {
            event(
                &mut log,
                0x171,
                [u32::from(adc.raw), u32::from(adc_code), u32::from(upper)],
            );
            adc_previous = Some((adc_code, upper));
        }
        // Lower PTT uses the isolated ADC window directly in both directions.
        // The auxiliary filter must not retain it after physical release.
        let auxiliary = uv98_keys::auxiliary_key(adc.raw)
            .filter(|key| !LOWER_PTT_ENABLED || *key != uv98_keys::Key::Aux16);
        let stable_aux = ui_aux.sample(input_at, auxiliary);
        let sample = match raw {
            Some(_) if LOWER_PTT_ENABLED && (upper || lower) && !raw_ptt.clean => {
                InputSample::Unstable
            }
            Some((matrix, ptt_pressed)) => InputSample::WithAux {
                matrix: if tx_key_latched { 0 } else { matrix },
                ptt_pressed,
                aux: if lower {
                    Some(uv98_keys::Key::Aux16)
                } else if matrix == 0 && !(LOWER_PTT_ENABLED && upper) {
                    stable_aux
                } else {
                    None
                },
            },
            None if matches!(
                key_sample,
                Err(uv98_keyscan_at32::Error::UnstableMatrix { .. })
            ) =>
            {
                InputSample::MatrixTransition
            }
            None => InputSample::Unstable,
        };
        #[cfg(feature = "voice-keyer")]
        let sample = if voice_session.is_some() || reply_held {
            InputSample::Unstable
        } else {
            sample
        };
        let now = sample_time(&mut time);
        // Any physical side-key activity cancels a sweep. PTT cannot turn this
        // cancellation into transmission; the guard requires a later release
        // and a new eligible edge on the normal channel screen. Side activity
        // also cancels a queued span/step restart: the pending restore still
        // ends with StopReason::Exit, which must not be read as restart intent.
        let side_activity = upper || lower;
        if side_activity {
            restart_spectrum = false;
            if matches!(spectrum_intent, Some(SpectrumIntent::SkipListen(_))) {
                spectrum_intent = None;
            }
        }
        scope.event(now, spectrum::Event::Ptt(side_activity));
        let update = checked(&mut log, app.sample(input_at, sample), 0xE032);
        #[cfg(feature = "bk-dsb-lab")]
        let lab_tx_blocked = {
            if app.view_ref().screen == Screen::About {
                radio.inhibit_bk_dsb_tx();
                ptt_guard.disarm();
            }
            lab_tx_blocked || radio.bk_dsb_tx_blocked()
        };
        #[cfg(not(feature = "pa5-audio"))]
        {
            // Some requests apply later in this pass. Take a snapshot after the
            // final application, on the next pass without an outstanding request.
            menu_changed |= update.rendered || update.request.is_some();
        }
        if app.view_ref().screen != view.screen {
            page_timing = Some((app.view_ref().screen, input_at, None));
            // Show the new page title before the rest of this foreground RX
            // pass. One short LCD window leaves the queue resumable on input.
            if update.request.is_none()
                && app.view_ref().screen != Screen::Home
                && raw == Some((0, false))
                && ptt::side_idle(adc.raw)
                && radio.state() == RfState::Receiving
                && !scanner.active()
                && !scope.active()
                && !beacon.active()
                && !packet_rx.listening()
                && !relay_active
            {
                let progress = checked(&mut log, app.render_step(4), 0xE032);
                if progress.rows != 0 {
                    let first = sample_time(&mut time).wrapping_sub(input_at);
                    page_timing = Some((app.view_ref().screen, input_at, Some(first)));
                }
            }
        } else if update.rendered {
            page_timing = None;
        }
        if reply_window.active() {
            if reply_input_quiet
                && current.is_some()
                && update.request.is_none()
                && !update.cancel_temporary
                && !update.ptt_tx_requested
                && !update.channel_changed
                && !update.zone_changed
                && !update.slot_changed
            {
                // The first status can precede the repeater's carrier or tone.
                // Keep polling before LCD/UART work until audio opens or the
                // window expires. The normal input path still runs every pass.
                #[cfg(not(feature = "pa5-audio"))]
                position_save.observe(None, input_at);
                idle.us::<100>();
                continue;
            }
            reply_window = reply::ReplyWindow::Idle;
        }

        #[cfg(not(feature = "pa5-audio"))]
        {
            if menu_changed && update.request.is_none() {
                pending_menu = app.menu_preferences(rf_preferences(&settings));
                menu_changed = false;
            }
            let view = app.view_ref();
            let (name, enabled) = view.radio_name_settings();
            let mut desired = uv98_settings_store::Settings {
                name: name.map_or([0xff; 16], |name| name.payload()),
                roger_enabled: enabled,
                microphone_gain: Some(view.microphone_gain),
                positions: saved_name_settings.positions,
                voice_shortcut: saved_name_settings.voice_shortcut,
                menu: Some(pending_menu),
            };
            #[cfg(feature = "voice-keyer")]
            {
                desired.voice_shortcut = view
                    .voice_shortcut_overridden
                    .then_some(view.voice_shortcut);
            }
            let explicit = desired != saved_name_settings;
            // Hardware thresholds still run at SQL 0. The speaker can be open
            // on noise in this mode or in monitor, so use the actual carrier.
            let forced_open = current.is_some_and(|p| p.audio.monitor || p.audio.squelch == 0);
            let quiet_radio = radio.state() == RfState::Off
                || (radio.state() == RfState::Receiving
                    && now.wrapping_sub(signal_at) < 100
                    && last_signal.is_some_and(|s| {
                        position_save::rx_quiet(s.status_0c, s.audio_open, forced_open)
                    }));
            let save_allowed = radio.initialized()
                && matches!(radio.state(), RfState::Receiving | RfState::Off)
                && !matches!(view.screen, Screen::AprsRx | Screen::Shortwave)
                && quiet_input
                && !scope.active()
                && !scanner.active()
                && !relay_active
                && second_rx.is_none()
                && !beacon.active()
                && !packet_rx.listening()
                && tuner_session.is_none()
                && update.request.is_none()
                && update.pressed.is_none()
                && !update.cancel_temporary
                && !update.ptt_tx_requested
                && !update.channel_changed
                && !update.zone_changed
                && !update.slot_changed
                && !started_release_rx
                && !css_receive;
            let position_eligible = save_allowed
                && quiet_radio
                && name_store.is_some()
                && matches!(view.screen, Screen::Home | Screen::Menu)
                && view.entry.is_none()
                && view.cb.is_none()
                && view.scan == ScanState::Stopped;
            let positions = position_save.observe(position_eligible.then(|| app.positions()), now);
            if let Some(positions) = positions {
                desired.positions = Some(positions);
            }
            let write = position_save::admit_write(
                explicit || positions.is_some(),
                save_allowed && (quiet_radio || name_store.is_none()),
                name_store.is_some(),
                || {
                    // Recheck carrier and both PTT inputs before stopping RX.
                    !checked(&mut log, radio.carrier_present(), 0xE05A)
                        && fresh_quiet_input(&mut log, &mut side, &mut keys)
                },
            );
            if write != position_save::Write::Deferred {
                // Saving never overlaps RF transmission or a shared bus owner.
                // Stop includes readback of PA/gate registers. Resume RX on the
                // next foreground pass, with a fresh clock and input sample.
                if name_store.is_some() {
                    checked(&mut log, radio.stop(), 0xE057);
                }
                feed();
                let saved = name_store.as_mut().map(|store| store.save(desired));
                let confirmed = matches!(saved, Some(Ok(())));
                feed();
                if confirmed {
                    saved_name_settings = desired;
                } else {
                    if let Some(Err(error)) = saved {
                        event(
                            &mut log,
                            0x125,
                            [if explicit { 1 } else { 2 }, error as u32, 0],
                        );
                    }
                    // A failing final readback may follow a durable commit.
                    // Reconcile from the journal but never report a confirmed save.
                    if let Some(Ok(Some(stored))) = name_store.as_mut().map(|store| store.load()) {
                        let previous = saved_name_settings.menu;
                        saved_name_settings = stored;
                        saved_name_settings.menu = stored
                            .menu
                            .filter(|bytes| {
                                restore_menu(&mut app, bytes, &mut settings, &mut lights, now)
                            })
                            .or(previous);
                    }
                    if matches!(saved, Some(Err(uv98_settings_store::Error::Protection))) {
                        name_store = None;
                    }
                }
                if positions.is_some() {
                    position_save.attempted(now, saved_name_settings.positions);
                }
                if explicit && !confirmed {
                    if let Some(bytes) = &saved_name_settings.menu {
                        restore_menu(&mut app, bytes, &mut settings, &mut lights, now);
                    }
                    pending_menu = app.menu_preferences(rf_preferences(&settings));
                    saved_name_settings.menu = Some(pending_menu);
                    apply_saved_name(
                        &mut app,
                        &mut saved_name_settings,
                        stock_microphone_gain,
                        #[cfg(feature = "voice-keyer")]
                        image_voice_key,
                    );
                }
                if explicit {
                    checked(&mut log, app.report_name_save(confirmed), 0xE032);
                }
                if saved.is_some() {
                    current = None;
                    last_signal = None;
                    continue;
                }
            } else {
                if positions.is_some() {
                    position_save.observe(None, now);
                }
                checked(&mut log, app.report_name_save_pending(explicit), 0xE032);
            }
        }
        #[cfg(feature = "pa5-audio")]
        {
            let allowed = app.view_ref().screen == Screen::About
                && !app.view_ref().locked
                && !upper
                && ptt::side_idle(adc.raw)
                && radio.state() == RfState::Receiving
                && !scanner.active()
                && !scope.active()
                && !relay_active
                && !beacon.active();
            feed();
            let captured = checked(
                &mut log,
                audio_capture.key(
                    update.pressed,
                    allowed,
                    &mut side,
                    current,
                    radio.audio_open(),
                ),
                0xE05E,
            );
            feed();
            app.set_audio_capture(audio_capture.view());
            if captured {
                continue;
            }
        }
        if let Some(key) = update.pressed.filter(|_| {
            cfg!(feature = "verbose-runtime") && !beacon.active() && ui_log_len < ui_log.len()
        }) {
            let v = *app.view_ref();
            // USART6 waits for all 47 bytes to finish. Queue the snapshot at
            // the event so key repeats do not stall the LCD pass or RF work.
            ui_log[ui_log_len] = [
                uv98_handheld_app::key_code(key),
                v.screen as u32,
                v.channel.map(u32::from).unwrap_or(u32::MAX),
            ];
            ui_log_len += 1;
        }
        // Preserve the explicitly historical trial's selected-A allowlist.
        // The ordinary channel-TX build never changes focus for a PTT press.
        #[cfg(feature = "upper-exo-tx-trial")]
        if update.ptt_tx_requested && !lab_tx_blocked && ptt_guard.allow_edge() {
            if let Some(slot) = update.ptt_slot {
                checked(&mut log, app.select_slot(slot), 0xE032);
            }
        }
        let index = if app.view_ref().active_slot == Slot::A {
            0
        } else {
            1
        };
        #[cfg(feature = "bk-dsb-lab")]
        {
            let selected = app.view_ref();
            let lab_open = selected.screen == Screen::About;
            let active = radio.bk_dsb_mode();
            if lab_open || active.is_some() {
                let rx = current.and_then(|p| p.receive);
                let owned = selected.mode == uv98_handheld_ui::controller::Mode::Vfo
                    && !selected.reverse
                    && rx.is_some_and(|r| r.frequency_10hz == selected.vfo_10hz)
                    && !selected.locked
                    && selected.entry.is_none()
                    && selected.scan == ScanState::Stopped
                    && !scanner.active()
                    && !scope.active()
                    && !beacon.active()
                    && !relay_active
                    && second_rx.is_none()
                    && tuner_session.is_none()
                    && tuner_repower_at.is_none()
                    && !css_receive
                    && !packet_rx.listening()
                    && !reply_window.active()
                    && !update.cancel_temporary
                    && update.request.is_none();
                let input_released = raw.is_some_and(|(_, ptt)| !ptt)
                    && !ptt::lower_pressed(adc.raw)
                    && ptt::side_idle(adc.raw)
                    && !update.ptt_tx_requested;
                let controls = bk_dsb_lab::Controls {
                    on_lab_page: lab_open,
                    owned,
                    rf_ready: radio.state() == RfState::Receiving,
                    input_released,
                    key: update.pressed,
                };
                if !lab_open || update.pressed == Some(uv98_keys::Key::Digit0) {
                    lab_blocked = false;
                } else if upper || ptt::lower_pressed(adc.raw) {
                    lab_blocked = true;
                }
                match controls.action(active) {
                    bk_dsb_lab::Action::Keep => {}
                    bk_dsb_lab::Action::Start(mode) => {
                        let request = rx.unwrap();
                        checked(
                            &mut log,
                            radio.start_bk_dsb(mode, request.frequency_10hz),
                            0xE05B,
                        );
                        current = None;
                        last_signal = None;
                        lab_blocked = false;
                    }
                    bk_dsb_lab::Action::Stop => {
                        checked(&mut log, radio.stop_bk_dsb(), 0xE05B);
                        current = None;
                        last_signal = None;
                    }
                    bk_dsb_lab::Action::Blocked => lab_blocked = true,
                }
            } else {
                lab_blocked = false;
            }
        }
        let mut action = scan_flow::Action::None;
        if update.cancel_temporary {
            settings[index].monitor = false;
            // EXIT/PTT cancels any queued restart even if the in-flight restore
            // still completes with StopReason::Exit.
            restart_spectrum = false;
            checked(&mut log, app.cancel_spectrum_pending(), 0xE032);
            if scope.listening() || scope.listen_restoring() {
                checked(&mut log, app.set_spectrum_listening(false), 0xE032);
                listen_after = Some(AfterListen::Exit);
            } else {
                spectrum_intent = Some(SpectrumIntent::Exit);
                scope.event(now, spectrum::Event::Stop);
            }
            if scanner.active() {
                action = checked(&mut log, scanner.cancel(&mut app), 0xE032);
            }
        }
        // Physical input and a manual MENU action take precedence. Sample busy
        // before starting the modem; the beacon checks for 200 ms again at TX.
        let auto_fix = if !lab_tx_blocked
            && smart.armed()
            && !beacon.active()
            && quiet_input
            && app.view_ref().aprs_auto_armed
            && update.request.is_none()
            && radio.state() == RfState::Receiving
            && current == guarded_profile
        {
            smart
                .due(now, motion)
                .filter(|_| !checked(&mut log, radio.carrier_present(), 0xE05A))
        } else {
            None
        };
        if let Some(request) = update.request.or(auto_fix.map(|_| Request::SendAprs)) {
            if matches!(
                request,
                Request::SetPower(_)
                    | Request::SetMonitor(_)
                    | Request::SetSquelch(_)
                    | Request::SetModulation { .. }
                    | Request::StartSpectrum
                    | Request::RestartSpectrum
            ) && scanner.active()
            {
                checked(&mut log, scanner.cancel(&mut app), 0xE032);
            }
            match request {
                #[cfg(feature = "voice-keyer")]
                Request::VoiceCall(_) => {}
                Request::StartSpectrum => {
                    spectrum_center = None;
                    spectrum_edge = None;
                    let calibration = match app.calibration_view() {
                        Some(c) => c,
                        None => stop(0xE050),
                    };
                    let started = match profile(&app, &settings).ok().and_then(|p| p.receive) {
                        Some(rx) => match spectrum_window(app.view_ref(), rx.frequency_10hz) {
                            Some(window) => {
                                scope.start_window(&radio, &calibration, rx, window, now)
                            }
                            None => Err(scope::StartError::CenterMismatch),
                        },
                        None => Err(scope::StartError::NotReceiving),
                    };
                    match started {
                        Ok(()) => {
                            restart_spectrum = false;
                            spectrum_intent = None;
                            listen_after = None;
                            ptt_guard.disarm();
                            last_signal = None;
                            checked(&mut log, app.clear_spectrum(), 0xE032);
                            spectrum_published_at = now.wrapping_sub(250);
                        }
                        Err(error) => {
                            scope.discard();
                            publish_spectrum_final = false;
                            checked(&mut log, app.clear_spectrum(), 0xE032);
                            checked(
                                &mut log,
                                app.reject_spectrum_start(spectrum_error(error)),
                                0xE032,
                            );
                        }
                    }
                }
                Request::StopSpectrum => {
                    restart_spectrum = false;
                    checked(&mut log, app.cancel_spectrum_pending(), 0xE032);
                    if scope.listening() || scope.listen_restoring() {
                        checked(&mut log, app.set_spectrum_listening(false), 0xE032);
                        listen_after = Some(AfterListen::Exit);
                    } else {
                        spectrum_intent = Some(SpectrumIntent::Exit);
                        scope.event(now, spectrum::Event::Stop);
                    }
                }
                Request::RestartSpectrum => {
                    spectrum_edge = None;
                    if scope.listening() || scope.listen_restoring() {
                        checked(
                            &mut log,
                            app.note_spectrum_error(render::SpectrumError::Busy),
                            0xE032,
                        );
                    } else if scope.can_restart() {
                        restart_spectrum = true;
                        spectrum_intent = Some(SpectrumIntent::Restart);
                        scope.event(now, spectrum::Event::Stop);
                    } else if scope.active() {
                        checked(
                            &mut log,
                            app.note_spectrum_error(render::SpectrumError::Busy),
                            0xE032,
                        );
                    } else {
                        let calibration = match app.calibration_view() {
                            Some(c) => c,
                            None => stop(0xE050),
                        };
                        let started = match profile(&app, &settings).ok().and_then(|p| p.receive) {
                            Some(rx) => {
                                match spectrum_window(
                                    app.view_ref(),
                                    spectrum_center.unwrap_or(rx.frequency_10hz),
                                ) {
                                    Some(window) => scope.start_panned_window(
                                        &radio,
                                        &calibration,
                                        rx,
                                        window,
                                        now,
                                    ),
                                    None => Err(scope::StartError::CenterMismatch),
                                }
                            }
                            None => Err(scope::StartError::NotReceiving),
                        };
                        match started {
                            Ok(()) => {
                                listen_after = None;
                                last_signal = None;
                                spectrum_published_at = now.wrapping_sub(250);
                            }
                            Err(error) => {
                                scope.discard();
                                publish_spectrum_final = false;
                                checked(&mut log, app.clear_spectrum(), 0xE032);
                                checked(
                                    &mut log,
                                    app.reject_spectrum_start(spectrum_error(error)),
                                    0xE032,
                                );
                            }
                        }
                    }
                }
                Request::PanSpectrum { forward, fine } => {
                    let from_listen = (scope.listening() || scope.listen_restoring())
                        && listen_after != Some(AfterListen::Exit);
                    if scope.can_restart() || restart_spectrum || from_listen {
                        let next = (|| {
                            let current = scope.window()?;
                            let delta = if fine {
                                current.step_10hz()
                            } else {
                                current.span_10hz() / 2
                            };
                            let base = spectrum_center.unwrap_or(current.center_10hz());
                            let center = if forward {
                                base.checked_add(delta)?
                            } else {
                                base.checked_sub(delta)?
                            };
                            let window = spectrum_window(app.view_ref(), center)?;
                            let original = profile(&app, &settings).ok()?.receive?;
                            let calibration = app.calibration_view()?;
                            scope::Scope::qualify_window(&calibration, original, window).ok()?;
                            Some(center)
                        })();
                        if let Some(center) = next {
                            spectrum_center = Some(center);
                            spectrum_edge = fine.then_some((center, forward));
                            if from_listen {
                                checked(&mut log, app.set_spectrum_listening(false), 0xE032);
                                listen_after = Some(AfterListen::Resume);
                            } else if !restart_spectrum {
                                restart_spectrum = true;
                                spectrum_intent = Some(SpectrumIntent::Restart);
                                scope.event(now, spectrum::Event::Stop);
                            }
                        } else {
                            checked(
                                &mut log,
                                app.note_spectrum_error(render::SpectrumError::Route),
                                0xE032,
                            );
                        }
                    } else {
                        checked(
                            &mut log,
                            app.note_spectrum_error(render::SpectrumError::Busy),
                            0xE032,
                        );
                    }
                }
                Request::ResumeSpectrum => {
                    if matches!(listen_after, Some(AfterListen::Refresh(_))) {
                        listen_after = Some(AfterListen::Resume);
                    } else {
                        scope.resume();
                    }
                    spectrum_published_at = now.wrapping_sub(250);
                }
                Request::ResetSpectrumPeaks => {
                    if scope.active() {
                        scope.event(now, spectrum::Event::ClearPeaks);
                        spectrum_published_at = now.wrapping_sub(250);
                    }
                }
                Request::ListenSpectrum { bin } => {
                    let published =
                        app.spectrum_view()
                            .map(|view| spectrum_flow::PublishedWindow {
                                generation: view.window_id,
                                start_10hz: view.start_10hz,
                                step_10hz: view.step_10hz,
                                len: view.len,
                            });
                    let bound =
                        spectrum_flow::bind_bin(published, scope.window(), scope.generation(), bin);
                    if bound.is_ok()
                        && scope.listen_bin(now, bin, app.view_ref().spectrum_modulation)
                    {
                        spectrum_intent = Some(SpectrumIntent::Listen(bin));
                        listen_after = None;
                    } else {
                        let reason = if bound.is_err() {
                            render::SpectrumError::Stale
                        } else if scope.plot().valid(usize::from(bin)) {
                            render::SpectrumError::Busy
                        } else {
                            render::SpectrumError::Window
                        };
                        if !matches!(
                            spectrum_intent,
                            Some(SpectrumIntent::Listen(_) | SpectrumIntent::AutoListen(_))
                        ) {
                            checked(&mut log, app.cancel_spectrum_pending(), 0xE032);
                        }
                        checked(&mut log, app.note_spectrum_error(reason), 0xE032);
                    }
                }
                Request::StopListenSpectrum => {
                    if let Some(SpectrumIntent::Listen(bin) | SpectrumIntent::AutoListen(bin)) =
                        spectrum_intent
                    {
                        checked(&mut log, app.cancel_spectrum_pending(), 0xE032);
                        spectrum_intent = Some(SpectrumIntent::SkipListen(bin));
                        scope.event(now, spectrum::Event::Stop);
                    } else if (scope.listening() || scope.listen_restoring())
                        && listen_after != Some(AfterListen::Exit)
                    {
                        // Resume the same sweep window after the original RX
                        // plan is confirmed again. The UI stops claiming audio
                        // before the restore completes.
                        checked(&mut log, app.set_spectrum_listening(false), 0xE032);
                        listen_after = Some(AfterListen::Resume);
                        spectrum_published_at = now.wrapping_sub(250);
                    }
                }
                Request::AcceptSpectrum { bin } => {
                    // Explicit operator action: only a measured bin on the
                    // published grid may become the new VFO frequency, and
                    // only after full RF restore.
                    let published =
                        app.spectrum_view()
                            .map(|view| spectrum_flow::PublishedWindow {
                                generation: view.window_id,
                                start_10hz: view.start_10hz,
                                step_10hz: view.step_10hz,
                                len: view.len,
                            });
                    let bound =
                        spectrum_flow::bind_bin(published, scope.window(), scope.generation(), bin);
                    let listened = current.and_then(|profile| profile.receive).filter(|rx| {
                        scope.listening()
                            && listen_after.is_none()
                            && app.view_ref().spectrum_listening
                            && bound
                                .as_ref()
                                .is_ok_and(|frequency| *frequency == rx.frequency_10hz)
                    });
                    if let Some(rx) = listened {
                        if !policy::aviation_band(rx.frequency_10hz) {
                            settings[index].modulation =
                                Some(scope.vfo_modulation(rx.frequency_10hz));
                        }
                        checked(
                            &mut log,
                            app.accept_spectrum_frequency(rx.frequency_10hz),
                            0xE032,
                        );
                        current = policy::restored_current(profile(&app, &settings).ok(), rx);
                        checked(&mut log, app.clear_spectrum(), 0xE032);
                        scope.discard();
                        publish_spectrum_final = false;
                        last_signal = None;
                    } else if bound.is_ok()
                        && scope.can_accept_bin_action()
                        && scope.plot().valid(usize::from(bin))
                    {
                        spectrum_intent = Some(SpectrumIntent::AcceptVfo(bin));
                        scope.event(now, spectrum::Event::Accept { index: bin });
                    } else if bound.is_err() {
                        checked(
                            &mut log,
                            app.note_spectrum_error(render::SpectrumError::Stale),
                            0xE032,
                        );
                    } else {
                        checked(&mut log, app.reject_radio_request(request), 0xE032);
                    }
                }
                Request::SendAprs => {
                    if LIVE_TX
                        && !lab_tx_blocked
                        && !radio.tx_active_or_starting()
                        && !scope.active()
                        && !scanner.active()
                        && !relay_active
                        && tuner_session.is_none()
                    {
                        if let Some(profile) = profile(&app, &settings).ok() {
                            let calibration =
                                app.calibration_view().unwrap_or_else(|| stop(0xE050));
                            let position = auto_fix
                                .map(|f| f.position)
                                .or_else(|| gps.fix(now).map(|f| f.position));
                            if radio.state() == RfState::Receiving && current == Some(profile) {
                                let accepted = beacon.request(
                                    &calibration,
                                    profile,
                                    position.map(|p| (p.latitude_e7, p.longitude_e7)),
                                    now,
                                    auto_fix.is_some(),
                                );
                                smart.request_attempted(now, auto_fix, accepted);
                            }
                            checked(&mut log, app.set_aprs_status(beacon.status()), 0xE032);
                            ptt_guard.disarm();
                        }
                    }
                }
                Request::RetryShortwave => {
                    tuner_failed = None;
                    tuner_mode_switch.reset_retry();
                    checked(
                        &mut log,
                        app.set_shortwave_status(ShortwaveStatus::Starting),
                        0xE032,
                    );
                }
                Request::SetDisplayLight(mode) => {
                    lights.set_display(mode, now);
                    let (display, keys) = lights.modes();
                    checked(&mut log, app.set_lighting_modes(display, keys), 0xE032);
                }
                Request::SetKeyLight(mode) => {
                    lights.set_keys(mode, now);
                    let (display, keys) = lights.modes();
                    checked(&mut log, app.set_lighting_modes(display, keys), 0xE032);
                }
                Request::SetPower(power) => settings[index].power = power,
                Request::SetMonitor(enabled) => settings[index].monitor = enabled,
                Request::SetSquelch(level) => {
                    if !radio.tx_active_or_starting() && !beacon.active() && !relay_active {
                        checked(&mut log, app.apply_radio_squelch(level), 0xE032);
                    }
                }
                Request::SetModulation { am } => {
                    settings[index].modulation =
                        Some(if am { Modulation::Am } else { Modulation::Fm })
                }
                Request::CyclePower => settings[index].power = (settings[index].power + 1) % 3,
                Request::ToggleMonitor => settings[index].monitor = !settings[index].monitor,
                Request::CycleModulation => {
                    let previous = profile(&app, &settings)
                        .ok()
                        .map(|p| p.audio.modulation)
                        .unwrap_or(Modulation::Fm);
                    settings[index].modulation = Some(if previous == Modulation::Fm {
                        Modulation::Am
                    } else {
                        Modulation::Fm
                    });
                }
                Request::StartScan => {
                    let now = sample_time(&mut time);
                    action = checked(&mut log, scanner.start(&mut app, now), 0xE032);
                }
                Request::StopScan => {
                    action = checked(&mut log, scanner.stop(&mut app), 0xE032);
                }
                // Apply after the raw PTT and cancellation checks below.
                Request::SkipScanTarget => {}
                Request::StartRxToneSearch { .. } | Request::ApplyRxToneOverride { .. } => {}
            }
        }
        let forced_retune = checked(
            &mut log,
            scanner.finish_input(
                &mut app,
                action,
                scan_flow::cancels_scan(raw_ptt, adc.raw, view.side_bindings),
                update.request == Some(Request::SkipScanTarget),
                || sample_time(&mut time),
            ),
            0xE032,
        );
        let sweep_before_step = scope.completed_plot().sweep;
        if scope.active() {
            let calibration = match app.calibration_view() {
                Some(c) => c,
                None => stop(0xE050),
            };
            let view = app.view_ref();
            scope.set_trigger(
                Some(u16::from(view.spectrum_trigger)),
                view.spectrum_capture.listens(),
            );
            let completion = scope.step_pass(
                &mut radio,
                &calibration,
                || sample_time(&mut time),
                || {
                    feed();
                    let guard = keys.guard_scan();
                    let adc = checked(&mut log, side.sample(), 0xE055);
                    if guard.as_ref().is_ok_and(|sample| sample.ptt_pressed())
                        || (LOWER_PTT_ENABLED && ptt::lower_pressed(adc.raw))
                    {
                        scope::NextTune::Ptt
                    } else if guard.as_ref().is_ok_and(|sample| sample.matrix_clear())
                        && ptt::side_idle(adc.raw)
                    {
                        scope::NextTune::Quiet
                    } else {
                        scope::NextTune::Yield
                    }
                },
            );
            let completion = checked(&mut log, completion, 0xE05E);
            #[cfg(feature = "rf-profile")]
            if sweep_reports != 0
                && scope.completed_plot().sweep != sweep_before_step
                && scope.state() == spectrum::State::SweepComplete
                && radio.state() == RfState::Sweeping
                && !scope.listening()
                && scope.continuous_pass()
                && !side_activity
                && log.frames_left().saturating_sub(log.fault_reserve_left()) >= 3
                && !beacon.active()
                && !relay_active
                && !packet_rx.listening()
                && raw == Some((0, false))
                && ptt::side_idle(adc.raw)
                && fresh_quiet_input(&mut log, &mut side, &mut keys)
            {
                if let Some(range) = scope.range() {
                    let (base, records) = radio.sweep_meter().report(range, scope.completed_plot());
                    if records.into_iter().enumerate().all(|(i, words)| {
                        feed();
                        log.emit(Frame::new(base + i as u32, words)).is_ok()
                    }) {
                        sweep_reports -= 1;
                    } else {
                        // A broken UART may have left a partial record.
                        sweep_reports = 0;
                    }
                }
            }
            if let scope::Completion::Restored { request, reason } = completion {
                let intent = spectrum_intent.take();
                last_signal = None;
                telemetry_samples = 4;
                let action = spectrum_flow::completion(intent, reason);
                if action != SpectrumAction::BeginListen {
                    checked(&mut log, app.cancel_spectrum_pending(), 0xE032);
                }
                match action {
                    SpectrumAction::BeginListen => {
                        let at = sample_time(&mut time);
                        if scope
                            .begin_listen(at, matches!(intent, Some(SpectrumIntent::AutoListen(_))))
                        {
                            // A cancel may already have arrived while the bin
                            // restore was in flight; the listen-end pass below
                            // then restores the original plan immediately.
                            let listening = listen_after.is_none();
                            if listening {
                                // Bind the UI to the exact bin/request the RF
                                // just restored; never to a cursor moved during
                                // the pending restore.
                                if let spectrum::StopReason::Accepted { index } = reason {
                                    let accepted =
                                        matches!(app.confirm_spectrum_listen(index), Ok(true));
                                    if accepted {
                                        current = radio_settings(&app)
                                            .map(|cfg| policy::listen_profile(request, cfg));
                                        spectrum_published_at = at.wrapping_sub(250);
                                    } else {
                                        // UI rejected this late ACK. Restore the
                                        // saved receiver now, not after Listen timeout.
                                        listen_after = Some(AfterListen::Exit);
                                        checked(
                                            &mut log,
                                            app.set_spectrum_listening(false),
                                            0xE032,
                                        );
                                        checked(&mut log, app.cancel_spectrum_pending(), 0xE032);
                                        checked(
                                            &mut log,
                                            app.note_spectrum_error(render::SpectrumError::Restore),
                                            0xE032,
                                        );
                                    }
                                } else {
                                    listen_after = Some(AfterListen::Exit);
                                    checked(&mut log, app.set_spectrum_listening(false), 0xE032);
                                    checked(&mut log, app.cancel_spectrum_pending(), 0xE032);
                                    checked(
                                        &mut log,
                                        app.note_spectrum_error(render::SpectrumError::Restore),
                                        0xE032,
                                    );
                                }
                            } else {
                                checked(&mut log, app.set_spectrum_listening(false), 0xE032);
                                checked(&mut log, app.cancel_spectrum_pending(), 0xE032);
                            }
                        } else {
                            checked(&mut log, app.set_spectrum_listening(false), 0xE032);
                            checked(&mut log, app.cancel_spectrum_pending(), 0xE032);
                            checked(
                                &mut log,
                                app.note_spectrum_error(render::SpectrumError::Restore),
                                0xE032,
                            );
                        }
                    }
                    SpectrumAction::AcceptVfo => {
                        if !policy::aviation_band(request.frequency_10hz) {
                            settings[index].modulation = Some(request.modulation);
                            #[cfg(not(feature = "pa5-audio"))]
                            {
                                menu_changed = true;
                            }
                        }
                        checked(
                            &mut log,
                            app.accept_spectrum_frequency(request.frequency_10hz),
                            0xE032,
                        );
                        current = policy::restored_current(profile(&app, &settings).ok(), request);
                        checked(&mut log, app.clear_spectrum(), 0xE032);
                        scope.discard();
                        publish_spectrum_final = false;
                        spectrum_published_at = now.wrapping_sub(250);
                    }
                    SpectrumAction::Restart | SpectrumAction::RestartSkipping(_) => {
                        let skip = if let SpectrumAction::RestartSkipping(bin) = action {
                            Some(bin)
                        } else {
                            None
                        };
                        let restart = core::mem::take(&mut restart_spectrum);
                        if !side_activity && (restart || skip.is_some()) {
                            let started = if let Some(bin) = skip {
                                scope.restart_held_window(now, bin, true).is_ok()
                            } else {
                                let calibration = match app.calibration_view() {
                                    Some(c) => c,
                                    None => stop(0xE050),
                                };
                                match spectrum_window(
                                    app.view_ref(),
                                    spectrum_center.unwrap_or(request.frequency_10hz),
                                ) {
                                    Some(window) => scope
                                        .start_panned_window(
                                            &radio,
                                            &calibration,
                                            request,
                                            window,
                                            sample_time(&mut time),
                                        )
                                        .is_ok(),
                                    None => false,
                                }
                            };
                            if !started {
                                scope.discard();
                                publish_spectrum_final = false;
                                checked(&mut log, app.clear_spectrum(), 0xE032);
                                checked(
                                    &mut log,
                                    app.reject_spectrum_start(render::SpectrumError::Route),
                                    0xE032,
                                );
                            }
                        } else {
                            current =
                                policy::restored_current(profile(&app, &settings).ok(), request);
                            publish_spectrum_final = true;
                        }
                        spectrum_published_at = now.wrapping_sub(250);
                    }
                    SpectrumAction::Finish => {
                        current = policy::restored_current(profile(&app, &settings).ok(), request);
                        publish_spectrum_final = true;
                        spectrum_published_at = now.wrapping_sub(250);
                    }
                }
            }
        }
        if scope.listening() || scope.listen_restoring() {
            let at = sample_time(&mut time);
            if side_activity {
                // A short physical press can end before RX restoration is
                // acknowledged. Do not allow that ACK to restart this session.
                listen_after = listen_after.map(|_| AfterListen::Exit);
            } else if listen_after.is_none() {
                let interleaved = app.view_ref().spectrum_capture == SpectrumCapture::Interleaved;
                if let Some(after) = scope.listen_due(at, interleaved) {
                    checked(&mut log, app.set_spectrum_listening(false), 0xE032);
                    listen_after = Some(after);
                }
            }
            if let Some(resume) = listen_after {
                let window = scope.window();
                let held_bin = scope.listened_bin();
                let restored = {
                    let calibration = match app.calibration_view() {
                        Some(c) => c,
                        None => stop(0xE050),
                    };
                    checked(
                        &mut log,
                        scope.end_listen(&mut radio, &calibration, at),
                        0xE05F,
                    )
                };
                if let Some(original) = restored {
                    checked(&mut log, app.set_spectrum_listening(false), 0xE032);
                    current = policy::restored_current(profile(&app, &settings).ok(), original);
                    listen_after = None;
                    if resume != AfterListen::Exit {
                        let started = if let AfterListen::Refresh(bin) = resume {
                            scope.restart_held_window(at, bin, false).is_ok()
                        } else {
                            let target = spectrum_center
                                .or_else(|| window.map(|window| window.center_10hz()))
                                .and_then(|center| spectrum_window(app.view_ref(), center));
                            let calibration = match app.calibration_view() {
                                Some(c) => c,
                                None => stop(0xE050),
                            };
                            let started = target.is_some_and(|window| {
                                scope
                                    .start_panned_window(&radio, &calibration, original, window, at)
                                    .is_ok()
                            });
                            if started {
                                if let Some(bin) = held_bin.filter(|_| target == window) {
                                    scope.suppress_bin_until_below(bin);
                                }
                            }
                            started
                        };
                        if started {
                            spectrum_published_at = at.wrapping_sub(250);
                        } else {
                            scope.discard();
                            publish_spectrum_final = false;
                            checked(&mut log, app.clear_spectrum(), 0xE032);
                            checked(
                                &mut log,
                                app.reject_spectrum_start(render::SpectrumError::Route),
                                0xE032,
                            );
                        }
                    } else {
                        scope.discard();
                        publish_spectrum_final = false;
                        checked(&mut log, app.clear_spectrum(), 0xE032);
                    }
                }
            }
        }
        let now = sample_time(&mut time);
        if (scope.active() || publish_spectrum_final)
            && (scope.completed_plot().sweep != sweep_before_step
                || now.wrapping_sub(spectrum_published_at) >= 125
                || (app.view_ref().screen == Screen::Spectrum
                    && spectrum_flow::fresh_row_ready(
                        app.spectrum_view()
                            .map(|view| (view.window_id, view.plot.sweep)),
                        scope.generation(),
                        scope.completed_plot().sweep,
                        app.render_pending(),
                    )))
        {
            if let Some(range) = scope.range() {
                let state = if scope.listening() {
                    SpectrumState::Listening
                } else if scope.listen_restoring() {
                    SpectrumState::Restoring
                } else {
                    match scope.state() {
                        spectrum::State::Preparing => SpectrumState::Preparing,
                        spectrum::State::Tuning
                        | spectrum::State::Settling
                        | spectrum::State::Reading
                        | spectrum::State::SweepComplete => SpectrumState::Sweeping,
                        spectrum::State::Restoring(_) => SpectrumState::Restoring,
                        spectrum::State::Failed(_) => SpectrumState::Failed,
                        spectrum::State::Idle | spectrum::State::Restored(_) => {
                            SpectrumState::Stopped
                        }
                    }
                };
                let snapshot = SpectrumSnapshot {
                    state,
                    window_id: scope.generation(),
                    start_10hz: range.start_10hz(),
                    center_10hz: scope
                        .window()
                        .map(|window| window.center_10hz())
                        .or_else(|| range.frequency_10hz(range.len() / 2))
                        .unwrap_or(range.start_10hz()),
                    step_10hz: range.step_10hz(),
                    len: range.len() as u8,
                    plot: *scope.completed_plot(),
                };
                let edge_cursor = spectrum_edge
                    .filter(|&(center, _)| {
                        center == snapshot.center_10hz && scope.can_accept_bin_action()
                    })
                    .map(|(_, forward)| if forward { snapshot.len - 1 } else { 0 });
                if checked(
                    &mut log,
                    app.set_spectrum_with_cursor(snapshot, edge_cursor),
                    0xE032,
                ) {
                    if edge_cursor.is_some() {
                        spectrum_edge = None;
                    }
                    spectrum_published_at = now;
                    publish_spectrum_final = false;
                    if let Some(bin) = snapshot.plot.held_bin {
                        if spectrum_intent.is_none()
                            && !side_activity
                            && scope.can_accept_bin_action()
                            && scope.plot().valid(usize::from(bin))
                            && checked(&mut log, app.begin_spectrum_peak_listen(bin), 0xE032)
                        {
                            if scope.listen_bin(now, bin, app.view_ref().spectrum_modulation) {
                                spectrum_intent = Some(SpectrumIntent::AutoListen(bin));
                                listen_after = None;
                            } else {
                                checked(&mut log, app.cancel_spectrum_pending(), 0xE032);
                            }
                        }
                    }
                }
            }
        }
        let crossband_open = app.view_ref().screen == Screen::Crossband;
        if !LIVE_TX && (!crossband_open || upper || lower) && second_rx.take().is_some() {
            stop_secondary(&mut secondary);
        }
        if !crossband_open {
            if relay_active {
                stop_relay(&mut radio, &mut secondary);
                relay_active = false;
            }
            relay_session = None;
        }
        let operator_profile = profile(&app, &settings).ok();
        let view = *app.view_ref();
        let mut css_view = view.rx_tone_search;
        if css_view.is_some_and(|search| {
            scanner.active()
                || scope.active()
                || RxToneSource::for_view(view) != Some(search.source)
                || radio.tx_active_or_starting()
                || !radio.initialized()
                || beacon.active()
                || reply_window.active()
                || !operator_profile.and_then(|p| p.receive).is_some_and(|rx| {
                    rx.modulation == Modulation::Fm
                        && ((css_receive && !policy::receive_changed(current, operator_profile))
                            || app.calibration_view().is_some_and(|calibration| {
                                uv98_rf_sequence::receive_tone_search(&calibration, rx).is_ok()
                            }))
                })
        }) {
            checked(&mut log, app.reject_rx_tone_search(), 0xE032);
            css_view = None;
        }
        let css_open = css_view.is_some();
        let watch_pair = if !lab_tx_blocked
            && !css_open
            && view.dual_watch
            && view.screen == Screen::Home
            && view.entry.is_none()
            && view.scan == ScanState::Stopped
            && !scanner.active()
            && !scope.active()
            && tuner_repower_at.is_none()
            && !(upper || lower || update.ptt_tx_requested || radio.tx_active_or_starting())
        {
            operator_profile
                .filter(|p| uv98_radio_runtime::watch::eligible(*p))
                .and_then(|primary| {
                    let (peer, channel) = app.peer_radio_selection();
                    let i = usize::from(peer.active_slot == Slot::B);
                    let other = policy::profile(peer, channel, radio_settings(&app)?, settings[i])
                        .ok()?
                        .with_rx_tone_override(app.rx_tone_override(peer));
                    (uv98_radio_runtime::watch::eligible(other)
                        && primary.frequency != other.frequency)
                        .then_some((view.active_slot, primary, other))
                })
        } else {
            None
        };
        if watch_config != watch_pair {
            watch_config = watch_pair;
            dual_watch = watch_pair.map(|(slot, _, _)| uv98_radio_runtime::watch::Watch::new(slot));
        }
        let watch_receive =
            watch_pair
                .zip(dual_watch.as_ref())
                .map(|((selected, primary, other), watch)| {
                    let slot = watch.slot();
                    (slot, if slot == selected { primary } else { other })
                });
        let mut wanted = relay_session
            .as_ref()
            .map(crossband::Session::listening_profile)
            .or(watch_receive.map(|(_, rx)| rx))
            .or(operator_profile);
        let now = sample_time(&mut time);
        let tuner_view = *app.view_ref();
        let tuner_open = tuner_view.screen == Screen::Shortwave;
        let tuner_mode = tuner_view.shortwave_mode;
        let frequency = tuner_view.shortwave_khz;
        let tuning = shortwave::Tuning::from_selection(
            frequency,
            tuner_view.shortwave_fraction_hz,
            tuner_mode,
            tuner_view.shortwave_bfo,
        );
        let scope_enabled = tuner_open && tuner_view.shortwave_scope;
        let tuner_processing = shortwave::Processing {
            filter: match tuner_view.shortwave_filter {
                1 => shortwave::AmFilter::Voice3k,
                2 => shortwave::AmFilter::Narrow1k,
                _ => shortwave::AmFilter::Wide6k,
            },
            soft_mute: tuner_view.shortwave_soft_mute,
            high_pass: tuner_view.shortwave_high_pass,
        };
        tuner_sweep.set_processing(tuner_processing);
        let scope_window = uv98_radio_runtime::shortwave_scope::Window::around(
            tuning,
            tuner_view.shortwave_scope_points,
        );
        let requested_tuning = tuner_sweep.request(tuning, scope_enabled.then_some(scope_window));
        if scope_enabled {
            checked(&mut log, radio.shortwave_audio(false), 0xE05D);
        }
        if tuner_failed.is_some_and(|failed| failed != tuning) {
            tuner_failed = None;
            tuner_mode_switch.reset_retry();
        }
        let tuner_settled = tuner_mode_switch.settled(tuner_open.then_some(tuner_mode), now);
        if tuner_repower_at.is_some_and(|at| now.wrapping_sub(at) < 0x8000_0000) {
            tuner_repower_at = None;
        }
        if !tuner_open {
            tuner_failed = None;
        }
        if (!tuner_open || (tuner_settled && tuner_function != tuner_mode.tuner_function()))
            && tuner_session.take().is_some()
        {
            ptt_guard.disarm();
            checked(&mut log, radio.shortwave_audio(false), 0xE05D);
            tuner_bus.stop();
            checked(&mut log, radio.shortwave_power(false), 0xE05D);
            tuner_repower_at = Some(now.wrapping_add(200));
        }
        if tuner_open
            && tuner_settled
            && radio.initialized()
            && !scanner.active()
            && !scope.active()
            && !radio.tx_active_or_starting()
            && tuner_repower_at.is_none()
            && tuner_failed != Some(tuning)
        {
            if tuner_session.is_none() {
                ptt_guard.disarm();
                checked(&mut log, radio.stop(), 0xE057);
                current = None;
                last_signal = None;
                checked(&mut log, radio.shortwave_power(true), 0xE05D);
                tuner_bus.start(&mut p.CRM);
                tuner_session = Some(shortwave::Session::new(now));
                tuner_function = tuner_mode.tuner_function();
            }
            let session = tuner_session.as_mut().unwrap();
            session.set_sweep_mode(scope_enabled, now);
            session.set_processing(
                tuner_processing,
                matches!(
                    tuner_view.shortwave_status,
                    ShortwaveStatus::Listening { .. }
                ) && !tuner_view.shortwave_scan,
            );
            let tuner_result =
                session.tick(&mut tuner_bus, now, requested_tuning, |offset, bytes| {
                    app.read_shortwave_patch(offset, bytes)
                });
            if let Ok(Some(update)) = tuner_result {
                if let Some(sample) = tuner_sweep.observe(requested_tuning, update) {
                    let window = scope_window;
                    checked(
                        &mut log,
                        app.shortwave_scope_sample(
                            window.first_khz * 1000,
                            u32::from(window.step_khz) * 1000,
                            window.points(),
                            sample.bin,
                            sample.rssi,
                            sample.snr,
                            sample.complete,
                        ),
                        0xE032,
                    );
                }
            }
            match tuner_result {
                Ok(Some(shortwave::Update::Identified(id))) => {
                    event(
                        &mut log,
                        0x183,
                        [
                            u32::from_le_bytes([id[0], id[1], id[2], id[3]]),
                            u32::from_le_bytes([id[4], id[5], id[6], id[7]]),
                            0,
                        ],
                    );
                }
                Ok(Some(shortwave::Update::PatchProgress(percent))) => {
                    checked(
                        &mut log,
                        app.set_shortwave_status(ShortwaveStatus::Patching(percent)),
                        0xE032,
                    );
                }
                Ok(Some(shortwave::Update::Patched)) => {
                    event(&mut log, 0x186, [0x9d29, 0, 0]);
                }
                Ok(Some(shortwave::Update::Tuning)) => {
                    checked(&mut log, radio.shortwave_audio(false), 0xE05D);
                    checked(
                        &mut log,
                        app.set_shortwave_status(ShortwaveStatus::Starting),
                        0xE032,
                    );
                }
                Ok(Some(shortwave::Update::Tuned { part, rssi, snr })) => {
                    tuner_mode_switch.reset_retry();
                    let scanning = !scope_enabled
                        && checked(&mut log, app.continue_shortwave_scan(rssi, snr), 0xE032);
                    if !scanning && !scope_enabled {
                        checked(&mut log, radio.shortwave_audio(true), 0xE05D);
                        checked(
                            &mut log,
                            app.set_shortwave_status(ShortwaveStatus::Listening {
                                part,
                                rssi,
                                snr,
                            }),
                            0xE032,
                        );
                        event(
                            &mut log,
                            0x184,
                            [frequency, u32::from(rssi), u32::from(snr)],
                        );
                    }
                }
                Ok(Some(shortwave::Update::Quality { part, rssi, snr })) if !scope_enabled => {
                    if !tuner_view.shortwave_scan {
                        checked(&mut log, radio.shortwave_audio(true), 0xE05D);
                    }
                    checked(
                        &mut log,
                        app.set_shortwave_status(ShortwaveStatus::Listening { part, rssi, snr }),
                        0xE032,
                    );
                }
                Ok(None) | Ok(Some(shortwave::Update::Quality { .. })) => {}
                Err(code) => {
                    checked(&mut log, radio.shortwave_audio(false), 0xE05D);
                    tuner_bus.stop();
                    checked(&mut log, radio.shortwave_power(false), 0xE05D);
                    tuner_session = None;
                    tuner_repower_at = Some(now.wrapping_add(200));
                    let retry = tuner_mode_switch.retry(code);
                    if !retry {
                        tuner_failed = Some(tuning);
                    }
                    let state = if retry {
                        ShortwaveStatus::Recovering(code)
                    } else {
                        ShortwaveStatus::Fault(code)
                    };
                    checked(&mut log, app.set_shortwave_status(state), 0xE032);
                    event(
                        &mut log,
                        0x185,
                        [u32::from(code), frequency, u32::from(retry)],
                    );
                }
            }
        }

        if radio.initialized()
            && !radio.tx_active_or_starting()
            && !scope.active()
            && !tuner_open
            && !beacon.active()
        {
            if current != wanted {
                telemetry_samples = 4;
            }
            let was_css_receive = css_receive;
            let receive_changed = policy::receive_changed(current, wanted);
            if !css_open || !was_css_receive || receive_changed || forced_retune {
                css = tone_search::Search::default();
            }
            let retune = forced_retune
                || css_open != was_css_receive
                || css_rearm
                || receive_changed
                || (tx_ended && !started_release_rx);
            if retune && relay_active {
                stop_relay(&mut radio, &mut secondary);
                relay_active = false;
                relay_session = None;
                wanted = operator_profile;
                checked(
                    &mut log,
                    app.set_crossband_probe(CrossbandProbe::Stopped),
                    0xE032,
                );
            }
            current = wanted;
            if retune {
                css_receive = false;
                css_rearm = false;
                if radio.state() != RfState::Off {
                    checked(&mut log, radio.stop(), 0xE057);
                }
                current = wanted;
                last_signal = None;
                if let Some(rx) = current.and_then(|p| p.receive) {
                    let calibration = match app.calibration_view() {
                        Some(c) => c,
                        None => stop(0xE050),
                    };
                    // Validate before entering the executor; unsupported numeric
                    // records show unavailable, never continue the previous RF.
                    if css_open {
                        checked(
                            &mut log,
                            radio.receive_tone_search(&calibration, rx, now),
                            0xE058,
                        );
                        css.armed(now);
                        css_receive = true;
                    } else if uv98_rf_sequence::receive(&calibration, rx).is_ok() {
                        checked(&mut log, radio.receive(&calibration, rx, now), 0xE058);
                    }
                }
            }
            #[cfg(feature = "voice-keyer")]
            let voice_candidate = match update.request {
                Some(Request::VoiceCall(digit)) if voice_hold.take(digit) && voice_context => {
                    Some(digit)
                }
                _ => None,
            };
            #[cfg(not(feature = "voice-keyer"))]
            let voice_candidate: Option<u8> = None;
            let requested_slot = update
                .ptt_slot
                .or_else(|| voice_candidate.map(|_| app.view_ref().active_slot));
            let requested_tx =
                requested_slot.and_then(|slot| profile_for_slot(&app, &settings, slot).ok());
            let manual_requested = update.ptt_tx_requested
                && ptt_guard.allow_edge()
                && (upper ^ lower)
                && (ptt::side_idle(adc.raw) || lower)
                && requested_tx
                    .as_ref()
                    .is_some_and(|(target, p)| tx_permitted(&app, target, *p, raw_ptt));
            if LIVE_TX
                && !lab_tx_blocked
                && !css_open
                && !was_css_receive
                && app.view_ref().screen != Screen::Crossband
                && (manual_requested || voice_candidate.is_some())
            {
                if let (Some((target, tx_profile)), Some(slot), Some(tx)) = (
                    requested_tx.as_ref(),
                    requested_slot,
                    requested_tx.as_ref().and_then(|(_, p)| p.transmit),
                ) {
                    let calibration = match app.calibration_view() {
                        Some(c) => c,
                        None => stop(0xE050),
                    };
                    let mut launch_ptt = raw_ptt;
                    if manual_requested && LOWER_PTT_ENABLED {
                        // UI and RF polling follow the original sample. Check
                        // the same physical source again before disturbing RX.
                        launch_ptt = fresh_manual_ptt(&mut log, &mut side, &mut keys);
                    }
                    #[cfg(feature = "voice-keyer")]
                    let voice_authorization = voice_candidate.and_then(|digit| {
                        if fresh_voice_digit(&mut log, &mut side, &mut keys) != Some(digit) {
                            return None;
                        }
                        tx_policy::authorize_voice(app.view_ref(), target, tx_profile, digit).ok()
                    });
                    #[cfg(not(feature = "voice-keyer"))]
                    let voice_authorization: Option<tx_policy::Authorization> = None;
                    if (voice_authorization.is_some()
                        || (manual_requested && launch_ptt == raw_ptt))
                        && uv98_rf_sequence::transmit(&calibration, tx).is_ok()
                        && (voice_authorization.is_some() || ptt_guard.arm(launch_ptt))
                    {
                        checked(&mut log, radio.stop(), 0xE057);
                        let started_at = sample_time(&mut time);
                        let mdc = signaling::mdc_config(target, slot);
                        let manual_authorization = if voice_authorization.is_none() {
                            tx_policy::authorize_target(
                                app.view_ref(),
                                target,
                                *tx_profile,
                                launch_ptt,
                            )
                            .ok()
                        } else {
                            None
                        };
                        let low_timer = if cfg!(feature = "channel-tx") && manual_requested {
                            manual_authorization.and_then(|authorized| {
                                authorized
                                    .low_manual_timer(target.tx_timeout, target.tx_extended_timeout)
                            })
                        } else {
                            None
                        };
                        let started = if let Some(low_timer) = low_timer {
                            radio.transmit_low_manual(
                                &calibration,
                                low_timer,
                                started_at,
                                true,
                                mdc,
                            )
                        } else {
                            radio.transmit_with_mdc_limit(
                                &calibration,
                                tx,
                                started_at,
                                true,
                                mdc,
                                if cfg!(feature = "channel-tx") {
                                    target.tx_timeout.milliseconds()
                                } else {
                                    tx_trial::MAX_HELD_MS
                                },
                            )
                        };
                        checked(&mut log, started, 0xE059);
                        if voice_authorization.is_none() {
                            tx_tones.begin_ptt_id_trace(
                                started_at,
                                mdc,
                                app.view_ref().roger_name(),
                            );
                        }
                        tx_slot = Some(slot);
                        battery_sag.begin_tx(started_at);
                        tx_authorization = voice_authorization.or(manual_authorization);
                        if cfg!(feature = "channel-tx")
                            && manual_requested
                            && tx_authorization.is_some()
                            && (app.view_ref().roger_name().is_some()
                                || (mdc.unit.is_some()
                                    && matches!(
                                        mdc.mode,
                                        uv98_radio_runtime::mdc1200::Mode::End
                                            | uv98_radio_runtime::mdc1200::Mode::Both
                                    )))
                        {
                            end_release.arm(launch_ptt);
                        }
                        current = Some(*tx_profile);
                        last_signal = None;
                    }
                }
            }
        }
        if update.ptt_tx_requested && !radio.tx_active_or_starting() {
            checked(&mut log, app.reject_tx(), 0xE032);
        }
        #[cfg(feature = "voice-keyer")]
        if let Some(request @ Request::VoiceCall(_)) = update.request {
            if tx_authorization
                .and_then(tx_policy::Authorization::voice_key)
                .is_none()
            {
                checked(&mut log, app.reject_radio_request(request), 0xE032);
            }
        }
        let now = sample_time(&mut time);
        let aprs_open = view.screen == Screen::AprsRx;
        let aprs_frequency = if aprs_open
            && radio.state() == RfState::Receiving
            && current == operator_profile
            && !scanner.active()
            && !scope.active()
            && !relay_active
            && !beacon.active()
        {
            current
                .and_then(|p| p.receive)
                .filter(|rx| rx.modulation == Modulation::Fm)
                .map(|rx| rx.frequency_10hz)
        } else {
            None
        };
        let mut scan_sample = None;
        let had_aprs_audio = packet_rx.needs_audio();
        checked(
            &mut log,
            service_aprs_rx(
                &mut app,
                &mut packet_rx,
                &mut beacon,
                now,
                aprs_open,
                aprs_frequency,
            ),
            0xE032,
        );
        if radio.state() == RfState::Receiving
            && (!scope.active() || scope.listening())
            && !observed_release_rx
            && (had_aprs_audio != packet_rx.needs_audio()
                || now.wrapping_sub(signal_at) >= if packet_rx.needs_audio() { 50 } else { 1 })
        {
            if let Some(p) = current {
                #[cfg(feature = "bk-dsb-lab")]
                let lab_sample = radio.bk_dsb_mode().map(|_| radio.observe_bk_dsb(p.audio));
                #[cfg(not(feature = "bk-dsb-lab"))]
                let lab_sample = None;
                let fresh = checked(
                    &mut log,
                    if let Some(result) = lab_sample {
                        result
                    } else if packet_rx.needs_audio() {
                        let mut audio = p.audio;
                        audio.monitor = true;
                        radio.observe(audio, 0)
                    } else if css_receive {
                        let mut audio = p.audio;
                        audio.squelch = audio.squelch.max(1);
                        radio.observe(audio, 0)
                    } else if p.audio.modulation == Modulation::Fm
                        && !scope.active()
                        && !tuner_open
                        && !crossband_open
                    {
                        let slot = watch_receive
                            .map(|(slot, _)| slot)
                            .unwrap_or(view.active_slot);
                        radio.observe_signaling_for_slot(
                            p.audio,
                            p.receive.map(|r| r.tone).unwrap_or(0),
                            slot,
                        )
                    } else {
                        radio.observe(p.audio, p.receive.map(|r| r.tone).unwrap_or(0))
                    },
                    0xE05A,
                );
                last_signal = Some(fresh);
                if scope.listening() {
                    scope.observe_listen_rssi(now, p.frequency, fresh.rssi);
                }
                if scanner.active() {
                    scan_sample = p.receive.map(|rx| {
                        uv98_radio_runtime::scan::FindSample::measured(
                            rx.frequency_10hz,
                            fresh,
                            p.audio,
                        )
                    });
                }
                signal_at = now;
                #[cfg(feature = "pa5-audio")]
                if view.screen == Screen::About && !packet_rx.needs_audio() && !css_receive {
                    audio_capture.observe_after(p, radio.audio_open());
                }
                if css_receive && css_view.is_some_and(|search| search.result_raw.is_none()) {
                    let carrier = last_signal.is_some_and(|s| s.status_0c & 2 != 0);
                    if !carrier {
                        css.carrier_lost();
                    }
                    if css.ready(now) {
                        let observation = if carrier {
                            checked(&mut log, radio.read_rx_tone(), 0xE05A)
                        } else {
                            tone_search::Observation::NoCarrier
                        };
                        match css.observe(now, observation) {
                            tone_search::Action::Continue => {}
                            tone_search::Action::Rearm => css_rearm = true,
                            tone_search::Action::Found(raw) => {
                                checked(&mut log, app.set_rx_tone_search_result(Some(raw)), 0xE032);
                            }
                        }
                    }
                }
            }
        }
        #[cfg(feature = "bk-dsb-lab")]
        {
            use render::BkDsbLabStatus as S;
            let status = match radio.bk_dsb_mode() {
                Some(_) if radio.state() != RfState::Receiving || !radio.audio_open() => {
                    S::Starting
                }
                Some(bk_dsb_lab::Mode::Af4) => S::Af4,
                Some(bk_dsb_lab::Mode::Af5) => S::Af5,
                None if lab_blocked => S::Blocked,
                None => S::Reference,
            };
            if status != lab_status {
                let code = match status {
                    S::Reference => 0,
                    S::Blocked => 1,
                    S::Starting => 2,
                    S::Af4 => 4,
                    S::Af5 => 5,
                };
                event(
                    &mut log,
                    0x18d,
                    [
                        code,
                        current
                            .and_then(|p| p.receive)
                            .map_or(0, |r| r.frequency_10hz),
                        radio.bk_dsb_mode().map_or(0, bk_dsb_lab::Mode::code),
                    ],
                );
                app.set_bk_dsb_lab(status);
                lab_status = status;
            }
        }
        // Flush after a quiet interval, never while processing signal symbols.
        #[cfg(feature = "rx-signaling-trace")]
        {
            let activity = radio.take_rx_signaling_activity();
            let fresh_rx = radio.state() == RfState::Receiving
                && now.wrapping_sub(signal_at) < 100;
            let carrier = last_signal.is_some_and(|signal| signal.status_0c & 2 != 0);
            if fresh_rx && carrier {
                rx_trace_carrier = true;
            }
            if activity || !fresh_rx || carrier {
                rx_trace_quiet_at = None;
            } else if now.wrapping_sub(*rx_trace_quiet_at.get_or_insert(now)) >= 350 {
                let counts = radio.take_rx_signaling_counts();
                if rx_trace_carrier || counts.is_some() {
                    let [dtmf, name] = counts.unwrap_or_default();
                    event(&mut log, 0x19c, [dtmf, name, u32::from(rx_trace_carrier)]);
                    rx_trace_carrier = false;
                }
            }
        }
        let mut watch_rx = None;
        if let (Some((slot, receive)), Some(watch), Some(signal)) =
            (watch_receive, dual_watch.as_mut(), last_signal)
        {
            if current == Some(receive)
                && radio.state() == RfState::Receiving
                && now.wrapping_sub(signal_at) < 100
            {
                watch.observe(
                    now,
                    receive.receive.is_some_and(|rx| rx.tone != 0),
                    signal.audio_open,
                );
                watch_rx = signal.audio_open.then_some(slot);
            }
        }
        let view = *app.view_ref();
        if view.screen == Screen::Crossband {
            if lab_tx_blocked || upper || lower {
                if lab_tx_blocked && relay_active {
                    stop_relay(&mut radio, &mut secondary);
                    relay_active = false;
                }
                relay_session = None;
                checked(
                    &mut log,
                    app.set_crossband_probe(CrossbandProbe::Stopped),
                    0xE032,
                );
            } else if !LIVE_TX {
                if view.crossband_probe == CrossbandProbe::Starting
                    && radio.state() == RfState::Receiving
                    && !scanner.active()
                    && !scope.active()
                {
                    let (peer, channel) = app.peer_radio_selection();
                    let i = usize::from(peer.active_slot == Slot::B);
                    let receive = radio_settings(&app)
                        .and_then(|cfg| policy::profile(peer, channel, cfg, settings[i]).ok())
                        .and_then(|p| p.receive)
                        .filter(|r| r.modulation == Modulation::Fm && r.level > 0);
                    let status = if let (Some(primary), Some(rx)) =
                        (current.and_then(|p| p.receive), receive)
                    {
                        let calibration = app.calibration_view().unwrap_or_else(|| stop(0xE050));
                        match uv98_rf_sequence::secondary_receive(&calibration, rx) {
                            Ok(plan)
                                if view.active_slot == Slot::A
                                    && primary.frequency_10hz != rx.frequency_10hz =>
                            {
                                let words = checked(
                                    &mut log,
                                    uv98_rf_sequence::secondary_frequency(
                                        &calibration,
                                        rx.frequency_10hz,
                                    ),
                                    0xE065,
                                );
                                if matches!(
                                    probe_secondary_frequency(&mut secondary, words),
                                    Ok(true)
                                ) && matches!(
                                    apply_secondary_plan(&mut secondary, &plan),
                                    Ok(true)
                                ) {
                                    second_rx = Some((rx, sample_time(&mut time)));
                                    CrossbandProbe::Measuring {
                                        a_rx: primary.frequency_10hz,
                                        b_rx: rx.frequency_10hz,
                                        rssi: 0,
                                        status: 0,
                                        tone_match: (rx.tone != 0).then_some(false),
                                    }
                                } else {
                                    stop_secondary(&mut secondary);
                                    CrossbandProbe::BusError
                                }
                            }
                            _ => CrossbandProbe::InvalidProbeChannels,
                        }
                    } else {
                        CrossbandProbe::InvalidProbeChannels
                    };
                    checked(&mut log, app.set_crossband_probe(status), 0xE032);
                } else if let Some((rx, sampled_at)) = second_rx.as_mut() {
                    if radio.state() != RfState::Receiving {
                        stop_secondary(&mut secondary);
                        second_rx = None;
                        checked(
                            &mut log,
                            app.set_crossband_probe(CrossbandProbe::Stopped),
                            0xE032,
                        );
                    } else if now.wrapping_sub(*sampled_at) >= 250 {
                        let mut status = checked(&mut log, secondary.read(0x0c), 0xE065);
                        if status & 1 != 0 {
                            checked(&mut log, secondary.read(0x0b), 0xE065);
                            checked(&mut log, secondary.write(0x02, 0), 0xE065);
                            status = checked(&mut log, secondary.read(0x0c), 0xE065);
                        }
                        let rssi = checked(&mut log, secondary.read(0x67), 0xE065) & 0x01ff;
                        let a_rx = current
                            .and_then(|p| p.receive)
                            .unwrap_or_else(|| stop(0xE065))
                            .frequency_10hz;
                        let tone_match =
                            (rx.tone != 0).then(|| uv98_rf_sequence::tone_matches(status, rx.tone));
                        event(
                            &mut log,
                            0x189,
                            [
                                a_rx,
                                rx.frequency_10hz,
                                u32::from(rssi) << 16 | u32::from(status),
                            ],
                        );
                        checked(
                            &mut log,
                            app.set_crossband_probe(CrossbandProbe::Measuring {
                                a_rx,
                                b_rx: rx.frequency_10hz,
                                rssi,
                                status,
                                tone_match,
                            }),
                            0xE032,
                        );
                        *sampled_at = now;
                    }
                }
            } else if view.crossband_probe == CrossbandProbe::Starting
                && !scanner.active()
                && !scope.active()
                && radio.initialized()
            {
                let status = if let Some(session) =
                    operator_profile.and_then(|p| crossband_session(&app, &settings, p))
                {
                    let calibration = app.calibration_view().unwrap_or_else(|| stop(0xE050));
                    let mut status = crossband_status(&session, false);
                    for slot in [Slot::A, Slot::B] {
                        let pair = session.pair(slot);
                        let rx = pair.receive().frequency_10hz;
                        let tx = pair.transmit().frequency_10hz;
                        if LIVE_RELAY
                            && uv98_rf_sequence::relay_transmit(&calibration, pair.transmit())
                                .is_err()
                        {
                            status = CrossbandProbe::InvalidPair;
                            break;
                        }
                        let Ok(words) = uv98_rf_sequence::secondary_frequency(&calibration, tx)
                        else {
                            status = CrossbandProbe::InvalidPair;
                            break;
                        };
                        let ok =
                            matches!(probe_secondary_frequency(&mut secondary, words), Ok(true));
                        event(&mut log, 0x187, [rx, tx, u32::from(ok)]);
                        if !ok {
                            status = CrossbandProbe::BusError;
                            break;
                        }
                    }
                    if matches!(status, CrossbandProbe::Ready { .. }) {
                        relay_session = Some(session);
                    }
                    status
                } else {
                    CrossbandProbe::InvalidPair
                };
                checked(&mut log, app.set_crossband_probe(status), 0xE032);
            } else if let Some(session) = relay_session.as_mut() {
                let sample = last_signal
                    .filter(|_| {
                        radio.state() == RfState::Receiving && now.wrapping_sub(signal_at) < 100
                    })
                    .map(|signal| relay_carrier(signal));
                let action = session.tick(now, sample);
                if LIVE_RELAY {
                    match action {
                        crossband::Action::Start(request) => {
                            let calibration =
                                app.calibration_view().unwrap_or_else(|| stop(0xE050));
                            let plan = checked(
                                &mut log,
                                uv98_rf_sequence::relay_transmit(&calibration, request),
                                0xE065,
                            );
                            if !matches!(
                                apply_secondary_plan(&mut secondary, &plan.setup),
                                Ok(true)
                            ) {
                                stop(0xE065);
                            }
                            let rx_profile = wanted.unwrap_or_else(|| stop(0xE065));
                            let fresh = checked(
                                &mut log,
                                radio.observe(
                                    rx_profile.audio,
                                    rx_profile.receive.map(|r| r.tone).unwrap_or(0),
                                ),
                                0xE065,
                            );
                            let rechecked_at = sample_time(&mut time);
                            last_signal = Some(fresh);
                            signal_at = rechecked_at;
                            let carrier = relay_carrier(fresh);
                            // B setup can span an input transition. Recheck both
                            // side sources and the matrix before opening any gate.
                            let sides_clear =
                                side.sample().is_ok_and(|sample| ptt::side_idle(sample.raw));
                            let keys_clear = keys
                                .guard_scan()
                                .is_ok_and(|sample| sample.matrix_clear() && !sample.ptt_pressed());
                            let commit_at = sample_time(&mut time);
                            if !session.confirm_start(commit_at, carrier, sides_clear && keys_clear)
                            {
                                stop_relay(&mut radio, &mut secondary);
                            } else {
                                checked(&mut log, radio.relay_route(Some(plan.route)), 0xE065);
                                if !matches!(
                                    write_relay_register(&mut secondary, 0x33, 0x0010),
                                    Ok(true)
                                ) || !matches!(
                                    write_relay_register(&mut secondary, 0x36, plan.power),
                                    Ok(true)
                                ) {
                                    stop(0xE065);
                                }
                                relay_active = true;
                            }
                        }
                        crossband::Action::Stop if relay_active => {
                            stop_relay(&mut radio, &mut secondary);
                            relay_active = false;
                        }
                        _ => {}
                    }
                }
                if action != crossband::Action::None {
                    let carrier = if LIVE_RELAY {
                        relay_active
                    } else {
                        matches!(action, crossband::Action::Start(_))
                    };
                    let pair = session.pair(session.slot());
                    event(
                        &mut log,
                        0x188,
                        [
                            pair.receive().frequency_10hz,
                            pair.transmit().frequency_10hz,
                            u32::from(carrier),
                        ],
                    );
                    checked(
                        &mut log,
                        app.set_crossband_probe(crossband_status(session, carrier)),
                        0xE032,
                    );
                }
                if session.disarmed() {
                    relay_session = None;
                    checked(
                        &mut log,
                        app.set_crossband_probe(CrossbandProbe::Stopped),
                        0xE032,
                    );
                }
            }
        }
        // Optional developer snapshots. Normal RX observation, LCD meters,
        // PTT/TOT guards and fault records remain unconditional.
        if cfg!(feature = "verbose-runtime")
            && !aprs_open
            && radio.state() == RfState::Receiving
            && (!scope.active() || scope.listening())
            && telemetry_samples > 0
            && now.wrapping_sub(telemetry_at) >= 500
            && !app.render_pending()
        {
            if let (Some(p), Some(signal)) = (current, last_signal) {
                let is_am = p.audio.modulation == Modulation::Am;
                let flags = u32::from(p.audio.modulation == Modulation::Am)
                    | (u32::from(p.audio.monitor) << 1)
                    | (u32::from(signal.audio_open) << 2)
                    | (u32::from(signal.am_gain_index) << 8);
                let (signal_records, signal_limit, register_records, register_limit) = if is_am {
                    (&mut am_signal_records, 16, &mut am_register_records, 4)
                } else {
                    (&mut fm_signal_records, 8, &mut fm_register_records, 2)
                };
                if *signal_records < signal_limit {
                    event(
                        &mut log,
                        0x174,
                        [
                            p.frequency,
                            (u32::from(signal.rssi) << 16) | u32::from(signal.status_0c),
                            flags,
                        ],
                    );
                    *signal_records += 1;
                }
                if telemetry_samples == 4 && *register_records < register_limit {
                    let registers = checked(&mut log, radio.receive_diagnostics(), 0xE05B);
                    event(
                        &mut log,
                        0x175,
                        [
                            (u32::from(registers.gain_selection) << 16) | u32::from(registers.gain),
                            (u32::from(registers.af_mode) << 16) | u32::from(registers.volume),
                            u32::from(registers.status01),
                        ],
                    );
                    *register_records += 1;
                }
                telemetry_samples -= 1;
                telemetry_at = now;
            }
        }
        if scanner.active() && !scope.active() {
            let now = sample_time(&mut time);
            if checked(
                &mut log,
                scanner.advance(
                    &mut app,
                    now,
                    radio.state(),
                    last_signal.is_some_and(|s| s.audio_open),
                    scan_sample,
                ),
                0xE032,
            ) {
                checked(&mut log, radio.stop(), 0xE057);
                current = None;
                last_signal = None;
            }
            checked(&mut log, app.set_scan_paused(scanner.paused()), 0xE032);
        }
        checked(&mut log, radio.synchronize_indicators(), 0xE05C);
        let active_tx = if radio.tx_active_or_starting() {
            tx_authorization
        } else {
            None
        };
        let mut report = RadioView::OFF;
        report.vfo_am_override =
            settings[usize::from(view.active_slot == Slot::B)].modulation == Some(Modulation::Am);
        report.tx_slot = if radio.state() == RfState::Transmitting {
            tx_slot
        } else {
            None
        };
        report.tx_trial = cfg!(feature = "upper-exo-tx-trial");
        report.state = match radio.state() {
            RfState::Off if radio.initialized() => RadioState::Unavailable,
            RfState::Off | RfState::Configuring | RfState::Sweeping => RadioState::Starting,
            RfState::Receiving => RadioState::Receiving,
            RfState::Transmitting => RadioState::Transmitting,
            RfState::Failed => RadioState::Failed,
        };
        let displayed_profile = if watch_receive.is_some() {
            operator_profile
        } else {
            current
        };
        if let Some(p) = displayed_profile {
            report.power = Some(p.power);
            report.monitor = p.audio.monitor;
            report.modulation = if p.audio.modulation == Modulation::Fm {
                UiModulation::Fm
            } else {
                UiModulation::Am
            };
            report.route = match active_tx.map(|a| a.tx_route).unwrap_or(p.route) {
                1 | 2 => Some(RadioRoute::Hf),
                3 => Some(RadioRoute::Vhf),
                4 => Some(RadioRoute::Uhf),
                5 => Some(RadioRoute::Uhf800),
                _ => None,
            };
        }
        let receive = current.and_then(|profile| profile.receive);
        if receive != meter_receive || radio.state() != RfState::Receiving {
            meter_floor = uv98_handheld_ui::meter::NoiseFloor::default();
            meter_receive = receive;
        }
        if radio.state() == RfState::Receiving {
            let previous = app.radio_view();
            let quiet = receive.is_some_and(|rx| rx.level != 0)
                && last_signal.is_some_and(|signal| !signal.squelch_open);
            if now.wrapping_sub(ui_rssi_at) >= 100 || previous.rssi.is_none() {
                report.rssi = last_signal.map(|s| s.rssi);
                if let Some(raw) = report.rssi.filter(|_| quiet) {
                    meter_floor.observe_quiet(raw);
                }
                ui_rssi_at = now;
            } else {
                report.rssi = previous.rssi;
            }
            report.meter_floor = meter_floor.raw();
            if quiet && !report.monitor {
                // With the physical squelch closed, avoid showing noise as
                // a station. Monitor still shows relative RSSI above floor.
                report.meter_floor = report.meter_floor.max(report.rssi.unwrap_or(0));
            }
            report.squelch_open = last_signal.is_some_and(|s| s.audio_open);
            let carrier = now.wrapping_sub(signal_at) < 100
                && last_signal.is_some_and(|s| s.audio_open && s.status_0c & 2 != 0);
            report.rx_slot = if !carrier {
                None
            } else if watch_receive.is_some() {
                watch_rx
            } else if !scope.active()
                && !tuner_open
                && !crossband_open
                && current.is_some()
                && current == operator_profile
            {
                Some(view.active_slot)
            } else {
                None
            };
            if !scope.active() && !tuner_open && !crossband_open {
                signaling::report_reception(&radio, now, &mut report);
            }
            if watch_receive.is_some() && watch_rx.is_none() {
                report.rssi = None;
                report.meter_floor = 0;
            }
        }
        if report.state != app.radio_view().state {
            event(
                &mut log,
                0x170,
                [
                    report.state as u32,
                    active_tx
                        .map(|a| a.transmit.frequency_10hz)
                        .or(current.map(|p| p.frequency))
                        .unwrap_or(0),
                    current.map(|p| p.power as u32).unwrap_or(u32::MAX),
                ],
            );
        }
        checked(
            &mut log,
            app.set_scan_radio_view(report, scanner.awaiting_tune()),
            0xE032,
        );
        if beacon.active() || relay_active {
            battery_sag.end_tx();
        }
        // Three bounded ADC conversions; the side-key channel is restored
        // before returning. Physical release/TOT work has already run this loop.
        if now.wrapping_sub(battery_at) >= 250
            && radio.state() != RfState::Configuring
            && !beacon.active()
        {
            let raw_battery = checked(&mut log, side.sample_battery(), 0xE055);
            checked(
                &mut log,
                app.set_battery_voltage(battery.observe(raw_battery)),
                0xE032,
            );
            if report.tx_slot.is_some() {
                battery_sag.observe_tx(raw_battery);
            } else if report.state == RadioState::Receiving
                && view.screen == Screen::Home
                && !scanner.active()
                && !scope.active()
                && !crossband_open
                && now.wrapping_sub(signal_at) < 100
                && last_signal.is_some_and(|signal| !signal.squelch_open && !signal.audio_open)
            {
                battery_sag.observe_resting(now, raw_battery);
            }
            battery_at = now;
        }
        let remaining_seconds = if cfg!(feature = "channel-tx") {
            report
                .tx_slot
                .and(radio.tx_timer())
                .map(|timer| timer.remaining_seconds(now))
        } else {
            None
        };
        checked(
            &mut log,
            app.set_tx_status(
                remaining_seconds,
                remaining_seconds.and(battery_sag.millivolts()),
            ),
            0xE032,
        );
        if raw.is_some_and(|(matrix, ptt)| matrix != 0 || ptt) || adc_code != 0xff {
            lights.activity(now);
        }
        let (display_light, key_light) = lights.levels(now);
        checked(
            &mut log,
            radio.set_backlights(display_light, key_light),
            0xE05D,
        );
        // The CMX868 holds one 6.67 ms byte. Service it on both sides of
        // ordinary radio work and use one LCD row per pass on the RX page.
        if packet_rx.listening() {
            let at = sample_time(&mut time);
            checked(
                &mut log,
                service_aprs_rx(
                    &mut app,
                    &mut packet_rx,
                    &mut beacon,
                    at,
                    aprs_open,
                    aprs_frequency,
                ),
                0xE032,
            );
        }
        let render_start = DWT::cycle_count();
        if cfg!(feature = "verbose-runtime") && app.render_pending() && redraw_since.is_none() {
            redraw_since = Some(now);
        }
        // Keep physical PTT/TOT polling short during TX and while a PTT is
        // down. The cap covers every window, including narrow outline edges.
        // Cycle admission does not interrupt an in-flight transfer.
        let (row_budget, admission_cycles) = if beacon.active() || aprs_open {
            (1, LCD_BATCH_ADMISSION_CYCLES)
        } else if radio.tx_active_or_starting() || relay_active {
            (2, LCD_BATCH_ADMISSION_CYCLES)
        } else if radio.state() == RfState::Configuring
            || (scanner.awaiting_tune() && app.view_ref().screen == Screen::Home)
        {
            // A scan step selects the new channel before stopping the old RX.
            // Keep the previous LCD card intact across that gap and RF setup.
            (0, LCD_BATCH_ADMISSION_CYCLES)
        } else if upper || lower {
            (2, LCD_BATCH_ADMISSION_CYCLES)
        } else if scope.active()
            || current.is_some_and(|profile| profile.audio.modulation == Modulation::Am)
        {
            let rows = if app.home_channel_paint_pending() {
                5
            } else {
                4
            };
            (rows, LCD_BATCH_ADMISSION_CYCLES)
        } else if (app.view_ref().screen == Screen::Menu || page_timing.is_some())
            && !scanner.active()
            && !tuner_open
            && !crossband_open
            && !css_receive
            && !packet_rx.listening()
            && dual_watch.is_none()
            && raw.is_some_and(|(_, ptt)| !ptt)
            && ptt::side_idle(adc.raw)
        {
            // Reuse the menu's checked input windows for page entry. Other
            // pages return to normal RF service after at most 12 ms admission.
            let periods = if app.view_ref().screen == Screen::Menu {
                12
            } else {
                6
            };
            (67, LCD_BATCH_ADMISSION_CYCLES * periods)
        } else if raw.is_some() && ptt::side_idle(adc.raw) {
            // A longer RX-only batch amortizes the keypad and RF work. Each
            // LCD window is still bounded. Either physical PTT source keeps
            // its short budget as soon as it is observed.
            if LOWER_PTT_ENABLED
                && app.home_channel_paint_pending()
                && raw == Some((0, false))
                && radio.state() == RfState::Receiving
            {
                (32, LCD_BATCH_ADMISSION_CYCLES * 5)
            } else {
                (16, LCD_BATCH_ADMISSION_CYCLES * 3)
            }
        } else {
            (6, LCD_BATCH_ADMISSION_CYCLES)
        };
        // Fit one useful LCD window into the acknowledged RSSI dwell. Never
        // borrow time from a due sample or expand a TX/input-sensitive budget.
        let row_budget = if scope.optimized()
            && scope.state() == spectrum::State::Settling
            && radio.state() == RfState::Sweeping
            && !beacon.active()
            && !relay_active
            && !aprs_open
            && !upper
            && !lower
            && raw == Some((0, false))
            && ptt::side_idle(adc.raw)
        {
            radio
                .sweep_render_rows(sample_time(&mut time))
                .unwrap_or(row_budget)
        } else if scanner.active() && !scope.active() {
            row_budget.min(scanner.render_limit(sample_time(&mut time), app.scan_cursor_held()))
        } else {
            row_budget
        };
        let check_idle_home_input = LOWER_PTT_ENABLED
            && matches!(row_budget, 16 | 32)
            && radio.state() == RfState::Receiving
            && app.view_ref().screen == Screen::Home
            && raw == Some((0, false));
        #[cfg(feature = "lcd-profile")]
        let batch_start = {
            PIXEL_CYCLES.store(0, core::sync::atomic::Ordering::Relaxed);
            DWT::cycle_count()
        };
        let drawn = checked(
            &mut log,
            app.render_batch(row_budget, || {
                if DWT::cycle_count().wrapping_sub(render_start) >= admission_cycles {
                    return false;
                }
                if row_budget == 67 {
                    let fresh = keys
                        .scan_idle_or_full()
                        .ok()
                        .map(|scan| (scan.matrix_raw(), scan.ptt_pressed()));
                    let side_idle = side.sample().is_ok_and(|sample| ptt::side_idle(sample.raw));
                    if fresh != raw || !side_idle {
                        return false;
                    }
                } else if check_idle_home_input {
                    // A new contact observed between LCD windows returns to
                    // the full input path. This check never records an edge.
                    let quiet_keys = keys
                        .guard_scan()
                        .is_ok_and(|sample| sample.matrix_clear() && !sample.ptt_pressed());
                    if !quiet_keys || !side.sample().is_ok_and(|sample| ptt::side_idle(sample.raw))
                    {
                        return false;
                    }
                }
                DWT::cycle_count().wrapping_sub(render_start) < admission_cycles
            }),
            0xE032,
        );
        #[cfg(feature = "lcd-profile")]
        if app.view_ref().screen == Screen::Spectrum {
            lcd_meter.add(
                drawn.rows,
                batch_start,
                DWT::cycle_count(),
                PIXEL_CYCLES.load(core::sync::atomic::Ordering::Relaxed),
            );
        }
        let now = sample_time(&mut time);
        // Drain at most one manual TX report per pass, after servicing RX.
        #[cfg(not(feature = "pa5-audio"))]
        if ptt_reports.pending()
            && !reply_window.active()
            && radio.state() == RfState::Receiving
            && app.view_ref().screen == Screen::Home
            && !drawn.pending
            && quiet_input
            && !scanner.active()
            && !scope.active()
            && !relay_active
            && !beacon.active()
            && !aprs_open
            && now.wrapping_sub(signal_at) < 100
            && last_signal.is_some_and(|s| {
                let forced_open = current.is_some_and(|p| p.audio.monitor || p.audio.squelch == 0);
                position_save::rx_quiet(s.status_0c, s.audio_open, forced_open)
            })
            && !checked(&mut log, radio.carrier_present(), 0xE05A)
            && fresh_quiet_input(&mut log, &mut side, &mut keys)
        {
            if let Some(report) = ptt_reports.pop() {
                event(&mut log, 0x178, report);
            }
        }
        if let Some((screen, start, first)) = &mut page_timing {
            if *screen != app.view_ref().screen {
                page_timing = None;
            } else {
                let elapsed = now.wrapping_sub(*start);
                if drawn.rows != 0 && first.is_none() {
                    *first = Some(elapsed);
                }
                if !drawn.pending {
                    completed_page = first.map(|first| [*screen as u32, first, elapsed]);
                    page_timing = None;
                }
            }
        }
        #[cfg(feature = "lcd-profile")]
        if drawn.rows == 0
            && !drawn.pending
            && app.view_ref().screen == Screen::Spectrum
            && completed_page.is_none()
            && raw == Some((0, false))
            && ptt::side_idle(adc.raw)
            && !radio.tx_active_or_starting()
            && !relay_active
            && !beacon.active()
            && !aprs_open
        {
            if let Some(sample) = lcd_meter.take() {
                event(&mut log, 0x179, sample);
            }
        }
        if completed_page.is_some()
            && !drawn.pending
            && raw == Some((0, false))
            && ptt::side_idle(adc.raw)
            && !radio.tx_active_or_starting()
            && !relay_active
            && !beacon.active()
            && !aprs_open
        {
            if let Some(times) = completed_page.take() {
                event(&mut log, 0x177, times);
            }
        }
        if cfg!(feature = "verbose-runtime") {
            max_render_cycles =
                max_render_cycles.max(DWT::cycle_count().wrapping_sub(render_start));
            render_rows += u32::from(drawn.rows);
            max_loop_cycles = max_loop_cycles.max(DWT::cycle_count().wrapping_sub(loop_started));
            loop_count = loop_count.saturating_add(1);
            active_loop_us = active_loop_us.saturating_add(
                DWT::cycle_count().wrapping_sub(loop_started) / (CORE_NOMINAL_HZ / 1_000_000),
            );
            if let Some(start) = redraw_since {
                // Oldest outstanding dirty pass, possibly including coalesced
                // telemetry. This is backlog duration, not key-to-photon latency.
                max_redraw_ms = max_redraw_ms.max(now.wrapping_sub(start));
                if !drawn.pending {
                    redraw_since = None;
                }
            }
        }
        #[cfg(feature = "pa5-audio")]
        if !aprs_open {
            // Manual RX-only audio export has a separate finite frame budget.
            audio_capture.export_step(&mut log);
            app.set_audio_capture(audio_capture.view());
        }

        // At most one optional developer frame in a quiet loop. Fault frames still
        // take the direct checked/stop path irrespective of these conditions.
        if cfg!(feature = "verbose-runtime")
            && !aprs_open
            && drawn.rows == 0
            && !drawn.pending
            && raw == Some((0, false))
            && ptt::side_idle(adc.raw)
            && !radio.tx_active_or_starting()
            && !relay_active
            && !beacon.active()
        {
            if let Some(details) = throughput_log.take() {
                event(&mut log, 0x176, details);
            } else if cfg!(feature = "verbose-runtime") && ui_log_sent < ui_log_len {
                event(&mut log, 0x132, ui_log[ui_log_sent]);
                ui_log_sent += 1;
            } else if now.wrapping_sub(heartbeat_at) >= 2000 {
                throughput_log = Some([loop_count, active_loop_us, max_redraw_ms]);
                event(
                    &mut log,
                    0x172,
                    [
                        max_loop_cycles / (CORE_NOMINAL_HZ / 1_000_000),
                        max_render_cycles / (CORE_NOMINAL_HZ / 1_000_000),
                        render_rows,
                    ],
                );
                max_loop_cycles = 0;
                max_render_cycles = 0;
                render_rows = 0;
                loop_count = 0;
                active_loop_us = 0;
                max_redraw_ms = 0;
                heartbeat_at = now;
            }
        }
        // Debounce, AGC and scan deadlines use the monotonic clock, not loop
        // counts. A fixed 1ms sleep previously delayed every UI batch.
        if !drawn.pending {
            idle.us::<100>();
        }
    }
}

#[panic_handler]
fn panic(_: &PanicInfo) -> ! {
    stop(0xE0FF)
}

// Entry: HardFault and DefaultHandler, including the NMI alias. Exception entry supplies
//    EXC_RETURN in LR.
// Registers: Both veneers branch without link, passing GPRs and LR unchanged. The terminal
//    path owns its scratch registers.
// Exit: No exception return. Both entries tail-branch to __diag_terminal_fail_stop.
// Stack: No software push or pop. Hardware exception stacking is separate.
// Flags: B leaves APSR and PRIMASK unchanged. The target masks configurable interrupts.
// Why: An early fault may precede Rust RAM initialization. Avoid any prologue or dependence on
//    .bss.
// Faults/NMI can arrive before .bss initialization as well as at runtime.
// Both entry points stay entirely in assembly. The runtime linker aliases
// unimplemented exceptions (including NonMaskableInt) to DefaultHandler.
core::arch::global_asm!(
    ".syntax unified",
    ".thumb",
    ".section .text.DiagnosticExceptions, \"ax\", %progbits",
    ".global HardFault",
    ".type HardFault, %function",
    ".thumb_func",
    "HardFault:",
    "b __diag_terminal_fail_stop",
    ".size HardFault, . - HardFault",
    ".global DefaultHandler",
    ".type DefaultHandler, %function",
    ".thumb_func",
    "DefaultHandler:",
    "b __diag_terminal_fail_stop",
    ".size DefaultHandler, . - DefaultHandler",
);

#[cfg(all(target_arch = "arm", not(feature = "voice-keyer")))]
core::arch::global_asm!(include_str!("memmove.s"), options(raw));
#[cfg(all(target_arch = "arm", feature = "voice-keyer"))]
core::arch::global_asm!(
    ".equ UV98_SHARED_COPY, 1",
    include_str!("memmove.s"),
    include_str!("aeabi_fill.s"),
    options(raw)
);
