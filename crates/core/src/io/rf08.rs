//! RF08 fixed-head disk control (60-64) with one to four RS08 disks.
//!
//! An RS08 has 128 tracks of 2048 words, one head per track. The disk address is a plain
//! word number of 20 bits. Data move by three-cycle data break, one word at a time, with
//! word count and current address in 7750 and 7751 of field 0.

use super::rk8e::{image, when_at, words};
use super::{Breaks, Device, IotCtx, UnitStatus};
use crate::cpu::Mem;
use crate::{Ticks, NEVER};
use alloc::vec::Vec;

const TRACK: u32 = 2048;
const PLATTER: usize = 128 * TRACK as usize;
/// 16.2 us per word
const WORD: Ticks = 162;
const REV: Ticks = WORD * TRACK as Ticks;
const WORD_COUNT: usize = 0o7750;
const ADDRESS: usize = 0o7751;

// Status register; 0o70 = memory field
const PHOTOCELL: u16 = 0o4000;
const LOCKED: u16 = 0o1000;
const ERROR_IE: u16 = 0o400;
const PHOTOCELL_IE: u16 = 0o200;
const DONE_IE: u16 = 0o100;
const NO_DISK: u16 = 0o2;
const ERRORS: u16 = 0o1007;

pub struct Rf08 {
    breaks: Breaks,
    data: Option<Vec<u16>>,
    lock: bool,
    dirty: bool,
    sta: u16,
    da: u32,
    done: bool,
    write: bool,
    /// Next word, next photocell interrupt
    word: Ticks,
    cell: Ticks,
}

impl Default for Rf08 {
    fn default() -> Self {
        Rf08 { breaks: Breaks::default(), data: None, lock: false, dirty: false, sta: 0, da: 0, done: false, write: false, word: NEVER, cell: NEVER }
    }
}

/// Start address and (address, word) list of the usual bootstrap (OS/8 and others).
pub fn bootstrap(unit: usize) -> Result<(u16, Vec<(u16, u16)>), &'static str> {
    if unit != 0 {
        return Err("only disk 0 can be booted");
    }
    // CLA CLL; DMAR; DFSC; JMP .-1; JMP I .-2: the first two are also count and address
    Ok((0o7750, (0o7750..).zip([0o7600, 0o6603, 0o6622, 0o5352, 0o5752]).collect()))
}

impl Rf08 {
    /// The image has all disks one after the other; its length tells how many there are.
    pub fn attach(&mut self, unit: usize, image: Vec<u8>, write_lock: bool) -> Result<(), &'static str> {
        if unit != 0 {
            return Err("the RF08 has one image for all disks");
        }
        let disks = (image.len() / 2).div_ceil(PLATTER).max(1);
        if disks > 4 {
            return Err("image is larger than four RS08");
        }
        self.data = Some(words(&image, disks * PLATTER));
        self.lock = write_lock;
        self.dirty = false;
        Ok(())
    }

    pub fn image(&self, unit: usize) -> Option<Vec<u8>> {
        self.data.as_deref().filter(|_| unit == 0).map(image)
    }

    pub fn detach(&mut self, unit: usize) {
        if unit == 0 {
            self.data = None;
            self.dirty = false;
        }
    }

    pub fn status(&self, unit: usize, _now: Ticks) -> UnitStatus {
        if unit != 0 {
            return UnitStatus::default();
        }
        UnitStatus {
            loaded: self.data.is_some(),
            write_locked: self.lock,
            dirty: self.dirty,
            active: self.word != NEVER,
            motion: 0,
            pos: self.da / TRACK,
            len: self.size() / TRACK,
        }
    }

    fn size(&self) -> u32 {
        self.data.as_ref().map_or(0, |d| d.len() as u32)
    }

    /// One data break. Returns true if another word follows.
    fn transfer(&mut self, mem: &mut Mem) -> bool {
        let da = self.da as usize;
        let Some(w) = self.data.as_mut().and_then(|d| d.get_mut(da)) else {
            self.sta |= NO_DISK;
            return false;
        };
        mem[WORD_COUNT] = (mem[WORD_COUNT] + 1) & 0o7777;
        mem[ADDRESS] = (mem[ADDRESS] + 1) & 0o7777;
        let more = mem[WORD_COUNT] != 0;
        let a = (self.sta as usize & 0o70) << 9 | mem[ADDRESS] as usize;
        self.breaks = Breaks { words: self.breaks.words + 1, word_count: Some(WORD_COUNT as u16), addr: a as u16 };
        if !self.write {
            mem[a] = *w;
        } else if self.lock {
            self.sta |= LOCKED;
            return false;
        } else {
            *w = mem[a];
            self.dirty = true;
        }
        self.da = (self.da + 1) & 0o3777777;
        more
    }
}

impl Device for Rf08 {
    fn iot(&mut self, dev: u8, f: u8, c: &mut IotCtx) {
        let pos = (c.now % REV / WORD) as u32;
        self.sta = self.sta & !PHOTOCELL | if pos < 6 { PHOTOCELL } else { 0 };
        match dev & 7 {
            0 => {
                if f & 1 != 0 {
                    // DCMA
                    self.da &= !0o7777;
                    self.done = false;
                    self.sta &= !ERRORS;
                    self.word = NEVER;
                }
                if f & 6 != 0 {
                    // DMAR 2, DMAW 4
                    self.da |= c.ac as u32;
                    self.write = f & 4 != 0;
                    self.word = when_at(c.now, (self.da % TRACK) as Ticks * WORD, REV);
                    c.ac = 0;
                }
            }
            1 => match f {
                1 => {
                    // DCIM
                    self.sta &= 0o7007;
                    self.cell = NEVER;
                }
                2 => {
                    // DSAC
                    c.skip = self.da % TRACK == pos;
                    c.ac = 0;
                }
                5 => {
                    // DIML
                    self.sta = self.sta & 0o7007 | c.ac & 0o770;
                    self.cell = if self.sta & PHOTOCELL_IE != 0 { when_at(c.now + 1, 0, REV) } else { NEVER };
                    c.ac = 0;
                }
                6 => c.ac = self.sta, // DIMA
                _ => {}
            },
            2 => {
                // DFSE 1, DFSC 2, DMAC 6
                c.skip = f & 1 != 0 && self.sta & ERRORS != 0 || f & 6 == 2 && self.done;
                if f & 6 == 6 {
                    c.ac = 0;
                }
                if f & 4 != 0 {
                    c.ac |= self.da as u16 & 0o7777;
                }
            }
            4 => {
                match f {
                    1 => self.da &= 0o7777, // DCXA
                    2 | 3 => {
                        // DXAL
                        if f == 3 {
                            self.da &= 0o7777;
                        }
                        self.da |= (c.ac as u32 & 0o377) << 12;
                        c.ac = 0;
                    }
                    4 | 5 => {
                        // DXAC
                        let high = (self.da >> 12) as u16;
                        c.ac = if f == 5 { high } else { c.ac | high };
                    }
                    _ => {}
                }
                self.sta &= !NO_DISK;
                if self.da >= self.size() {
                    self.sta |= NO_DISK;
                }
            }
            _ => {}
        }
    }

    fn tick(&mut self, now: Ticks, mem: &mut Mem) {
        if self.cell <= now {
            self.sta |= PHOTOCELL;
            self.cell += REV;
        }
        if self.word <= now {
            if self.transfer(mem) {
                self.word += WORD;
            } else {
                self.word = NEVER;
                self.done = true;
            }
        }
    }

    fn take_breaks(&mut self) -> Breaks {
        core::mem::take(&mut self.breaks)
    }

    fn next(&self) -> Ticks {
        self.word.min(self.cell)
    }

    fn irq(&self) -> bool {
        self.done && self.sta & DONE_IE != 0
            || self.sta & ERRORS != 0 && self.sta & ERROR_IE != 0
            || self.sta & PHOTOCELL != 0 && self.sta & PHOTOCELL_IE != 0
    }

    fn clear(&mut self, _now: Ticks) {
        self.sta = 0;
        self.da = 0;
        self.done = true;
        self.word = NEVER;
        self.cell = NEVER;
    }
}
