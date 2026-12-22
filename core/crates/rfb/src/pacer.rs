use std::time::{Duration, Instant};

use crate::client::PUSH_PAUSED;

const BEHIND: Duration = Duration::from_millis(50);
const FAR_BEHIND: Duration = Duration::from_millis(150);
const CAUGHT_UP: Duration = Duration::from_millis(10);
const CALM: Duration = Duration::from_secs(1);
const DRAIN_WAIT: Duration = Duration::from_secs(1);
const DRAIN_BYTES: u64 = 128 << 20;
// Past this much undecoded data a client ends the session: draining did not help.
pub const MAX_BACKLOG_BYTES: u64 = 2 << 30;

// The Mac reads no input while it writes an update, so a client that cannot keep up must slow it
// down. Paced, the Mac waits the interval after each update it finishes; draining, it pushes
// nothing until the client has caught up and asks for the whole framebuffer again.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Pacing {
    #[default]
    Immediate,
    Behind,
    FarBehind,
    Draining,
}

impl Pacing {
    pub fn interval_us(self) -> u32 {
        match self {
            Self::Immediate => 0,
            Self::Behind => 16_667,
            Self::FarBehind => 33_333,
            Self::Draining => PUSH_PAUSED,
        }
    }

    fn step_down(self) -> Self {
        match self {
            Self::Draining => Self::FarBehind,
            Self::FarBehind => Self::Behind,
            Self::Behind | Self::Immediate => Self::Immediate,
        }
    }
}

// How far decoding lags, as the caller sees it when it takes a message: how long that message
// waited, and how many bytes still wait behind it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Backlog {
    pub wait: Duration,
    pub bytes: u64,
}

// The pacing policy, without a clock: the caller reports each backlog with the time it took it
// and hands the level returned to StreamDriver::set_pacing. A level rises at once and falls one
// step for each second of messages taken without waiting; a drain ends when nothing waits.
#[derive(Clone, Copy, Debug, Default)]
pub struct Pacer {
    pacing: Pacing,
    calm_since: Option<Instant>,
}

impl Pacer {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn pacing(&self) -> Pacing {
        self.pacing
    }

    pub fn observe(&mut self, backlog: Backlog, now: Instant) -> Pacing {
        if backlog.wait > CAUGHT_UP {
            self.calm_since = None;
        }
        let current = self.pacing;
        self.pacing = if current == Pacing::Draining {
            if backlog.bytes == 0 {
                self.calm_since = None;
                Pacing::FarBehind
            } else {
                Pacing::Draining
            }
        } else if backlog.wait >= DRAIN_WAIT || backlog.bytes >= DRAIN_BYTES {
            Pacing::Draining
        } else if backlog.wait >= FAR_BEHIND {
            Pacing::FarBehind
        } else if backlog.wait >= BEHIND {
            current.max(Pacing::Behind)
        } else if backlog.wait <= CAUGHT_UP {
            let since = *self.calm_since.get_or_insert(now);
            if now.saturating_duration_since(since) >= CALM {
                self.calm_since = Some(now);
                current.step_down()
            } else {
                current
            }
        } else {
            current
        };
        self.pacing
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(millis: u64) -> Duration {
        Duration::from_millis(millis)
    }

    fn waited(millis: u64) -> Backlog {
        Backlog {
            wait: ms(millis),
            bytes: 1000,
        }
    }

    #[test]
    fn rises_at_once_and_falls_a_step_a_calm_second() {
        let t0 = Instant::now();
        let mut pacer = Pacer::new();
        assert_eq!(pacer.observe(waited(30), t0), Pacing::Immediate);
        assert_eq!(pacer.observe(waited(60), t0), Pacing::Behind);
        assert_eq!(pacer.observe(waited(30), t0), Pacing::Behind);
        assert_eq!(pacer.observe(waited(200), t0), Pacing::FarBehind);
        assert_eq!(
            pacer.observe(waited(60), t0),
            Pacing::FarBehind,
            "no fall while behind"
        );
        assert_eq!(pacer.observe(waited(5), t0), Pacing::FarBehind);
        assert_eq!(pacer.observe(waited(5), t0 + ms(900)), Pacing::FarBehind);
        assert_eq!(pacer.observe(waited(5), t0 + ms(1000)), Pacing::Behind);
        assert_eq!(pacer.observe(waited(5), t0 + ms(1500)), Pacing::Behind);
        assert_eq!(pacer.observe(waited(5), t0 + ms(2000)), Pacing::Immediate);
        assert_eq!(pacer.observe(waited(5), t0 + ms(5000)), Pacing::Immediate);
    }

    #[test]
    fn a_wait_between_the_thresholds_restarts_the_calm_second() {
        let t0 = Instant::now();
        let mut pacer = Pacer::new();
        pacer.observe(waited(60), t0);
        pacer.observe(waited(5), t0);
        assert_eq!(pacer.observe(waited(20), t0 + ms(800)), Pacing::Behind);
        assert_eq!(pacer.observe(waited(5), t0 + ms(1200)), Pacing::Behind);
        assert_eq!(pacer.observe(waited(5), t0 + ms(2100)), Pacing::Behind);
        assert_eq!(pacer.observe(waited(5), t0 + ms(2200)), Pacing::Immediate);
    }

    #[test]
    fn drains_an_extreme_backlog_until_nothing_waits() {
        let t0 = Instant::now();
        let mut pacer = Pacer::new();
        assert_eq!(pacer.observe(waited(1200), t0), Pacing::Draining);
        assert_eq!(
            pacer.observe(waited(0), t0 + ms(10)),
            Pacing::Draining,
            "a drain ends only when nothing waits"
        );
        let empty = Backlog {
            wait: ms(400),
            bytes: 0,
        };
        assert_eq!(pacer.observe(empty, t0 + ms(20)), Pacing::FarBehind);
        assert_eq!(pacer.observe(waited(5), t0 + ms(30)), Pacing::FarBehind);
        assert_eq!(pacer.observe(waited(5), t0 + ms(1030)), Pacing::Behind);
        let mut pacer = Pacer::new();
        let heavy = Backlog {
            wait: ms(1),
            bytes: DRAIN_BYTES,
        };
        assert_eq!(pacer.observe(heavy, t0), Pacing::Draining);
        assert_eq!(Pacing::Draining.interval_us(), PUSH_PAUSED);
    }
}
