const QUIET_MS: u32 = 750;
const RETRY_INTERVAL_MS: u32 = 30_000;

pub fn rx_quiet(status: u16, audio_open: bool, forced_open: bool) -> bool {
    status & 2 == 0 && (!audio_open || forced_open)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Write {
    Deferred,
    Unavailable,
    Ready,
}

// A missing store also covers a cold start with an unreadable stock identity.
// Never turn that fallback into a transferable profile.
pub fn profile_available<S>(
    store: Option<&S>,
    has_record: bool,
    menu_valid: bool,
    erased: impl FnOnce(&S) -> bool,
) -> bool {
    menu_valid && store.is_some_and(|s| has_record || erased(s))
}

pub fn admit_write(
    dirty: bool,
    eligible: bool,
    store_available: bool,
    fresh_quiet: impl FnOnce() -> bool,
) -> Write {
    if !dirty || !eligible {
        Write::Deferred
    } else if !store_available {
        Write::Unavailable
    } else if fresh_quiet() {
        Write::Ready
    } else {
        Write::Deferred
    }
}

/// A position-only write cannot change the effective name, microphone gain
/// or menu. Do not reload their raw legacy encodings or restart light timers.
/// Always reconcile positions: even a failed readback can follow a commit.
#[inline(always)]
pub fn reconcile(
    saved: &mut uv98_settings_store::Settings,
    stored: &uv98_settings_store::Settings,
    explicit: bool,
    restore_menu: impl FnOnce(&uv98_settings_store::MenuBytes) -> bool,
) {
    if explicit {
        let previous = saved.menu;
        *saved = *stored;
        saved.menu = stored.menu.filter(restore_menu).or(previous);
    } else {
        saved.positions = stored.positions;
    }
}

pub struct PositionSave {
    saved: [u32; 2],
    pending: Option<[u32; 2]>,
    quiet_since: u32,
    last_failure: Option<u32>,
}

impl PositionSave {
    pub fn new(boot: [u32; 2], now: u32) -> Self {
        Self {
            saved: boot,
            pending: None,
            quiet_since: now,
            last_failure: None,
        }
    }

    #[cfg_attr(target_arch = "arm", inline(never))]
    pub fn observe(&mut self, eligible: Option<[u32; 2]>, now: u32) -> Option<[u32; 2]> {
        if eligible != self.pending {
            self.pending = eligible;
            self.quiet_since = now;
        }
        let position = eligible?;
        (position != self.saved
            && now.wrapping_sub(self.quiet_since) >= QUIET_MS
            && self
                .last_failure
                .is_none_or(|last| now.wrapping_sub(last) >= RETRY_INTERVAL_MS))
        .then_some(position)
    }

    pub fn attempted(&mut self, now: u32, durable: Option<[u32; 2]>) {
        if let Some(position) = durable {
            self.saved = position;
        }
        self.last_failure = (durable != self.pending).then_some(now);
    }
}
