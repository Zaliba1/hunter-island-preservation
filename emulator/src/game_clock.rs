// SPDX-License-Identifier: MPL-2.0
//! Session-local game time. Keep host input, audio, diagnostics and I/O in real time.

use std::time::{Duration, Instant};

// Remain on the original phase, including when now == due + n * interval.
// Integer nanoseconds avoid rounding down at an exact boundary or multiplying
// a large number of missed intervals into a u32.
pub(crate) fn next_delay(overdue: Duration, interval: Duration) -> Duration {
    let remaining = interval.as_nanos() - overdue.as_nanos() % interval.as_nanos();
    Duration::new((remaining / 1_000_000_000) as u64, (remaining % 1_000_000_000) as u32)
}

#[test]
fn repeats_never_schedule_an_immediate_second_tick() {
    let interval = Duration::from_millis(100);
    for (late, delay) in [(0,100), (99,1), (100,100), (150,50), (200,100), (201,99)] {
        assert_eq!(next_delay(Duration::from_millis(late), interval), Duration::from_millis(delay));
    }
    let tick = Duration::from_nanos(16_666_667);
    assert_eq!(next_delay(tick * 3 - Duration::from_nanos(1), tick), Duration::from_nanos(1));
    assert_eq!(next_delay(tick * 3, tick), tick);
    assert_eq!(next_delay(Duration::from_secs(86400 * 10), Duration::from_micros(100)), Duration::from_micros(100));
}

pub(crate) struct GameClock {
    host_anchor: Instant,
    game_anchor: Instant,
    #[cfg(any(target_os = "android", test))]
    epoch: (Instant, std::time::SystemTime),
    quarters: u8,
}

impl GameClock {
    pub fn new(now: Instant) -> Self {
        Self {
            host_anchor: now, game_anchor: now, quarters: 4,
            #[cfg(any(target_os = "android", test))]
            epoch: (now, std::time::SystemTime::now()),
        }
    }

    pub fn at(&self, host: Instant) -> Instant {
        let elapsed = host.saturating_duration_since(self.host_anchor);
        self.game_anchor + if self.quarters == 4 {
            elapsed
        } else {
            elapsed.mul_f64(f64::from(self.quarters) / 4.0)
        }
    }

    // Guest threads are stopped between these samples. Freeze every monotonic
    // deadline at the same instant, at the rate in effect before suspension.
    #[cfg(any(target_os = "android", test))]
    pub fn resume(&mut self, paused: Instant, resumed: Instant) {
        self.game_anchor = self.at(paused);
        self.host_anchor = resumed;
    }

    // Cocos2d uses gettimeofday for frame deltas. A host whose monotonic clock
    // stops in deep sleep can still advance SystemTime while the screen is off.
    #[cfg(any(target_os = "android", test))]
    pub fn frame_time(&self, host: Instant) -> std::time::SystemTime {
        self.epoch.1 + self.at(host).saturating_duration_since(self.epoch.0)
    }

    pub fn host_delay(&self, game_delay: Duration) -> Duration {
        if self.quarters == 4 {
            game_delay
        } else {
            game_delay.div_f64(f64::from(self.quarters) / 4.0)
        }
    }

    pub fn step(&mut self, now: Instant, faster: bool) -> u8 {
        // Settle elapsed time at the old rate. Pending game deadlines stay put.
        self.game_anchor = self.at(now);
        self.host_anchor = now;
        self.quarters = if faster {
            (self.quarters + 1).min(40)
        } else {
            (self.quarters - 1).max(1)
        };
        self.quarters
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suspension_preserves_frame_deltas_and_pending_deadlines_at_every_rate() {
        let start = Instant::now();
        let at = |s| start + Duration::from_secs(s);
        for quarters in [1u8, 4, 8, 40] {
            let mut clock = GameClock::new(start);
            while clock.quarters != quarters { clock.step(start, quarters > 4); }
            for secs in [10, 80] {
                let before = clock.at(at(secs));
                let frame = clock.frame_time(at(secs));
                let due = before + Duration::from_secs(quarters.into());
                clock.resume(at(secs), at(secs + 60));
                assert_eq!(clock.at(at(secs + 60)), before);
                assert_eq!(clock.frame_time(at(secs + 60)), frame);
                assert_eq!(clock.at(at(secs + 64)), due);
                assert_eq!(clock.host_delay(due - before), Duration::from_secs(4));
            }
        }
    }

    #[test]
    fn all_quarter_steps_are_bounded_and_reversible() {
        let start = Instant::now();
        let mut clock = GameClock::new(start);
        assert_eq!(clock.quarters, 4);
        for expected in [3, 2, 1, 1] {
            assert_eq!(clock.step(start, false), expected);
        }
        for q in 1..=40 {
            assert_eq!(clock.at(start + Duration::from_secs(4)), start + Duration::from_secs(q));
            assert_eq!(clock.host_delay(Duration::from_secs(q)), Duration::from_secs(4));
            assert_eq!(clock.step(start, true), (q + 1).min(40) as u8);
        }
        for q in (1..40).rev() {
            assert_eq!(clock.step(start, false), q);
        }
    }

    #[test]
    fn changes_preserve_elapsed_time_and_retime_pending_callbacks() {
        let start = Instant::now();
        let mut clock = GameClock::new(start);
        let at = |s| start + Duration::from_secs(s);
        let deadline = at(124);
        for _ in 0..3 {
            clock.step(at(120), false);
        }
        assert_eq!(clock.at(at(120)), at(120));
        assert_eq!(clock.host_delay(deadline - clock.at(at(120))), Duration::from_secs(16));
        for _ in 0..7 {
            clock.step(at(128), true);
        }
        assert_eq!(clock.at(at(128)), at(122));
        assert_eq!(clock.host_delay(deadline - clock.at(at(128))), Duration::from_secs(1));
        assert_eq!(clock.at(at(129)), deadline);
        for _ in 0..4 {
            clock.step(at(129), false);
        }
        assert_eq!(clock.at(at(130)), at(125));
    }
}
