//! Parks a window's display link once nothing has asked for a frame for a while, and wakes it
//! again on demand.
//!
//! The display link calls the frame callback every vsync while the window is visible, so an
//! idle window still wakes the main thread 60-120 times a second for frames it does not draw.
//! GPUI reports every frame demand through `PlatformWindow::frame_waker` (a view notified, an
//! animation frame requested, a throttled frame retried), so the link can stop after a quiet
//! period and be restarted by the waker.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// How long a window must go without frame demand before its display link is parked. Longer
/// than GPUI's one-second presentation sustain after fast input, which presents every frame
/// and so keeps the window busy on its own.
pub(crate) const IDLE_BEFORE_PARK: Duration = Duration::from_secs(1);

/// Frame demand shared between the window's waker, its renderer and its display-link tick.
/// Kept outside the window's lock: the waker can run while GPUI code holds it.
#[derive(Debug, Default)]
pub(crate) struct FrameDemand {
    busy: AtomicBool,
    parked: AtomicBool,
}

impl FrameDemand {
    /// Records that a frame was asked for or presented. Returns whether the display link was
    /// parked and must be restarted by the caller.
    pub(crate) fn note_demand(&self) -> bool {
        self.busy.store(true, Ordering::SeqCst);
        self.parked.swap(false, Ordering::SeqCst)
    }

    /// Takes whether any demand arrived since the last call.
    pub(crate) fn take_busy(&self) -> bool {
        self.busy.swap(false, Ordering::SeqCst)
    }

    pub(crate) fn set_parked(&self, parked: bool) {
        self.parked.store(parked, Ordering::SeqCst);
    }

    #[cfg(test)]
    fn is_parked(&self) -> bool {
        self.parked.load(Ordering::SeqCst)
    }
}

/// Decides, tick by tick, when an idle display link should park.
#[derive(Debug, Default)]
pub(crate) struct IdlePark {
    idle_since: Option<Instant>,
}

impl IdlePark {
    /// One display-link tick at `now`, `was_busy` when a frame was asked for or presented since
    /// the previous tick. Returns whether the link should park now.
    pub(crate) fn should_park_after_tick(&mut self, was_busy: bool, now: Instant) -> bool {
        if was_busy {
            self.idle_since = None;
            return false;
        }
        let idle_since = *self.idle_since.get_or_insert(now);
        if now.saturating_duration_since(idle_since) >= IDLE_BEFORE_PARK {
            self.idle_since = None;
            return true;
        }
        false
    }

    /// Forgets the quiet period, as the link was (re)started for another reason.
    pub(crate) fn reset(&mut self) {
        self.idle_since = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const VSYNC: Duration = Duration::from_micros(16_667);

    #[test]
    fn a_link_with_no_demand_parks_after_the_idle_period() {
        let start = Instant::now();
        let mut idle = IdlePark::default();
        let mut parked_at = None;
        for tick in 0..120_u32 {
            let now = start + VSYNC * tick;
            if idle.should_park_after_tick(false, now) {
                parked_at = Some(now - start);
                break;
            }
        }
        let parked_at = parked_at.expect("parks within two seconds");
        assert!(parked_at >= IDLE_BEFORE_PARK, "{parked_at:?}");
        assert!(parked_at < IDLE_BEFORE_PARK + VSYNC, "{parked_at:?}");
    }

    #[test]
    fn any_demand_restarts_the_idle_period() {
        let start = Instant::now();
        let mut idle = IdlePark::default();
        assert!(!idle.should_park_after_tick(false, start));
        assert!(!idle.should_park_after_tick(true, start + Duration::from_millis(900)));
        assert!(!idle.should_park_after_tick(false, start + Duration::from_millis(1_000)));
        assert!(!idle.should_park_after_tick(false, start + Duration::from_millis(1_999)));
        assert!(idle.should_park_after_tick(false, start + Duration::from_millis(2_000)));
    }

    #[test]
    fn a_reset_restarts_the_idle_period() {
        let start = Instant::now();
        let mut idle = IdlePark::default();
        assert!(!idle.should_park_after_tick(false, start));
        idle.reset();
        assert!(!idle.should_park_after_tick(false, start + Duration::from_millis(1_500)));
        assert!(idle.should_park_after_tick(false, start + Duration::from_millis(2_500)));
    }

    #[test]
    fn demand_on_a_parked_link_asks_for_one_restart() {
        let demand = FrameDemand::default();
        assert!(!demand.note_demand(), "not parked: nothing to restart");
        assert!(demand.take_busy());
        assert!(!demand.take_busy());
        demand.set_parked(true);
        assert!(demand.note_demand(), "parked: restart");
        assert!(!demand.note_demand(), "already restarting");
        assert!(!demand.is_parked());
        assert!(demand.take_busy());
    }
}
