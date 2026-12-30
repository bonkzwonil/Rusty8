//! Emulated time against host time.

use rusty8_core::{Machine, Ticks, TICKS_PER_SEC};
use std::time::{Duration, Instant};

/// Keeps a machine at its speed. The caller sleeps between the slices, so it can wait
/// for input at the same time.
pub struct Pacer {
    speed: f64,
    /// Length of a slice; also the longest delay of input and output
    pub slice: Duration,
    /// Emulated time `base` belongs to host time `origin`
    origin: Instant,
    base: Ticks,
    fresh: bool,
    /// Last call
    last: Instant,
}

impl Pacer {
    pub fn new(speed: f64) -> Self {
        Pacer { speed, slice: Duration::from_millis(10), origin: Instant::now(), base: 0, fresh: true, last: Instant::now() }
    }

    pub fn speed(&self) -> f64 {
        self.speed
    }

    pub fn set_speed(&mut self, speed: f64) {
        self.speed = speed;
        self.fresh = true;
    }

    /// Run up to the present moment and return how long to sleep before the next call
    /// (zero at unlimited speed). Time lost by a slow or suspended host is not made up
    /// for beyond 100 ms. `lamps`: keep exact lamp times (slower).
    pub fn run(&mut self, m: &mut Machine, lamps: bool) -> Duration {
        self.run_with(m, &mut |m, end| if lamps { m.run_until_lamps(end) } else { m.run_until(end) })
    }

    /// The same with an own way to run the machine to a given time, for breakpoints.
    pub fn run_with(&mut self, m: &mut Machine, go: &mut dyn FnMut(&mut Machine, Ticks)) -> Duration {
        let passed = std::mem::replace(&mut self.last, Instant::now()).elapsed();
        if !m.running {
            // time goes on for the devices of a halted machine: a tape runs out
            self.fresh = true;
            let passed = passed.min(Duration::from_millis(500)).as_secs_f64() * if self.speed.is_finite() { self.speed } else { 1.0 };
            m.run_until_lamps(m.now + (passed * TICKS_PER_SEC as f64) as Ticks);
            return self.slice;
        }
        let t = Instant::now();
        if self.speed.is_infinite() {
            while m.running && t.elapsed() < self.slice {
                go(m, m.now + TICKS_PER_SEC / 1000);
            }
            self.fresh = true;
            return Duration::ZERO;
        }
        let due = |s: &Self| s.base + ((t - s.origin).as_secs_f64() * s.speed * TICKS_PER_SEC as f64) as Ticks;
        let limit = (0.1 * self.speed * TICKS_PER_SEC as f64) as Ticks;
        if self.fresh || due(self) > m.now + limit {
            // start anew, with one slice to run now
            self.fresh = false;
            self.origin = t.checked_sub(self.slice).unwrap_or(t);
            self.base = m.now;
        }
        let end = due(self);
        // in parts, so that a speed the host cannot reach does not block the caller
        while m.running && m.now < end && t.elapsed() < self.slice * 4 {
            go(m, end.min(m.now + TICKS_PER_SEC / 100));
        }
        self.slice.saturating_sub(t.elapsed())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusty8_core::Model;

    #[test]
    fn keeps_time() {
        let mut m = Machine::new(Model::E);
        m.write(0o200, 0o5200); // JMP .
        m.reset(0o200);
        let mut p = Pacer::new(2.0);
        p.run(&mut m, false);
        assert_eq!(m.icount, 0); // halted
        m.now = 0;
        m.running = true;
        let t = Instant::now();
        while t.elapsed() < Duration::from_millis(200) {
            let w = p.run(&mut m, false);
            std::thread::sleep(w);
        }
        let x = m.now as f64 / TICKS_PER_SEC as f64 / t.elapsed().as_secs_f64();
        assert!((1.0..2.4).contains(&x), "{x}");
        p.set_speed(f64::INFINITY);
        assert_eq!(p.run(&mut m, true), Duration::ZERO);
    }
}
