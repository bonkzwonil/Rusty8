//! RX8-E floppy control (75) with two RX01 drives.
//!
//! A diskette has 77 tracks of 26 sectors (numbered from 1) of 128 bytes. The control keeps
//! one sector in its buffer; the program fills or empties it word by word. In 12-bit mode
//! 64 words are packed into the first 96 bytes.

use super::rk8e::when_at;
use super::{Device, IotCtx, UnitStatus};
use crate::cpu::Mem;
use crate::{Ticks, NEVER};
use alloc::{vec, vec::Vec};

const TRACKS: usize = 77;
const SECTORS: usize = 26;
const BYTES: usize = 128;
const SIZE: usize = TRACKS * SECTORS * BYTES;
/// 360 rpm
const SECTOR_TIME: Ticks = 64_102;
const REV: Ticks = SECTOR_TIME * SECTORS as Ticks;
/// Head step and settling
const STEP: Ticks = 100_000;
const SETTLE: Ticks = 200_000;
/// One word between program and control
const WORD: Ticks = 180;

// Command register
const DRIVE1: u16 = 0o20;
const BYTE_MODE: u16 = 0o100;

// Error and status register
const INIT_DONE: u16 = 0o4;
const DELETED: u16 = 0o100;
const READY: u16 = 0o200;

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum State {
    #[default]
    Idle,
    Init,
    Fill,
    Empty,
    /// Waiting for sector and track number
    Sector,
    Track,
    Disk,
    /// Read status, read error register, no operation
    Report,
}

#[derive(Default)]
struct Drive {
    data: Option<Vec<u8>>,
    /// Sectors with a deleted data mark. The image has no place for them.
    deleted: Vec<bool>,
    lock: bool,
    dirty: bool,
    track: usize,
}

pub struct Rx8e {
    drives: [Drive; 2],
    state: State,
    /// End of the present step
    wake: Ticks,
    cmd: u16,
    db: u16,
    es: u16,
    code: u16,
    tr: bool,
    err: bool,
    done: bool,
    ie: bool,
    buf: [u8; BYTES],
    ptr: usize,
    sector: usize,
    track: usize,
}

impl Default for Rx8e {
    fn default() -> Self {
        Rx8e {
            drives: Default::default(),
            state: State::Idle,
            wake: NEVER,
            cmd: 0,
            db: 0,
            es: 0,
            code: 0,
            tr: false,
            err: false,
            done: false,
            ie: false,
            buf: [0; BYTES],
            ptr: 0,
            sector: 0,
            track: 0,
        }
    }
}

/// Start address and (address, word) list of the usual bootstrap.
pub fn bootstrap(unit: usize) -> Result<(u16, Vec<(u16, u16)>), &'static str> {
    if unit > 1 {
        return Err("no such RX01 drive");
    }
    // Reads track 1 sector 1 to location 2 on, over itself
    let code = [
        0o6755, 0o5022, 0o7126, 0o1060, 0o6751, 0o7201, 0o4053, 0o4053, // 22
        0o7104, 0o6755, 0o5054, 0o6754, 0o7450, 0o7610, 0o5046, 0o7402, // 32
        0o7402, 0o7402, 0o7402, 0o7402, 0o6751, 0o4053, 0o3002, 0o2050, // 42
        0o5047, 0o0000, 0o6753, 0o5033, 0o6752, 0o5453, // 52
        if unit == 0 { 0o7004 } else { 0o7024 }, 0o6030, // 60
    ];
    Ok((0o22, (0o22..).zip(code).collect()))
}

impl Rx8e {
    pub fn attach(&mut self, unit: usize, mut image: Vec<u8>, write_lock: bool) -> Result<(), &'static str> {
        let d = self.drives.get_mut(unit).ok_or("no such RX01 drive")?;
        if image.len() > SIZE {
            return Err("image is larger than an RX01 diskette");
        }
        image.resize(SIZE, 0);
        *d = Drive {
            data: Some(image),
            deleted: vec![false; TRACKS * SECTORS],
            lock: write_lock,
            dirty: false,
            track: d.track,
        };
        Ok(())
    }

    pub fn image(&self, unit: usize) -> Option<Vec<u8>> {
        self.drives.get(unit)?.data.clone()
    }

    pub fn detach(&mut self, unit: usize) {
        if let Some(d) = self.drives.get_mut(unit) {
            *d = Drive { track: d.track, ..Drive::default() };
        }
    }

    pub fn status(&self, unit: usize, _now: Ticks) -> UnitStatus {
        let Some(d) = self.drives.get(unit) else { return UnitStatus::default() };
        UnitStatus {
            loaded: d.data.is_some(),
            write_locked: d.lock,
            dirty: d.dirty,
            active: self.state == State::Init || self.state == State::Disk && self.unit() == unit,
            motion: 0,
            pos: d.track as u32,
            len: TRACKS as u32,
        }
    }

    fn unit(&self) -> usize {
        (self.cmd & DRIVE1 != 0) as usize
    }

    fn func(&self) -> u16 {
        self.cmd >> 1 & 7
    }

    /// Position in the buffer after which a sector is complete.
    fn count(&self) -> usize {
        if self.cmd & BYTE_MODE != 0 { BYTES } else { BYTES / 2 }
    }

    fn command(&mut self, now: Ticks) {
        self.done = false;
        self.tr = false;
        self.err = false;
        self.ptr = 0;
        let f = self.func();
        if matches!(f, 0..=3 | 6) {
            self.es &= INIT_DONE;
        }
        match f {
            0 => {
                self.state = State::Fill;
                self.tr = true;
            }
            1 => {
                self.state = State::Empty;
                self.wake = now + WORD;
            }
            2 | 3 | 6 => {
                self.state = State::Sector;
                self.tr = true;
            }
            _ => {
                self.state = State::Report;
                // the drive is watched for one and a half turns to see if it is ready
                self.wake = now + if f == 5 { REV * 3 / 2 } else { 1000 };
            }
        }
    }

    /// End of a command: `code` = error register, 0 = no error.
    fn finish(&mut self, code: u16) {
        self.state = State::Idle;
        self.done = true;
        self.es &= !READY;
        if self.drives[self.unit()].data.is_some() {
            self.es |= READY;
        }
        self.err = code != 0;
        self.code = code;
        self.db = self.es;
    }

    fn put(&mut self) {
        let w = self.db;
        if self.cmd & BYTE_MODE != 0 {
            self.buf[self.ptr] = w as u8;
        } else {
            let p = self.ptr * 3 / 2;
            if self.ptr & 1 == 0 {
                self.buf[p] = (w >> 4) as u8;
                self.buf[p + 1] = (w << 4) as u8;
            } else {
                self.buf[p] |= (w >> 8 & 0o17) as u8;
                self.buf[p + 1] = w as u8;
            }
        }
        self.ptr += 1;
        if self.ptr < self.count() {
            self.tr = true;
        } else {
            if self.cmd & BYTE_MODE == 0 {
                self.buf[BYTES * 3 / 4..].fill(0);
            }
            self.finish(0);
        }
    }

    fn get(&mut self) {
        if self.ptr == self.count() {
            return self.finish(0);
        }
        self.db = if self.cmd & BYTE_MODE != 0 {
            self.buf[self.ptr] as u16
        } else {
            let p = self.ptr * 3 / 2;
            let (a, b) = (self.buf[p] as u16, self.buf[p + 1] as u16);
            if self.ptr & 1 == 0 { a << 4 | b >> 4 } else { (a & 0o17) << 8 | b }
        };
        self.ptr += 1;
        self.tr = true;
    }

    /// Time at which the sector will have passed the head.
    fn access(&self, unit: usize, track: usize, sector: usize, now: Ticks) -> Ticks {
        let steps = self.drives[unit].track.abs_diff(track.min(TRACKS - 1)) as Ticks;
        let there = if steps == 0 { now } else { now + steps * STEP + SETTLE };
        if (1..=SECTORS).contains(&sector) {
            when_at(there, (sector - 1) as Ticks * SECTOR_TIME, REV) + SECTOR_TIME
        } else {
            there + 2 * REV // looked for in vain
        }
    }

    fn disk(&mut self) {
        let (func, unit) = (self.func(), self.unit());
        let d = &mut self.drives[unit];
        let Some(data) = d.data.as_mut() else { return self.finish(0o110) };
        if self.track >= TRACKS {
            return self.finish(0o40);
        }
        d.track = self.track;
        if !(1..=SECTORS).contains(&self.sector) {
            return self.finish(0o70);
        }
        let n = self.track * SECTORS + self.sector - 1;
        let sector = &mut data[n * BYTES..][..BYTES];
        if func == 3 {
            self.buf.copy_from_slice(sector);
        } else {
            if d.lock {
                return self.finish(0o100);
            }
            sector.copy_from_slice(&self.buf);
            d.deleted[n] = func == 6;
            d.dirty = true;
        }
        if d.deleted[n] {
            self.es |= DELETED;
        }
        self.finish(0);
    }
}

impl Device for Rx8e {
    fn iot(&mut self, _dev: u8, f: u8, c: &mut IotCtx) {
        match f {
            1 => {
                // LCD, ignored while busy
                if self.state == State::Idle {
                    self.cmd = c.ac;
                    self.db = c.ac;
                    c.ac = 0;
                    self.command(c.now);
                }
            }
            2 => match self.state {
                // XDR
                State::Fill | State::Sector | State::Track => {
                    self.db = c.ac;
                    self.wake = c.now + WORD;
                }
                _ => {
                    if self.state == State::Empty {
                        self.wake = c.now + WORD;
                    }
                    c.ac = if self.cmd & BYTE_MODE != 0 { c.ac | self.db & 0o377 } else { self.db };
                }
            },
            3 => c.skip = core::mem::take(&mut self.tr),   // STR
            4 => c.skip = core::mem::take(&mut self.err),  // SER
            5 => c.skip = core::mem::take(&mut self.done), // SDN
            6 => self.ie = c.ac & 1 != 0,                  // INTR
            7 => self.clear(c.now),                        // INIT
            _ => {}
        }
    }

    fn tick(&mut self, now: Ticks, _mem: &mut Mem) {
        self.wake = NEVER;
        match self.state {
            State::Idle => {}
            State::Fill => self.put(),
            State::Empty => self.get(),
            State::Sector => {
                self.sector = self.db as usize & 0o177;
                self.state = State::Track;
                self.tr = true;
            }
            State::Track => {
                self.track = self.db as usize & 0o377;
                self.state = State::Disk;
                self.wake = self.access(self.unit(), self.track, self.sector, now);
            }
            State::Disk => self.disk(),
            State::Report => {
                if self.func() == 7 {
                    let code = self.code;
                    self.finish(0);
                    self.code = code;
                    self.db = code;
                } else {
                    self.finish(0);
                }
            }
            State::Init => {
                // both heads go home, then drive 0 reads track 1, sector 1
                self.drives[0].track = 1;
                self.drives[1].track = 0;
                self.es = INIT_DONE;
                match &self.drives[0].data {
                    Some(d) => {
                        self.buf.copy_from_slice(&d[SECTORS * BYTES..][..BYTES]);
                        self.finish(0);
                    }
                    None => self.finish(0o10),
                }
                if self.code == 0 && self.drives[1].data.is_none() {
                    self.code = 0o20; // drive 1 not ready, not flagged as an error
                }
            }
        }
    }

    fn next(&self) -> Ticks {
        self.wake
    }

    fn irq(&self) -> bool {
        self.ie && self.done
    }

    /// INIT and CAF start the control's own initialization.
    fn clear(&mut self, now: Ticks) {
        *self = Rx8e { drives: core::mem::take(&mut self.drives), ..Rx8e::default() };
        if self.drives.iter().any(|d| d.data.is_some()) {
            self.state = State::Init;
            self.wake = self.access(0, 1, 1, now).max(now + self.drives[1].track as Ticks * STEP);
        } else {
            self.es = INIT_DONE;
            self.finish(0o10);
        }
    }
}
