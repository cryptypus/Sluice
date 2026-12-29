//! How fast data moves right now. Kept in memory only.

use sluice_core::Millis;
use std::collections::{HashMap, VecDeque};

/// Events arrive from Windows about once a second, not evenly. Steps of two
/// seconds make a calm line out of that.
pub const STEP_MS: Millis = 2_000;
/// Five minutes.
pub const STEPS: usize = 150;
/// A program's speed is its average over these last steps.
const RECENT: i64 = 2;

type Bytes = (u64, u64);

#[derive(Default)]
pub struct Speed {
    /// Step number, bytes sent and received by all programs.
    total: VecDeque<(i64, Bytes)>,
    /// Bytes per program in the last steps.
    programs: HashMap<(i64, i64), Bytes>,
}

fn add(to: &mut Bytes, sent: u64, received: u64) {
    to.0 += sent;
    to.1 += received;
}

impl Speed {
    pub fn add(&mut self, now: Millis, program: i64, sent: u64, received: u64) {
        let step = now / STEP_MS;
        match self.total.back_mut() {
            // The clock may be set back; then the newest step takes it all.
            Some((last, sum)) if *last >= step => add(sum, sent, received),
            _ => self.total.push_back((step, (sent, received))),
        }
        if self.total.len() > STEPS + 1 {
            self.total.pop_front();
        }
        self.programs.retain(|(_, s), _| (step - RECENT..=step).contains(s));
        add(self.programs.entry((program, step)).or_default(), sent, received);
    }

    /// Bytes per second for each finished step, oldest first.
    pub fn samples(&self, now: Millis) -> Vec<Bytes> {
        let end = now / STEP_MS;
        let mut all = vec![(0, 0); STEPS];
        for (step, (sent, received)) in &self.total {
            let age = end - 1 - step;
            if let Some(at) = usize::try_from(age).ok().and_then(|age| (STEPS - 1).checked_sub(age)) {
                all[at] = (sent * 1000 / STEP_MS as u64, received * 1000 / STEP_MS as u64);
            }
        }
        all
    }

    /// Bytes per second of each program that is busy, fastest first.
    pub fn programs(&self, now: Millis) -> Vec<(i64, Bytes)> {
        let end = now / STEP_MS;
        let mut sums: HashMap<i64, Bytes> = HashMap::new();
        for ((program, step), (sent, received)) in &self.programs {
            if (end - RECENT..end).contains(step) {
                add(sums.entry(*program).or_default(), *sent, *received);
            }
        }
        let time = (RECENT * STEP_MS) as u64;
        let mut all: Vec<(i64, Bytes)> = sums.into_iter().map(|(p, (s, r))| (p, (s * 1000 / time, r * 1000 / time))).collect();
        all.retain(|(_, (s, r))| s + r > 0);
        all.sort_by_key(|(p, (s, r))| (std::cmp::Reverse(s + r), *p));
        all
    }

    pub fn forget(&mut self, program: i64) {
        self.programs.retain(|(p, _), _| *p != program);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speed_is_an_average_and_old_steps_leave() {
        let mut s = Speed::default();
        let t = 1_000_000_000;
        s.add(t, 1, 100, 2000);
        s.add(t + 1000, 1, 100, 2000);
        s.add(t + 1000, 2, 0, 400);
        // The step that is still running is not shown yet.
        assert_eq!(s.samples(t + 1000)[STEPS - 1], (0, 0));
        let samples = s.samples(t + STEP_MS);
        assert_eq!((samples.len(), samples[STEPS - 1]), (STEPS, (100, 2200)));
        assert_eq!(s.programs(t + STEP_MS), [(1, (50, 1000)), (2, (0, 100))]);

        assert!(s.programs(t + 10 * STEP_MS).is_empty());
        assert_eq!(s.samples(t + 11 * STEP_MS)[STEPS - 11], (100, 2200));
        assert!(s.samples(t + 1000 * STEP_MS).iter().all(|b| *b == (0, 0)));
    }

    #[test]
    fn memory_stays_small_and_a_clock_set_back_does_no_harm() {
        let mut s = Speed::default();
        for i in 0..10_000 {
            s.add(i * STEP_MS, i % 7, 1, 1);
        }
        assert!(s.total.len() <= STEPS + 1 && s.programs.len() <= 3);
        s.add(5, 1, 8, 8);
        assert!(s.total.len() <= STEPS + 1);
        s.samples(5);
        s.programs(5);
    }
}
