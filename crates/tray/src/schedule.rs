// SPDX-License-Identifier: GPL-3.0-or-later
//! When to update. Only arithmetic on the time of day, so an update that became due while the
//! computer slept is due right after it wakes up.

const HOUR: u64 = 3600;

/// An hourly update is skipped if the last one is more recent than this.
const DISTANCE: u64 = 600;

/// The waiting times after the first few failures in a row. After that, it is an hour.
const RETRIES: [u64; 4] = [5 * 60, 10 * 60, 20 * 60, 40 * 60];

pub struct Schedule {
    offset: u64,
    next: u64,
    failures: usize,
    /// How often in a row the file was in use.
    busy: u32,
}

impl Schedule {
    /// `offset` is how many seconds after the full hour updates happen. Updates are due at once.
    pub fn new(offset: u64) -> Self {
        Schedule { offset: offset % HOUR, next: 0, failures: 0, busy: 0 }
    }

    /// Nothing is ever planned two hours ahead, unless the clock was set back since.
    pub fn is_due(&self, now: u64) -> bool {
        now >= self.next || self.next - now > 2 * HOUR
    }

    /// Makes an update due at once.
    pub fn hurry(&mut self) {
        self.next = 0;
    }

    pub fn succeeded(&mut self, now: u64) {
        self.failures = 0;
        self.busy = 0;
        let earliest = now + DISTANCE;
        self.next = earliest + (self.offset + HOUR - earliest % HOUR) % HOUR;
    }

    pub fn failed(&mut self, now: u64) {
        self.next = now + RETRIES.get(self.failures).unwrap_or(&HOUR);
        self.failures += 1;
    }

    /// The file was in use. That rarely lasts, so this doesn't count as a failure. Returns false
    /// when it has lasted too long for that.
    pub fn was_busy(&mut self, now: u64) -> bool {
        self.next = now + 60;
        self.busy += 1;
        self.busy <= 5
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: u64 = 1_797_336_000; // a full hour

    /// The minutes after the start at which updates happen, looking once a minute.
    fn minutes(schedule: &mut Schedule, minutes: u64, outcome: impl Fn(&mut Schedule, u64)) -> Vec<u64> {
        let mut found = Vec::new();
        for minute in 0..minutes {
            let now = START + minute * 60;
            if schedule.is_due(now) {
                found.push(minute);
                outcome(schedule, now);
            }
        }
        found
    }

    #[test]
    fn updates_happen_at_start_and_then_hourly() {
        assert_eq!(minutes(&mut Schedule::new(25 * 60), 300, Schedule::succeeded), [0, 25, 85, 145, 205, 265]);
        // Not twice within a few minutes.
        assert_eq!(minutes(&mut Schedule::new(5 * 60), 200, Schedule::succeeded), [0, 65, 125, 185]);
        assert_eq!(minutes(&mut Schedule::new(0), 200, Schedule::succeeded), [0, 60, 120, 180]);
    }

    #[test]
    fn failures_are_retried_at_growing_distances_and_then_hourly() {
        let mut schedule = Schedule::new(25 * 60);
        assert_eq!(minutes(&mut schedule, 280, Schedule::failed), [0, 5, 15, 35, 75, 135, 195, 255]);
        let mut schedule = Schedule::new(25 * 60);
        schedule.failed(START);
        schedule.failed(START);
        schedule.succeeded(START);
        assert_eq!(minutes(&mut schedule, 60, Schedule::failed), [25, 30, 40], "a success starts over");
    }

    #[test]
    fn a_file_in_use_is_retried_every_minute_for_a_while() {
        let busy = |schedule: &mut Schedule, now| {
            if !schedule.was_busy(now) {
                schedule.failed(now);
            }
        };
        let mut schedule = Schedule::new(25 * 60);
        assert_eq!(minutes(&mut schedule, 60, busy), [0, 1, 2, 3, 4, 5, 10, 20, 40]);
        schedule.succeeded(START);
        assert!(schedule.was_busy(START), "a success starts over");
    }

    #[test]
    fn updates_can_be_asked_for() {
        let mut schedule = Schedule::new(0);
        schedule.succeeded(START);
        assert!(!schedule.is_due(START + 60));
        schedule.hurry();
        assert!(schedule.is_due(START + 60));
    }

    #[test]
    fn a_clock_that_is_set_back_does_not_stop_updates() {
        let mut schedule = Schedule::new(0);
        schedule.succeeded(START);
        assert!(schedule.is_due(START - 24 * HOUR));
        schedule.succeeded(START - 24 * HOUR);
        assert!(!schedule.is_due(START - 24 * HOUR + 60));
        assert!(schedule.is_due(START - 23 * HOUR));
    }
}
