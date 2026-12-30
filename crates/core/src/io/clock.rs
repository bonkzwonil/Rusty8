//! DK8-E real time clock (13), line frequency. Also answers the PDP-8/A codes.

use super::{Device, IotCtx};
use crate::cpu::Mem;
use crate::{Ticks, TICKS_PER_SEC};

pub struct Clock {
    /// Ticks per second
    pub hz: u32,
    flag: bool,
    ie: bool,
    next: Ticks,
}

impl Default for Clock {
    fn default() -> Self {
        Clock { hz: 60, flag: false, ie: false, next: TICKS_PER_SEC / 60 }
    }
}

impl Device for Clock {
    fn iot(&mut self, _dev: u8, f: u8, c: &mut IotCtx) {
        match f {
            1 => self.ie = true,            // CLEI
            2 => self.ie = false,           // CLDI
            3 => {
                c.skip = self.flag;         // CLSC
                self.flag = false;
            }
            5 => self.ie = c.ac & 1 != 0,   // CLLE
            6 => self.flag = false,         // CLCL
            7 => c.skip = self.flag,        // CLSK
            _ => {}
        }
    }

    /// The clock never stops; after a halt it continues in step.
    fn tick(&mut self, now: Ticks, _mem: &mut Mem) {
        let period = TICKS_PER_SEC / self.hz.max(1) as Ticks;
        self.next += ((now - self.next) / period + 1) * period;
        self.flag = true;
    }

    fn next(&self) -> Ticks {
        self.next
    }

    fn irq(&self) -> bool {
        self.ie && self.flag
    }

    fn clear(&mut self, _now: Ticks) {
        self.flag = false;
        self.ie = false;
    }
}
