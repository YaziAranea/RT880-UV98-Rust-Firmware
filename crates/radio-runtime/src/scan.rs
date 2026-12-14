//! Bounded scan decisions only. The caller performs tuning and reports the actual
//! runtime state; channel catalog selection and RF policy remain outside here.
//! Cancel stops this session. Only a new explicit start can begin another one.

use uv98_handheld_ui::controller::CHANNEL_COUNT;

pub const DWELL_MS: u32 = 150;
pub const RESUME_MS: u32 = 500;
pub const TUNE_TIMEOUT_MS: u32 = super::CONFIG_TIMEOUT_MS + super::RECEIVE_SETTLE_MS + 500;

/// A fresh read on the applied RX frequency. A forced-open speaker (monitor,
/// SQL 0) or an AM audio tail alone is insufficient evidence for the journal.
pub struct FindSample {
    pub frequency_10hz: u32,
    raw: Option<u16>,
}

impl FindSample {
    pub fn measured(frequency_10hz: u32, signal: super::Signal, audio: super::Audio) -> Self {
        let carrier = signal.status_0c & 2 != 0;
        let accepted = carrier && signal.audio_open && audio.squelch != 0 && !audio.monitor;
        Self {
            frequency_10hz,
            raw: accepted.then_some(signal.rssi),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Target {
    Channels,
    /// Units10Hz; the caller clamps to a supported RF routing window.
    Vfo {
        low: u32,
        high: u32,
        step: u32,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Action {
    None,
    NextChannel,
    TuneFrequency(u32),
    Stop,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Phase {
    Idle,
    AwaitingTune,
    Dwelling,
    Paused,
    Quiet,
    Stopped,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    InvalidRange,
    Busy,
    Clock,
    TuneTimeout,
    TicketExhausted,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Ticket(u64);
impl Ticket {
    pub const fn raw(self) -> u64 {
        self.0
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Status {
    pub phase: Phase,
    pub target: Option<Target>,
    pub ticket: Option<Ticket>,
    pub frequency: Option<u32>,
    pub error: Option<Error>,
}

/// Channel order for one priority-enabled zone scan. The timing scheduler
/// still controls when a tuned channel may be left.
pub struct ZoneOrder {
    priority: u16,
    ordinary_cursor: Option<u16>,
    priority_due: bool,
}

impl ZoneOrder {
    pub const fn new(priority: u16, ordinary_cursor: Option<u16>) -> Self {
        Self {
            priority,
            ordinary_cursor,
            priority_due: false,
        }
    }

    /// Called for a dispatched channel step. The catalog lookup follows zone
    /// order from the ordinary cursor and excludes skipped slots and the
    /// eligible priority slot. An explicit skip tries that lookup first.
    pub fn next(
        &mut self,
        current: Option<u16>,
        skipped: &[u8; CHANNEL_COUNT / 8],
        force_ordinary: bool,
        next_ordinary: impl FnOnce(Option<u16>, Option<u16>) -> Option<u16>,
    ) -> Option<u16> {
        let index = usize::from(self.priority);
        let eligible_priority = (index < CHANNEL_COUNT
            && skipped[index / 8] & (1 << (index % 8)) == 0)
            .then_some(self.priority);
        let probe = eligible_priority.filter(|&channel| Some(channel) != current);
        if self.priority_due && !force_ordinary {
            if let Some(channel) = probe {
                self.priority_due = false;
                return Some(channel);
            }
        }

        let ordinary = next_ordinary(self.ordinary_cursor, eligible_priority)
            .filter(|&channel| channel != self.priority && Some(channel) != current);
        self.priority_due = ordinary.is_some();
        if ordinary.is_some() {
            self.ordinary_cursor = ordinary;
        }
        ordinary.or(probe)
    }
}

pub struct Scheduler {
    status: Status,
    counter: u64,
    last_now: Option<u32>,
    since: u32,
    vfo_point: usize,
    open_find: Option<(u32, u16)>,
    // Memory slot IDs or zero-based points in the current VFO grid.
    skipped: [u8; CHANNEL_COUNT / 8],
}

impl Scheduler {
    pub const fn new() -> Self {
        Self {
            status: Status {
                phase: Phase::Idle,
                target: None,
                ticket: None,
                frequency: None,
                error: None,
            },
            counter: 0,
            last_now: None,
            since: 0,
            vfo_point: 0,
            open_find: None,
            skipped: [0; CHANNEL_COUNT / 8],
        }
    }
    pub const fn status(&self) -> Status {
        self.status
    }
    pub const fn active(&self) -> bool {
        matches!(
            self.status.phase,
            Phase::AwaitingTune | Phase::Dwelling | Phase::Paused | Phase::Quiet
        )
    }
    /// Keep the last slice of a timed dwell/quiet interval free for input
    /// and a fresh RF observation. Do not starve a deliberately held cursor.
    pub fn render_limit(&self, now: u32, held: bool) -> u16 {
        if held {
            return u16::MAX;
        }
        let duration = match self.status.phase {
            Phase::Dwelling => DWELL_MS,
            Phase::Quiet => RESUME_MS,
            _ => return u16::MAX,
        };
        // The longest Home batch admits new windows for 10 ms. In
        // its last 14 ms allow at most one window, then shrink that
        // window as the deadline approaches. An in-flight row cannot stop.
        let left = duration.saturating_sub(now.wrapping_sub(self.since));
        if left > 14 {
            u16::MAX
        } else {
            crate::sweep::rows_before_sample(left)
        }
    }
    pub const fn paused(&self) -> bool {
        matches!(self.status.phase, Phase::Paused | Phase::Quiet)
    }

    /// Called only for a new hardware observation, after the tune ACK. Report
    /// an opening once, then only stronger samples until the carrier closes.
    pub fn observe_find(&mut self, sample: FindSample) -> Option<(u16, bool)> {
        if !matches!(
            self.status.phase,
            Phase::Dwelling | Phase::Paused | Phase::Quiet
        ) {
            return None;
        }
        let Some(raw) = sample.raw else {
            self.open_find = None;
            return None;
        };
        let opened = match self.open_find {
            Some((hz, peak)) if hz == sample.frequency_10hz => {
                if raw <= peak {
                    return None;
                }
                false
            }
            _ => true,
        };
        self.open_find = Some((sample.frequency_10hz, raw));
        Some((raw, opened))
    }

    /// Only used for a session scanning the memory catalog.
    pub const fn skipped_channels(&self) -> &[u8; CHANNEL_COUNT / 8] {
        &self.skipped
    }

    fn fail(&mut self, error: Error) -> Error {
        self.status.phase = Phase::Stopped;
        self.status.ticket = None;
        self.status.error = Some(error);
        error
    }
    fn advance(&mut self, now: u32) -> Result<(), Error> {
        if self
            .last_now
            .is_some_and(|last| now.wrapping_sub(last) >= 1 << 31)
        {
            return Err(self.fail(Error::Clock));
        }
        self.last_now = Some(now);
        Ok(())
    }

    /// Emits exactly one first tuning request. A stopped session never restarts
    /// from tick/PTT release; this method is an explicit new operator command.
    pub fn start(&mut self, target: Target, now: u32) -> Result<Action, Error> {
        if self.active() {
            self.advance(now)?;
            return Err(self.fail(Error::Busy));
        }
        // No deadline survives a stopped scan. A new operator command may
        // follow more than half a clock range without any scheduler ticks.
        self.last_now = Some(now);
        if let Target::Vfo { low, high, step } = target {
            // The normal +/-500 kHz VFO window at the smallest step has
            // at most 401 points. Bound the grid by the shared skip bitmap.
            if low == 0 || low > high || (high - low) / CHANNEL_COUNT as u32 >= step {
                return Err(self.fail(Error::InvalidRange));
            }
        }
        self.status.target = Some(target);
        self.status.frequency = None;
        self.status.error = None;
        self.vfo_point = 0;
        self.skipped.fill(0);
        self.issue(now)
    }

    /// Remove marked points from this VFO pass before the foreground tunes
    /// the receiver. Editing the journal stops the scan, so a new session
    /// always picks up restored frequencies from an empty skip bitmap.
    pub fn omit_marked_vfo(&mut self, mut action: Action, marked: impl Fn(u32) -> bool) -> Action {
        while let Action::TuneFrequency(hz) = action {
            if !marked(hz) {
                break;
            }
            self.skipped[self.vfo_point / 8] |= 1 << (self.vfo_point % 8);
            action = self.issue(self.since).unwrap_or(Action::Stop);
        }
        action
    }

    fn issue(&mut self, now: u32) -> Result<Action, Error> {
        self.open_find = None;
        let action = match self.status.target {
            Some(Target::Channels) => Action::NextChannel,
            Some(Target::Vfo { low, high, step }) => {
                let start = self.vfo_point;
                let mut point = start;
                let mut frequency = self.status.frequency.unwrap_or(high);
                loop {
                    if step <= high - frequency {
                        frequency += step;
                        point += 1;
                    } else {
                        frequency = low;
                        point = 0;
                    }
                    if self.skipped[point / 8] & (1 << (point % 8)) == 0 {
                        self.vfo_point = point;
                        break Action::TuneFrequency(frequency);
                    }
                    if point == start {
                        return Ok(self.cancel());
                    }
                }
            }
            None => return Err(self.fail(Error::InvalidRange)),
        };
        let Some(counter) = self.counter.checked_add(1) else {
            return Err(self.fail(Error::TicketExhausted));
        };
        self.counter = counter;
        self.status.ticket = Some(Ticket(counter));
        self.status.phase = Phase::AwaitingTune;
        self.since = now;
        if let Action::TuneFrequency(next) = action {
            self.status.frequency = Some(next);
        }
        Ok(action)
    }

    /// Exclude the signal's current point or selected memory slot and advance
    /// immediately, including during the quiet delay after the signal closes.
    pub fn skip_current(&mut self, now: u32, channel: Option<u16>) -> Result<Action, Error> {
        if !self.paused() {
            return Ok(Action::None);
        }
        let index = match self.status.target {
            Some(Target::Channels) => channel.map(usize::from),
            Some(Target::Vfo { .. }) => Some(self.vfo_point),
            None => None,
        };
        let Some(index) = index.filter(|&index| index < CHANNEL_COUNT) else {
            return Ok(Action::None);
        };
        self.advance(now)?;
        self.skipped[index / 8] |= 1 << (index % 8);
        self.issue(now)
    }

    /// Acknowledge only the current request and actual runtime Receiving state.
    /// Old/wrong-phase/non-Receiving ACKs neither advance time nor extend timeout.
    /// The accepting call starts a full new dwell interval after RF settling.
    pub fn tune_ack(
        &mut self,
        ticket: Ticket,
        now: u32,
        radio_state: super::State,
    ) -> Result<bool, Error> {
        if self.status.phase != Phase::AwaitingTune
            || self.status.ticket != Some(ticket)
            || radio_state != super::State::Receiving
        {
            return Ok(false);
        }
        self.advance(now)?;
        if now.wrapping_sub(self.since) >= TUNE_TIMEOUT_MS {
            return Err(self.fail(Error::TuneTimeout));
        }
        self.status.phase = Phase::Dwelling;
        self.since = now;
        Ok(true)
    }

    /// `signal_or_audio_open` is a fresh accepted signal/audio observation, not a
    /// placeholder RSSI threshold. At most one tune is emitted per call.
    pub fn tick(&mut self, now: u32, signal_or_audio_open: bool) -> Result<Action, Error> {
        self.tick_with_cursor_hold(now, signal_or_audio_open, false)
    }

    /// A pending short gesture can defer timed cursor moves. RF observations,
    /// tune deadlines and explicit cancel/skip still take effect.
    pub fn tick_with_cursor_hold(
        &mut self,
        now: u32,
        signal_or_audio_open: bool,
        cursor_held: bool,
    ) -> Result<Action, Error> {
        if !self.active() {
            return Ok(Action::None);
        }
        self.advance(now)?;
        match self.status.phase {
            Phase::AwaitingTune => {
                if now.wrapping_sub(self.since) >= TUNE_TIMEOUT_MS {
                    return Err(self.fail(Error::TuneTimeout));
                }
            }
            Phase::Dwelling => {
                if signal_or_audio_open {
                    self.status.phase = Phase::Paused;
                    self.since = now;
                } else if !cursor_held && now.wrapping_sub(self.since) >= DWELL_MS {
                    return self.issue(now);
                }
            }
            Phase::Paused => {
                if !signal_or_audio_open {
                    self.status.phase = Phase::Quiet;
                    self.since = now;
                }
            }
            Phase::Quiet => {
                if signal_or_audio_open {
                    self.status.phase = Phase::Paused;
                    self.since = now;
                } else if !cursor_held && now.wrapping_sub(self.since) >= RESUME_MS {
                    return self.issue(now);
                }
            }
            Phase::Idle | Phase::Stopped => {}
        }
        Ok(Action::None)
    }

    /// Manual navigation or either physical PTT must call this before RF action.
    /// Idempotent: stop is emitted once, no hold/release-triggered auto-resume.
    pub fn cancel(&mut self) -> Action {
        let active = self.active();
        self.status.phase = Phase::Stopped;
        self.status.ticket = None;
        if active {
            Action::Stop
        } else {
            Action::None
        }
    }
}
impl Default for Scheduler {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::State;
    fn ack(scan: &mut Scheduler, now: u32) {
        assert!(scan
            .tune_ack(scan.status().ticket.unwrap(), now, State::Receiving)
            .unwrap());
    }

    #[test]
    fn timed_render_caps_do_not_starve_held_cursor_after_wrap() {
        let mut scan = Scheduler::new();
        let start = u32::MAX - 10;
        scan.since = start;
        assert_eq!(scan.render_limit(start, false), u16::MAX);
        for (phase, duration) in [(Phase::Dwelling, DWELL_MS), (Phase::Quiet, RESUME_MS)] {
            scan.status.phase = phase;
            let end = start.wrapping_add(duration);
            for (left, limit) in [
                (15, u16::MAX),
                (14, 6),
                (5, 6),
                (4, 4),
                (3, 3),
                (2, 1),
                (1, 0),
                (0, 0),
            ] {
                assert_eq!(scan.render_limit(end - left, false), limit);
            }
            assert_eq!(scan.render_limit(end + 1, false), 0);
            assert_eq!(scan.render_limit(end + 1, true), u16::MAX);
        }
    }

    #[test]
    fn marked_vfo_is_never_tuned_and_an_entirely_marked_grid_stops() {
        let target = Target::Vfo {
            low: 14_400_000,
            high: 14_402_500,
            step: 2_500,
        };
        let mut scan = Scheduler::new();
        let first = scan.start(target, 1).unwrap();
        assert_eq!(
            scan.omit_marked_vfo(first, |f| f == 14_400_000),
            Action::TuneFrequency(14_402_500)
        );
        scan.cancel();
        let first = scan.start(target, 2).unwrap();
        assert_eq!(scan.omit_marked_vfo(first, |_| true), Action::Stop);
        assert!(!scan.active());
        let restored = scan.start(target, 3).unwrap();
        assert_eq!(
            scan.omit_marked_vfo(restored, |_| false),
            Action::TuneFrequency(14_400_000)
        );
    }

    #[test]
    fn journal_requires_confirmed_rx_and_counts_openings_not_poll_iterations() {
        use crate::{Audio, Signal};
        let audio = Audio {
            modulation: uv98_rf_sequence::Modulation::Fm,
            gain: 1,
            dac: 1,
            squelch: 1,
            monitor: false,
            tone_required: false,
        };
        let signal = Signal {
            rssi: 203,
            squelch_open: true,
            audio_open: true,
            status_0c: 2,
            am_gain_index: 0,
        };
        let hz = 14_550_000;
        let sample = |s, a| FindSample::measured(hz, s, a);
        let mut scan = Scheduler::new();
        scan.start(
            Target::Vfo {
                low: hz,
                high: hz,
                step: 1250,
            },
            1,
        )
        .unwrap();
        assert_eq!(scan.observe_find(sample(signal, audio)), None);
        ack(&mut scan, 2);
        assert_eq!(
            scan.observe_find(sample(
                signal,
                Audio {
                    monitor: true,
                    ..audio
                }
            )),
            None
        );
        assert_eq!(
            scan.observe_find(sample(
                signal,
                Audio {
                    squelch: 0,
                    ..audio
                }
            )),
            None
        );
        assert_eq!(
            scan.observe_find(sample(
                Signal {
                    status_0c: 0,
                    ..signal
                },
                audio
            )),
            None
        );
        assert_eq!(
            scan.observe_find(sample(
                Signal {
                    audio_open: false,
                    ..signal
                },
                audio
            )),
            None
        );
        assert_eq!(scan.observe_find(sample(signal, audio)), Some((203, true)));
        assert_eq!(scan.observe_find(sample(signal, audio)), None);
        assert_eq!(
            scan.observe_find(sample(
                Signal {
                    rssi: 225,
                    ..signal
                },
                audio
            )),
            Some((225, false))
        );
        assert_eq!(
            scan.observe_find(sample(
                Signal {
                    status_0c: 0,
                    ..signal
                },
                audio
            )),
            None
        );
        assert_eq!(scan.observe_find(sample(signal, audio)), Some((203, true)));
        assert_eq!(
            scan.tick(2 + DWELL_MS, false).unwrap(),
            Action::TuneFrequency(hz)
        );
        assert_eq!(scan.observe_find(sample(signal, audio)), None);
        ack(&mut scan, 3 + DWELL_MS);
        assert_eq!(scan.observe_find(sample(signal, audio)), Some((203, true)));
    }

    fn next_in_zone(
        order: &mut ZoneOrder,
        members: &[u16],
        current: Option<u16>,
        skipped: &[u8; CHANNEL_COUNT / 8],
        force_ordinary: bool,
    ) -> Option<u16> {
        order.next(current, skipped, force_ordinary, |anchor, excluded| {
            let start = members
                .iter()
                .position(|&channel| Some(channel) == anchor)
                .map_or(0, |position| position + 1);
            members
                .iter()
                .copied()
                .cycle()
                .skip(start)
                .take(members.len())
                .find(|&channel| {
                    let index = usize::from(channel);
                    Some(channel) != excluded && skipped[index / 8] & (1 << (index % 8)) == 0
                })
        })
    }

    #[test]
    fn priority_visits_preserve_ordinary_zone_order_and_wrap() {
        let members = [4, 8, 3, 9];
        let skipped = [0; CHANNEL_COUNT / 8];
        let mut order = ZoneOrder::new(8, Some(9));
        let mut current = Some(9);
        for channel in [4, 8, 3, 8, 9, 8, 4] {
            current = next_in_zone(&mut order, &members, current, &skipped, false);
            assert_eq!(current, Some(channel));
        }

        let mut order = ZoneOrder::new(u16::MAX, None);
        let mut current = None;
        for channel in [4, 8, 3, 9, 4] {
            current = next_in_zone(&mut order, &members, current, &skipped, false);
            assert_eq!(current, Some(channel));
        }
    }

    #[test]
    fn skipping_an_ordinary_or_priority_channel_takes_precedence_over_the_next_probe() {
        let members = [1, 2, 3, 7];
        let mut skipped = [0; CHANNEL_COUNT / 8];
        let mut order = ZoneOrder::new(7, None);
        assert_eq!(
            next_in_zone(&mut order, &members, None, &skipped, false),
            Some(1)
        );
        skipped[0] |= 1 << 1;
        assert_eq!(
            next_in_zone(&mut order, &members, Some(1), &skipped, true),
            Some(2)
        );
        assert_eq!(
            next_in_zone(&mut order, &members, Some(2), &skipped, false),
            Some(7)
        );
        skipped[0] |= 1 << 7;
        assert_eq!(
            next_in_zone(&mut order, &members, Some(7), &skipped, true),
            Some(3)
        );
        assert_eq!(
            next_in_zone(&mut order, &members, Some(3), &skipped, false),
            Some(2)
        );
        assert_eq!(
            next_in_zone(&mut order, &members, Some(2), &skipped, false),
            Some(3)
        );
    }

    #[test]
    fn single_member_and_exhausted_zone_never_retune_the_current_channel() {
        let mut skipped = [0; CHANNEL_COUNT / 8];
        let mut order = ZoneOrder::new(7, None);
        assert_eq!(
            next_in_zone(&mut order, &[7], None, &skipped, false),
            Some(7)
        );
        assert_eq!(
            next_in_zone(&mut order, &[7], Some(7), &skipped, false),
            None
        );
        skipped[0] |= 1 << 7;
        assert_eq!(
            next_in_zone(&mut order, &[7], Some(7), &skipped, true),
            None
        );

        let mut order = ZoneOrder::new(7, Some(1));
        assert_eq!(
            next_in_zone(&mut order, &[1, 7], Some(1), &skipped, false),
            None
        );
        skipped[0] = 1 << 1;
        assert_eq!(
            next_in_zone(&mut order, &[1, 7], Some(1), &skipped, true),
            Some(7)
        );
        assert_eq!(
            next_in_zone(&mut order, &[1, 7], Some(7), &skipped, false),
            None
        );
    }

    #[test]
    fn priority_waits_for_the_normal_tune_ack_dwell_and_closed_audio() {
        let members = [1, 2, 7];
        let mut order = ZoneOrder::new(7, None);
        let mut scan = Scheduler::new();
        assert_eq!(scan.start(Target::Channels, 0), Ok(Action::NextChannel));
        let current = next_in_zone(&mut order, &members, None, scan.skipped_channels(), false);
        assert_eq!(current, Some(1));
        let ordinary_ticket = scan.status().ticket.unwrap();

        assert_eq!(scan.tick(200, false), Ok(Action::None));
        assert_eq!(
            scan.tune_ack(ordinary_ticket, 200, State::Configuring),
            Ok(false)
        );
        ack(&mut scan, 200);
        assert_eq!(scan.tick(200 + DWELL_MS - 1, false), Ok(Action::None));
        assert_eq!(scan.tick(200 + DWELL_MS, true), Ok(Action::None));
        assert_eq!(scan.tick(1_000, true), Ok(Action::None));
        assert_eq!(scan.tick(1_001, false), Ok(Action::None));
        assert_eq!(scan.tick(1_001 + RESUME_MS - 1, false), Ok(Action::None));
        assert_eq!(
            scan.tick_with_cursor_hold(1_001 + RESUME_MS, false, true),
            Ok(Action::None)
        );
        assert_eq!(scan.tick(1_002 + RESUME_MS, false), Ok(Action::NextChannel));

        let current = next_in_zone(
            &mut order,
            &members,
            current,
            scan.skipped_channels(),
            false,
        );
        assert_eq!(current, Some(7));
        assert_eq!(
            scan.tune_ack(ordinary_ticket, 1_510, State::Receiving),
            Ok(false)
        );
        ack(&mut scan, 1_510);
        assert_eq!(scan.tick(1_510 + DWELL_MS - 1, false), Ok(Action::None));
        assert_eq!(scan.tick(1_510 + DWELL_MS, true), Ok(Action::None));
        assert_eq!(scan.tick(2_000, true), Ok(Action::None));
        assert_eq!(scan.skip_current(2_001, current), Ok(Action::NextChannel));
        assert_eq!(
            next_in_zone(&mut order, &members, current, scan.skipped_channels(), true),
            Some(2)
        );
    }

    #[test]
    fn channels_wait_for_receiving_then_full_dwell() {
        let mut scan = Scheduler::new();
        assert_eq!(scan.start(Target::Channels, 0), Ok(Action::NextChannel));
        let ticket = scan.status().ticket.unwrap();
        for state in [
            State::Off,
            State::Configuring,
            State::Transmitting,
            State::Failed,
        ] {
            assert_eq!(scan.tune_ack(ticket, 50, state), Ok(false));
        }
        assert_eq!(scan.tick(1000, false), Ok(Action::None));
        ack(&mut scan, 1000);
        assert_eq!(scan.tick(1149, false), Ok(Action::None));
        assert_eq!(scan.tick(1150, false), Ok(Action::NextChannel));
        assert_ne!(scan.status().ticket, Some(ticket));
        assert_eq!(scan.tick(1151, false), Ok(Action::None));
    }

    #[test]
    fn signal_pause_restarts_quiet_timer_and_never_hops_during_audio() {
        let mut scan = Scheduler::new();
        scan.start(Target::Channels, 0).unwrap();
        ack(&mut scan, 10);
        assert_eq!(scan.tick(20, true), Ok(Action::None));
        assert_eq!(scan.status().phase, Phase::Paused);
        assert_eq!(scan.tick(10_000, true), Ok(Action::None));
        assert_eq!(scan.tick(10_001, false), Ok(Action::None));
        assert_eq!(scan.tick(10_500, false), Ok(Action::None));
        assert_eq!(scan.tick(10_501, true), Ok(Action::None));
        assert_eq!(scan.tick(10_600, false), Ok(Action::None));
        assert_eq!(scan.tick(11_099, false), Ok(Action::None));
        assert_eq!(scan.tick(11_100, false), Ok(Action::NextChannel));
    }

    #[test]
    fn memory_skip_advances_only_from_signal_pause_and_expires_on_restart() {
        let mut scan = Scheduler::new();
        scan.start(Target::Channels, 0).unwrap();
        let ticket = scan.status().ticket;
        assert_eq!(scan.skip_current(1, Some(1023)), Ok(Action::None));
        assert_eq!(scan.status().ticket, ticket);
        ack(&mut scan, 2);
        assert_eq!(scan.skip_current(3, Some(1023)), Ok(Action::None));
        scan.tick(4, true).unwrap();
        assert!(scan.paused());
        assert_eq!(scan.skip_current(5, None), Ok(Action::None));
        assert_eq!(scan.skip_current(5, Some(1024)), Ok(Action::None));
        assert_eq!(scan.skip_current(5, Some(1023)), Ok(Action::NextChannel));
        assert!(!scan.paused());
        assert_ne!(scan.status().ticket, ticket);
        assert_eq!(scan.skipped_channels()[127], 0x80);
        assert_eq!(scan.tick(6, true), Ok(Action::None));

        scan.cancel();
        assert_eq!(scan.skip_current(7, Some(0)), Ok(Action::None));
        scan.start(Target::Channels, 8).unwrap();
        assert_eq!(scan.skipped_channels(), &[0; 128]);
    }

    #[test]
    fn vfo_skip_advances_during_quiet_wraps_and_stops_when_exhausted() {
        let mut scan = Scheduler::new();
        let target = Target::Vfo {
            low: 10,
            high: 23,
            step: 6,
        };
        assert_eq!(scan.start(target, 0), Ok(Action::TuneFrequency(10)));
        ack(&mut scan, 1);
        scan.tick(2, true).unwrap();
        scan.tick(3, false).unwrap();
        assert!(scan.paused());
        assert_eq!(scan.skip_current(4, None), Ok(Action::TuneFrequency(16)));
        ack(&mut scan, 5);
        assert_eq!(
            scan.tick(5 + DWELL_MS, false),
            Ok(Action::TuneFrequency(22))
        );
        ack(&mut scan, 156);
        assert_eq!(scan.tick(306, false), Ok(Action::TuneFrequency(16)));
        ack(&mut scan, 307);
        scan.tick(308, true).unwrap();
        assert_eq!(scan.skip_current(309, None), Ok(Action::TuneFrequency(22)));
        ack(&mut scan, 310);
        scan.tick(311, true).unwrap();
        assert_eq!(scan.skip_current(312, None), Ok(Action::Stop));
        assert_eq!(scan.status().frequency, Some(22));
        assert!(!scan.active());
        assert_eq!(scan.tick(313, true), Ok(Action::None));
        assert_eq!(scan.start(target, 314), Ok(Action::TuneFrequency(10)));
    }

    #[test]
    fn vfo_bounds_nondivisible_span_and_no_catchup() {
        let mut scan = Scheduler::new();
        let low = u32::MAX - 10;
        assert_eq!(
            scan.start(
                Target::Vfo {
                    low,
                    high: u32::MAX,
                    step: 6
                },
                0
            ),
            Ok(Action::TuneFrequency(low))
        );
        ack(&mut scan, 0);
        assert_eq!(scan.tick(20_000, false), Ok(Action::TuneFrequency(low + 6)));
        ack(&mut scan, 20_001);
        assert_eq!(scan.tick(20_151, false), Ok(Action::TuneFrequency(low)));
        assert_eq!(scan.tick(20_152, false), Ok(Action::None));
    }

    #[test]
    fn one_point_and_oversized_step_remain_bounded() {
        for (low, high, step) in [(10, 10, 1), (10, 11, 100), (1, u32::MAX, u32::MAX)] {
            let mut scan = Scheduler::new();
            assert_eq!(
                scan.start(Target::Vfo { low, high, step }, 0),
                Ok(Action::TuneFrequency(low))
            );
            ack(&mut scan, 1);
            assert_eq!(scan.tick(151, false), Ok(Action::TuneFrequency(low)));
        }
    }

    #[test]
    fn wrong_generation_late_ack_and_deadline_equality() {
        let mut scan = Scheduler::new();
        scan.start(Target::Channels, 0).unwrap();
        let old = scan.status().ticket.unwrap();
        ack(&mut scan, 0);
        scan.tick(DWELL_MS, false).unwrap();
        let current = scan.status().ticket.unwrap();
        assert_eq!(scan.tune_ack(old, 123_456, State::Receiving), Ok(false));
        assert_eq!(
            scan.tune_ack(current, DWELL_MS + TUNE_TIMEOUT_MS, State::Receiving),
            Err(Error::TuneTimeout)
        );
        assert_eq!(scan.status().phase, Phase::Stopped);
        assert_eq!(scan.tune_ack(current, 1, State::Receiving), Ok(false));
    }

    #[test]
    fn clock_wrap_works_backward_or_half_range_stops() {
        let mut scan = Scheduler::new();
        scan.start(Target::Channels, u32::MAX - 50).unwrap();
        ack(&mut scan, u32::MAX - 20);
        assert_eq!(scan.tick(128, false), Ok(Action::None));
        assert_eq!(scan.tick(129, false), Ok(Action::NextChannel));
        assert_eq!(scan.tick(128, false), Err(Error::Clock));
        assert_eq!(scan.status().phase, Phase::Stopped);
        let mut scan = Scheduler::new();
        scan.start(Target::Channels, 0).unwrap();
        assert_eq!(scan.tick(1 << 31, false), Err(Error::Clock));
    }

    #[test]
    fn cancel_is_terminal_until_explicit_new_start_and_rejects_old_ack() {
        let mut scan = Scheduler::new();
        scan.start(Target::Channels, 0).unwrap();
        let old = scan.status().ticket.unwrap();
        assert_eq!(scan.cancel(), Action::Stop);
        assert_eq!(scan.cancel(), Action::None);
        assert_eq!(scan.tick(999_999, true), Ok(Action::None));
        assert_eq!(scan.tick(1_000_000, false), Ok(Action::None));
        assert_eq!(scan.tune_ack(old, 0, State::Receiving), Ok(false));
        assert_eq!(
            scan.start(Target::Channels, 1_000_001),
            Ok(Action::NextChannel)
        );
        assert_ne!(scan.status().ticket, Some(old));
        assert_eq!(scan.tune_ack(old, 1_000_002, State::Receiving), Ok(false));
    }

    #[test]
    fn explicit_restart_reanchors_time_without_accepting_old_tickets() {
        for (then, idle) in [
            (0_u32, (1 << 31) - 1),
            (0, 1 << 31),
            (u32::MAX - 20, (1 << 31) + 1),
            (0, u32::MAX - 25),
        ] {
            let mut scan = Scheduler::new();
            scan.start(Target::Channels, then).unwrap();
            let old = scan.status().ticket.unwrap();
            assert_eq!(scan.cancel(), Action::Stop);
            let now = then.wrapping_add(idle);
            assert_eq!(scan.tick(now, true), Ok(Action::None));
            assert_eq!(scan.start(Target::Channels, now), Ok(Action::NextChannel));
            assert_ne!(scan.status().ticket, Some(old));
            assert_eq!(scan.tune_ack(old, then, State::Receiving), Ok(false));
            ack(&mut scan, now);
            assert_eq!(
                scan.tick(now.wrapping_add(DWELL_MS - 1), false),
                Ok(Action::None)
            );
            assert_eq!(
                scan.tick(now.wrapping_add(DWELL_MS), false),
                Ok(Action::NextChannel)
            );
        }
    }

    #[test]
    fn repeated_start_still_checks_the_live_clock_before_busy() {
        for invalid in [99, 100 + (1 << 31)] {
            let mut scan = Scheduler::new();
            scan.start(Target::Channels, 100).unwrap();
            assert_eq!(scan.start(Target::Channels, invalid), Err(Error::Clock));
            assert_eq!(scan.status().phase, Phase::Stopped);
            assert_eq!(scan.status().ticket, None);
        }
    }

    #[test]
    fn invalid_ranges_timeout_and_busy_are_stopped() {
        for target in [
            Target::Vfo {
                low: 0,
                high: 1,
                step: 1,
            },
            Target::Vfo {
                low: 2,
                high: 1,
                step: 1,
            },
            Target::Vfo {
                low: 1,
                high: 2,
                step: 0,
            },
            Target::Vfo {
                low: 1,
                high: CHANNEL_COUNT as u32 + 1,
                step: 1,
            },
        ] {
            let mut scan = Scheduler::new();
            assert_eq!(scan.start(target, 0), Err(Error::InvalidRange));
            assert_eq!(scan.status().phase, Phase::Stopped);
        }
        let mut scan = Scheduler::new();
        scan.start(Target::Channels, 0).unwrap();
        assert_eq!(scan.tick(TUNE_TIMEOUT_MS, false), Err(Error::TuneTimeout));
        let mut scan = Scheduler::new();
        scan.start(Target::Channels, 0).unwrap();
        assert_eq!(scan.start(Target::Channels, 1), Err(Error::Busy));
        assert_eq!(scan.status().phase, Phase::Stopped);
    }
}
