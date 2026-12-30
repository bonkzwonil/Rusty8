//! PC8-E paper tape reader (01) and punch (02).
//!
//! The reader takes one step per request (RFC) and sets its flag when the character is
//! in the buffer. At the end of the tape, or without one, the request stays open and is
//! served as soon as a new tape is mounted.

use super::{Device, IotCtx, MediaKind, UnitStatus};
use crate::cpu::Mem;
use crate::{Ticks, NEVER, TICKS_PER_SEC};
use alloc::vec::Vec;

pub struct Paper {
    /// Characters per second; 300 and 50 are those of the PC8-E
    pub reader_cps: u32,
    pub punch_cps: u32,
    ie: bool,

    tape: Option<Vec<u8>>,
    pos: usize,
    rbuf: u8,
    rflag: bool,
    /// A character was requested
    fetch: bool,
    rdone: Ticks,

    punched: Option<Vec<u8>>,
    dirty: bool,
    pflag: bool,
    pbuf: u8,
    pdone: Ticks,
}

impl Default for Paper {
    fn default() -> Self {
        Paper {
            reader_cps: 300,
            punch_cps: 50,
            ie: true,
            tape: None,
            pos: 0,
            rbuf: 0,
            rflag: false,
            fetch: false,
            rdone: NEVER,
            punched: None,
            dirty: false,
            pflag: false,
            pbuf: 0,
            pdone: NEVER,
        }
    }
}

fn period(cps: u32) -> Ticks {
    TICKS_PER_SEC / cps.max(1) as Ticks
}

impl Paper {
    /// The punch continues on the tape given to it (empty = new tape).
    pub fn attach(&mut self, kind: MediaKind, image: Vec<u8>, now: Ticks) -> Result<(), &'static str> {
        if kind == MediaKind::Punch {
            self.punched = Some(image);
            self.dirty = false;
        } else {
            self.tape = Some(image);
            self.pos = 0;
            self.schedule(now);
        }
        Ok(())
    }

    pub fn image(&self, kind: MediaKind) -> Option<Vec<u8>> {
        if kind == MediaKind::Punch { self.punched.clone() } else { self.tape.clone() }
    }

    pub fn detach(&mut self, kind: MediaKind) {
        if kind == MediaKind::Punch {
            self.punched = None;
            self.dirty = false;
        } else {
            self.tape = None;
            self.pos = 0;
            self.rdone = NEVER;
        }
    }

    pub fn status(&self, kind: MediaKind) -> UnitStatus {
        let (tape, busy, pos) = if kind == MediaKind::Punch {
            let n = self.punched.as_ref().map_or(0, |t| t.len());
            (&self.punched, self.pdone != NEVER, n)
        } else {
            (&self.tape, self.rdone != NEVER, self.pos)
        };
        let len = tape.as_ref().map_or(0, |t| t.len()) as u32;
        UnitStatus {
            loaded: tape.is_some(),
            write_locked: kind == MediaKind::Reader,
            dirty: kind == MediaKind::Punch && self.dirty,
            active: busy,
            motion: busy as i8,
            pos: pos as u32,
            len,
        }
    }

    /// Start the step to the next character if one is wanted and there is one.
    fn schedule(&mut self, now: Ticks) {
        let more = self.tape.as_ref().is_some_and(|t| self.pos < t.len());
        self.rdone = if self.fetch && more { now + period(self.reader_cps) } else { NEVER };
    }
}

impl Device for Paper {
    fn iot(&mut self, dev: u8, f: u8, c: &mut IotCtx) {
        if dev == 1 {
            match f {
                0 => self.ie = true,                // RPE
                1 => c.skip = self.rflag,           // RSF
                2 | 4 | 6 => {
                    self.rflag = false;
                    if f & 2 != 0 {
                        c.ac |= self.rbuf as u16;   // RRB
                    }
                    if f & 4 != 0 {
                        self.fetch = true;          // RFC
                        self.schedule(c.now);
                    }
                }
                _ => {}
            }
        } else {
            match f {
                0 => self.ie = false,               // PCE
                1 => c.skip = self.pflag,           // PSF
                2 => self.pflag = false,            // PCF
                4 | 6 => {
                    if f == 6 {
                        self.pflag = false;         // PLS
                    }
                    self.pbuf = c.ac as u8;         // PPC
                    self.pdone = c.now + period(self.punch_cps);
                }
                _ => {}
            }
        }
    }

    fn tick(&mut self, now: Ticks, _mem: &mut Mem) {
        if self.rdone <= now {
            self.rdone = NEVER;
            if let Some(&b) = self.tape.as_ref().and_then(|t| t.get(self.pos)) {
                self.rbuf = b;
                self.pos += 1;
                self.fetch = false;
                self.rflag = true;
            }
        }
        if self.pdone <= now {
            self.pdone = NEVER;
            self.pflag = true;
            if let Some(t) = &mut self.punched {
                t.push(self.pbuf);
                self.dirty = true;
            }
        }
    }

    fn next(&self) -> Ticks {
        self.rdone.min(self.pdone)
    }

    fn irq(&self) -> bool {
        self.ie && (self.rflag || self.pflag)
    }

    fn clear(&mut self, _now: Ticks) {
        self.ie = true;
        self.rflag = false;
        self.rbuf = 0;
        self.fetch = false;
        self.rdone = NEVER;
        self.pflag = false;
        self.pdone = NEVER;
    }
}

/// The RIM loader for the high-speed reader, as printed on the front of many a PDP-8.
pub fn bootstrap(unit: usize) -> Result<(u16, Vec<(u16, u16)>), &'static str> {
    const RIM: [u16; 16] = [
        0o6014, 0o6011, 0o5357, 0o6016, 0o7106, 0o7006, 0o7510, 0o5374,
        0o7006, 0o6011, 0o5367, 0o6016, 0o7420, 0o3776, 0o3376, 0o5357,
    ];
    if unit != 0 {
        return Err("There is only one reader");
    }
    Ok((0o7756, (0o7756..).zip(RIM).collect()))
}
