//! RK8-E disk control (74) with four RK05 drives.
//!
//! An RK05 has 203 cylinders, 2 surfaces and 16 sectors of 256 words. Seeks and rotation
//! take their real time; the 256 words then reach memory in one go at the end of the sector.

use super::{Breaks, Device, IotCtx, UnitStatus};
use crate::cpu::Mem;
use crate::{Ticks, NEVER};
use alloc::{vec, vec::Vec};

const CYLS: usize = 203;
const SECTORS: Ticks = 16;
const BLOCK: usize = 256;
const WORDS: usize = CYLS * 2 * SECTORS as usize * BLOCK;
/// 1500 rpm
const REV: Ticks = 400_000;
const SECTOR_TIME: Ticks = REV / SECTORS;
const MS: Ticks = 10_000;

// Status register
const DONE: u16 = 0o4000;
const MOVING: u16 = 0o2000;
const NOT_READY: u16 = 0o200;
const BUSY: u16 = 0o100;
const LOCKED: u16 = 0o20;
const DRIVE_ERR: u16 = 0o2;
const ERRORS: u16 = 0o177;

// Command register: function 7000, then these, field 70, drive 6, high cylinder bit 1
const INT_ENABLE: u16 = 0o400;
const DONE_ON_SEEK: u16 = 0o200;
const HALF: u16 = 0o100;

const WRITE_LOCK: u16 = 2;
const SEEK: u16 = 3;

/// SIMH disk image (16-bit little-endian words) to words, padded with zeros.
pub(super) fn words(image: &[u8], len: usize) -> Vec<u16> {
    let mut v = vec![0; len];
    for (w, b) in v.iter_mut().zip(image.chunks_exact(2)) {
        *w = u16::from_le_bytes([b[0], b[1]]) & 0o7777;
    }
    v
}

pub(super) fn image(words: &[u16]) -> Vec<u8> {
    words.iter().flat_map(|w| w.to_le_bytes()).collect()
}

/// First time from `t` on at which a disk turning once in `rev` is at `pos`.
pub(super) fn when_at(t: Ticks, pos: Ticks, rev: Ticks) -> Ticks {
    t + (pos + rev - t % rev) % rev
}

/// 10 ms to the next cylinder, 50 ms over a third of the disk, 85 ms over all of it.
fn seek_time(from: usize, to: usize) -> Ticks {
    match from.abs_diff(to) as Ticks {
        0 => 0,
        d @ 1..=67 => 10 * MS + 40 * MS * (d - 1) / 66,
        d => 50 * MS + 35 * MS * (d - 67) / 135,
    }
}

struct Drive {
    data: Option<Vec<u16>>,
    lock: bool,
    dirty: bool,
    cyl: usize,
    /// End of the head motion, `NEVER` = heads at rest
    arrive: Ticks,
}

impl Default for Drive {
    fn default() -> Self {
        Drive { data: None, lock: false, dirty: false, cyl: 0, arrive: NEVER }
    }
}

pub struct Rk8e {
    breaks: Breaks,
    drives: [Drive; 4],
    sta: u16,
    cmd: u16,
    da: u16,
    ma: u16,
    /// End of the present transfer, `NEVER` = control not busy
    finish: Ticks,
}

impl Default for Rk8e {
    fn default() -> Self {
        Rk8e { breaks: Breaks::default(), drives: Default::default(), sta: 0, cmd: 0, da: 0, ma: 0, finish: NEVER }
    }
}

/// Start address and (address, word) list of the usual bootstrap.
pub fn bootstrap(unit: usize) -> Result<(u16, Vec<(u16, u16)>), &'static str> {
    if unit > 3 {
        return Err("no such RK05 drive");
    }
    // CAF; DLCA; TAD unit; DLDC; DLAG; TAD unit; JMP .; unit
    let code = [0o6007, 0o6744, 0o1032, 0o6746, 0o6743, 0o1032, 0o5031, (unit as u16) << 1];
    Ok((0o23, (0o23..).zip(code).collect()))
}

impl Rk8e {
    pub fn attach(&mut self, unit: usize, image: Vec<u8>, write_lock: bool) -> Result<(), &'static str> {
        let d = self.drives.get_mut(unit).ok_or("no such RK05 drive")?;
        if image.len() > WORDS * 2 {
            return Err("image is larger than an RK05");
        }
        *d = Drive { data: Some(words(&image, WORDS)), lock: write_lock, ..Drive::default() };
        Ok(())
    }

    pub fn image(&self, unit: usize) -> Option<Vec<u8>> {
        self.drives.get(unit)?.data.as_deref().map(image)
    }

    pub fn detach(&mut self, unit: usize) {
        if let Some(d) = self.drives.get_mut(unit) {
            *d = Drive::default();
        }
    }

    pub fn status(&self, unit: usize, _now: Ticks) -> UnitStatus {
        let Some(d) = self.drives.get(unit) else { return UnitStatus::default() };
        UnitStatus {
            loaded: d.data.is_some(),
            write_locked: d.lock,
            dirty: d.dirty,
            active: d.arrive != NEVER || self.busy() && self.unit() == unit,
            motion: 0,
            pos: d.cyl as u32,
            len: CYLS as u32,
        }
    }

    fn busy(&self) -> bool {
        self.finish != NEVER
    }

    fn unit(&self) -> usize {
        (self.cmd >> 1 & 3) as usize
    }

    /// Start a function. Read all and write all differ from read and write only in the
    /// header check, which never fails here.
    fn go(&mut self, func: u16, cyl: usize, now: Ticks) {
        let d = &mut self.drives[(self.cmd >> 1 & 3) as usize];
        self.sta |= if d.data.is_none() {
            DONE | NOT_READY | DRIVE_ERR
        } else if d.arrive != NEVER || cyl >= CYLS || func > 5 {
            DONE | DRIVE_ERR
        } else if func >= 4 && d.lock {
            DONE | LOCKED
        } else if func == WRITE_LOCK {
            d.lock = true;
            DONE
        } else {
            let there = now + seek_time(d.cyl, cyl);
            d.cyl = cyl;
            if func == SEEK {
                // done at once, so that other drives can be used meanwhile
                d.arrive = there.max(now + 100);
                DONE
            } else {
                if there > now {
                    d.arrive = there;
                }
                let sector = (self.da & 0o17) as Ticks;
                self.finish = when_at(there, sector * SECTOR_TIME, REV) + SECTOR_TIME;
                0
            }
        };
    }

    fn transfer(&mut self, mem: &mut Mem) {
        self.finish = NEVER;
        self.sta |= DONE;
        let len = if self.cmd & HALF != 0 { BLOCK / 2 } else { BLOCK };
        let d = &mut self.drives[(self.cmd >> 1 & 3) as usize];
        let Some(data) = d.data.as_mut() else {
            self.sta |= NOT_READY | DRIVE_ERR; // taken out meanwhile
            return;
        };
        let at = (((self.cmd as usize & 1) << 12) | self.da as usize) * BLOCK;
        let block = &mut data[at..at + BLOCK];
        let field = (self.cmd as usize & 0o70) << 9;
        let addr = |i: usize| field | (self.ma as usize + i) & 0o7777;
        if self.cmd >> 9 >= 4 {
            for (i, w) in block.iter_mut().enumerate() {
                *w = if i < len { mem[addr(i)] } else { 0 };
            }
            d.dirty = true;
        } else {
            for (i, w) in block[..len].iter().enumerate() {
                mem[addr(i)] = *w;
            }
        }
        self.breaks = Breaks { words: len as u16, word_count: None, addr: addr(len - 1) as u16 };
        self.ma = (self.ma + len as u16) & 0o7777;
    }
}

impl Device for Rk8e {
    fn iot(&mut self, _dev: u8, f: u8, c: &mut IotCtx) {
        let ac = c.ac;
        match f {
            0 => return,
            1 => {
                // DSKP
                c.skip = self.sta & (DONE | ERRORS) != 0;
                return;
            }
            5 => {
                // DRST
                let d = &self.drives[self.unit()];
                self.sta &= !(MOVING | NOT_READY);
                if d.data.is_none() {
                    self.sta |= NOT_READY;
                }
                if d.arrive != NEVER {
                    self.sta |= MOVING;
                }
                c.ac = self.sta;
                return;
            }
            2 => {
                // DCLR
                self.sta = 0;
                match ac & 3 {
                    1 => self.clear(c.now),
                    3 => {}
                    _ if self.busy() => self.sta = BUSY,
                    2 => self.go(SEEK, 0, c.now), // recalibrate
                    _ => {}
                }
            }
            7 => {} // DMAN: maintenance
            _ if self.busy() => self.sta |= BUSY,
            3 => {
                // DLAG
                self.da = ac;
                self.go(self.cmd >> 9, ((self.cmd & 1) << 7 | ac >> 5) as usize, c.now);
            }
            4 => self.ma = ac, // DLCA
            _ => {
                // DLDC
                self.cmd = ac;
                self.sta = 0;
            }
        }
        c.ac = 0;
    }

    fn tick(&mut self, now: Ticks, mem: &mut Mem) {
        let (unit, busy) = (self.unit(), self.busy());
        for (i, d) in self.drives.iter_mut().enumerate() {
            if d.arrive <= now {
                d.arrive = NEVER;
                if i == unit && !busy && self.cmd & DONE_ON_SEEK != 0 {
                    self.sta |= DONE;
                }
            }
        }
        if self.finish <= now {
            self.transfer(mem);
        }
    }

    fn take_breaks(&mut self) -> Breaks {
        core::mem::take(&mut self.breaks)
    }

    fn next(&self) -> Ticks {
        self.drives.iter().fold(self.finish, |t, d| t.min(d.arrive))
    }

    fn irq(&self) -> bool {
        self.cmd & INT_ENABLE != 0 && self.sta & (DONE | ERRORS) != 0
    }

    /// The registers are cleared; moving heads arrive all the same.
    fn clear(&mut self, _now: Ticks) {
        self.sta = 0;
        self.cmd = 0;
        self.da = 0;
        self.ma = 0;
        self.finish = NEVER;
    }
}
