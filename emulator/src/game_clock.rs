// SPDX-License-Identifier: MPL-2.0
//! Session-local game time. Keep host input, audio, diagnostics and I/O in real time.

use std::time::{Duration, Instant};

pub(crate) struct GameClock {
    host_anchor: Instant,
    game_anchor: Instant,
    quarters: u8,
}

impl GameClock {
    pub fn new(now: Instant) -> Self {
        Self { host_anchor: now, game_anchor: now, quarters: 4 }
    }

    pub fn at(&self, host: Instant) -> Instant {
        let elapsed = host.saturating_duration_since(self.host_anchor);
        self.game_anchor + if self.quarters == 4 {
            elapsed
        } else {
            elapsed.mul_f64(f64::from(self.quarters) / 4.0)
        }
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
