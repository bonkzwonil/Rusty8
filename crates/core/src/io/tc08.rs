//! TC08 DECtape control (76, 77) with eight TU56 drives.
//!
//! Tape is measured in lines (one line = one 3-bit character across the tape), 30000 lines
//! per second at 97.5 inches per second. From the reverse to the forward end:
//!
//! ```text
//! end zone 49152 | buffer 1200 | 1474 blocks of 576 | buffer 1200 | end zone 49152
//! ```
//!
//! A block has 30 lines of header, 129 words of 4 lines, 30 lines of trailer. The image
//! holds the data words only; headers are made up when READ ALL asks for them.
//!
//! A drive is a body with constant acceleration: 150 ms to start, 100 ms to stop, 200 ms to
//! turn around. Its place is computed from the time, so an idle or running tape costs
//! nothing, and only the line where the selected function has to act is an event.

use super::{Breaks, Device, IotCtx, UnitStatus};
use crate::cpu::Mem;
use crate::{Ticks, NEVER};
use alloc::{vec, vec::Vec};

pub const BLOCKS: i64 = 1474;
pub const BLOCK_WORDS: usize = 129;
const WORDS: usize = BLOCKS as usize * BLOCK_WORDS;
/// Sizes in lines
const HDR: i64 = 30;
const DATA: i64 = BLOCK_WORDS as i64 * 4;
const BLOCK: i64 = HDR + DATA + HDR;
const REV_EZ: i64 = 8192 * 6;
const BASE: i64 = REV_EZ + 1200;
const FWD_EZ: i64 = BASE + BLOCKS * BLOCK + 1200;
/// Whole tape with end zones
pub const LINES: i64 = FWD_EZ + REV_EZ;
/// A fresh tape has a few turns on the empty reel
const THREADED: i64 = REV_EZ - 6000;

/// SIMH images of other machines: 578 blocks of 256 words in 2 or 4 bytes
const SIZE_16B: usize = 578 * 256 * 2;

/// Full speed is 3 millilines per 100 ns; speeds are counted in millionths of that
const FULL: i64 = 3_000_000;
const START: i64 = 2;
const BRAKE: i64 = 3;

/// `fast`: this long after each flag or command the tape runs normally, then so many times faster
const WINDOW: i64 = 20_000;
const BOOST: i64 = 20;

/// Motion since `t0`: speed goes from `v0` to `vt` in steps of `acc` per tick, then stays.
struct Drive {
    image: Option<Vec<u16>>,
    lock: bool,
    dirty: bool,
    /// Place in millilines
    p0: i64,
    v0: i64,
    vt: i64,
    acc: i64,
    t0: Ticks,
    fast: bool,
}

impl Default for Drive {
    fn default() -> Self {
        Drive { image: None, lock: false, dirty: false, p0: THREADED * 1000, v0: 0, vt: 0, acc: START, t0: 0, fast: false }
    }
}

impl Drive {
    /// Ticks the tape has run since `t0`
    fn tape_time(&self, now: Ticks) -> i64 {
        let e = now.saturating_sub(self.t0) as i64;
        if self.fast && e > WINDOW { WINDOW + (e - WINDOW) * BOOST } else { e }
    }

    /// The time at which the tape has run for `t` ticks since `t0`
    fn time_of(&self, t: i64) -> Ticks {
        let e = if self.fast && t > WINDOW { WINDOW + (t - WINDOW + BOOST - 1) / BOOST } else { t };
        self.t0 + e as Ticks
    }

    /// Length of the acceleration
    fn ramp(&self) -> i64 {
        ((self.vt - self.v0).abs() + self.acc - 1) / self.acc
    }

    /// Place without regard to the ends of the tape
    fn free_pos(&self, t: i64) -> i64 {
        let r = self.ramp();
        let a = t.min(r);
        let acc = self.acc * (self.vt - self.v0).signum();
        self.p0 + (2 * self.v0 * a + acc * a * a) / 2_000_000 + (t - a) * 3 * self.vt.signum()
    }

    fn pos(&self, now: Ticks) -> i64 {
        self.free_pos(self.tape_time(now)).clamp(0, LINES * 1000)
    }

    fn speed(&self, now: Ticks) -> i64 {
        let t = self.tape_time(now);
        let v = if t >= self.ramp() { self.vt } else { self.v0 + self.acc * (self.vt - self.v0).signum() * t };
        // At the very end the tape comes to rest; a real one would leave the reel
        match self.free_pos(t) {
            p if p <= 0 && v < 0 || p >= LINES * 1000 && v > 0 => 0,
            _ => v,
        }
    }

    /// Start a new stretch of the motion at `now`.
    fn rebase(&mut self, now: Ticks, fast: bool) {
        (self.p0, self.v0) = (self.pos(now), self.speed(now));
        self.t0 = now;
        self.fast = fast;
    }

    /// Set the wanted speed: -FULL, 0 or FULL.
    fn go(&mut self, vt: i64, now: Ticks, fast: bool) {
        if vt != self.vt {
            self.rebase(now, fast);
            self.vt = vt;
            // Starting is slower than braking and turning around, where the other motor pulls
            self.acc = if vt != 0 && self.v0 * vt.signum() >= 0 { START } else { BRAKE };
        }
    }

    /// When and where the tape is or will be up to speed: (time, line)
    fn at_speed(&self, now: Ticks) -> (Ticks, i64) {
        let r = self.ramp();
        let t = self.tape_time(now);
        if t >= r {
            (now, self.pos(now).div_euclid(1000))
        } else {
            (self.time_of(r), self.free_pos(r).clamp(0, LINES * 1000).div_euclid(1000))
        }
    }

    /// When a line ahead passes the head, once the tape is up to speed
    fn time_at(&self, line: i64) -> Ticks {
        let r = self.ramp();
        let d = (line * 1000 - self.free_pos(r)) * self.vt.signum();
        self.time_of(r + (d.max(0) + 2) / 3)
    }
}

/// What happens when the tape reaches `Tc08::line`
#[derive(Clone, Copy, Default, PartialEq, Debug)]
enum Op {
    #[default]
    Idle,
    /// End zone
    End,
    /// Block number
    Search,
    /// The last line of a word
    Word,
    /// The checksum after the data
    BlockEnd,
}

#[derive(Default)]
pub struct Tc08 {
    breaks: Breaks,
    /// Shorten the waits. The order of events stays the same, and after every flag the
    /// program has at least the time it has with a real tape before the next one.
    pub fast: bool,
    drives: [Drive; 8],
    /// Status registers A and B
    a: u16,
    b: u16,
    op: Op,
    line: i64,
    due: Ticks,
    /// The word count has run out
    wco: bool,
    /// The next word is the first of a block
    first: bool,
}

// Status A
const REVERSE: u16 = 0o400;
const GO: u16 = 0o200;
const CONTINUOUS: u16 = 0o100;
const ENABLE: u16 = 0o4;
const MOVE: u16 = 0;
const SEARCH: u16 = 1;
const READ: u16 = 2;
const READ_ALL: u16 = 3;
const WRITE: u16 = 4;
const WRITE_ALL: u16 = 5;

// Status B
const ERROR: u16 = 0o4000;
const END: u16 = 0o1000;
const SELECT: u16 = 0o400;
const TIMING: u16 = 0o100;
const FLAG: u16 = 1;
const ALL_ERRORS: u16 = 0o7700;

// Word count and current address
const WC: usize = 0o7754;
const CA: usize = 0o7755;

/// A word as the head sees it the other way round: lines reversed, bits complemented
fn obverse(w: u16) -> u16 {
    let w = !w;
    w >> 9 & 7 | w >> 3 & 0o70 | (w & 0o70) << 3 | (w & 7) << 9
}

/// The exclusive or of all 6-bit characters from the reverse checksum (always 77 here) to
/// the checksum is 77. MAINDEC-08-D3RA tests this; SIMH delivers the complement.
fn checksum(data: &[u16]) -> u16 {
    data.iter().fold(0, |s, w| s ^ w >> 6 ^ w) & 0o77
}

/// The first line at offset `off` of a block beyond line `p`
fn next_line(p: i64, forward: bool, off: i64) -> Option<i64> {
    let b = if forward {
        ((p - BASE - off).div_euclid(BLOCK) + 1).max(0)
    } else {
        (p - 1 - BASE - off).div_euclid(BLOCK).min(BLOCKS - 1)
    };
    (0..BLOCKS).contains(&b).then_some(BASE + b * BLOCK + off)
}

/// The last line of the first word of the next block whose header is still to come
fn next_data(p: i64, forward: bool) -> Option<i64> {
    if forward { next_line(p + 3, true, HDR + 3) } else { next_line(p - 3, false, HDR + DATA - 4) }
}

/// The last line of the next word, counted through headers and data
fn next_word(p: i64, forward: bool) -> i64 {
    if forward {
        p + 4 - (p - BASE - HDR - 3).rem_euclid(4)
    } else {
        p - 1 - (p - 1 - BASE - HDR).rem_euclid(4)
    }
}

/// Block number and offset in the block
fn place(line: i64) -> (i64, i64) {
    ((line - BASE).div_euclid(BLOCK), (line - BASE).rem_euclid(BLOCK))
}

fn in_data(line: i64) -> bool {
    let (b, r) = place(line);
    (0..BLOCKS).contains(&b) && (HDR..HDR + DATA).contains(&r)
}

/// One line of a header or trailer, as written forward
fn frame(image: &[u16], line: i64) -> u16 {
    let (b, r) = place(line);
    if !(0..BLOCKS).contains(&b) {
        return 0;
    }
    let digit = |w: u16, n: i64| w >> (3 * n) & 7;
    let block = b as u16;
    match if r < HDR { r } else { r - DATA } {
        n @ 8..=11 => digit(block, 11 - n),
        28 | 29 => 7, // checksum for reading in reverse
        n @ 30..=31 => {
            let at = b as usize * BLOCK_WORDS;
            digit(checksum(&image[at..at + BLOCK_WORDS]), 31 - n)
        }
        46 | 47 | 52 | 53 => 7,
        n @ 48..=51 => !digit(block, n - 48) & 7,
        _ => 0,
    }
}

impl Tc08 {
    pub fn attach(&mut self, unit: usize, image: Vec<u8>, write_lock: bool) -> Result<(), &'static str> {
        if unit >= 8 {
            return Err("There are only eight drives");
        }
        // SIMH takes 295936 bytes for a 16-bit tape and all that is too long for an 18-bit one
        if image.len() == SIZE_16B || image.len() > WORDS * 2 || image.len() % 2 != 0 {
            return Err("Not a 12-bit DECtape image");
        }
        let mut words = vec![0; WORDS];
        for (w, b) in words.iter_mut().zip(image.chunks_exact(2)) {
            *w = u16::from_le_bytes([b[0], b[1]]) & 0o7777;
        }
        self.detach(unit);
        self.drives[unit] = Drive { image: Some(words), lock: write_lock, ..Drive::default() };
        Ok(())
    }

    pub fn image(&self, unit: usize) -> Option<Vec<u8>> {
        Some(self.drives.get(unit)?.image.as_ref()?.iter().flat_map(|w| w.to_le_bytes()).collect())
    }

    pub fn detach(&mut self, unit: usize) {
        let Some(d) = self.drives.get_mut(unit) else { return };
        *d = Drive::default();
        if unit == self.unit() && self.a & GO != 0 {
            self.a &= !GO;
            self.b |= ERROR | SELECT;
            self.idle();
        }
    }

    pub fn status(&self, unit: usize, now: Ticks) -> UnitStatus {
        let Some(d) = self.drives.get(unit) else { return UnitStatus::default() };
        let v = d.speed(now);
        UnitStatus {
            loaded: d.image.is_some(),
            write_locked: d.lock,
            dirty: d.dirty,
            active: v != 0 && unit == self.unit(),
            motion: v.signum() as i8,
            pos: (d.pos(now) / 1000) as u32,
            len: LINES as u32,
        }
    }

    fn unit(&self) -> usize {
        (self.a >> 9) as usize
    }

    fn function(&self) -> u16 {
        self.a >> 3 & 7
    }

    fn forward(&self) -> bool {
        self.a & REVERSE == 0
    }

    fn idle(&mut self) {
        self.op = Op::Idle;
        self.due = NEVER;
    }

    /// Any error stops the selected tape.
    fn error(&mut self, bit: u16, now: Ticks) {
        self.a &= !GO;
        self.b |= ERROR | bit;
        self.idle();
        let u = self.unit();
        self.drives[u].go(0, now, self.fast);
    }

    fn plan(&mut self, op: Op, line: Option<i64>) {
        (self.op, self.line) = match line {
            Some(l) if (REV_EZ..FWD_EZ).contains(&l) => (op, l),
            _ => (Op::End, if self.forward() { FWD_EZ } else { REV_EZ - 1 }),
        };
    }

    fn schedule(&mut self, now: Ticks) {
        let u = self.unit();
        let d = &mut self.drives[u];
        if (d.fast || self.fast) && self.b & FLAG != 0 && self.op != Op::Idle {
            d.rebase(now, self.fast);
        }
        self.due = if self.op == Op::Idle { NEVER } else { d.time_at(self.line).max(now) };
    }

    /// DTXA/DTCA: the new contents of status A take effect.
    fn command(&mut self, old: u16, now: Ticks) {
        let u = self.unit();
        let f = self.function();
        let writes = f == WRITE || f == WRITE_ALL;
        if self.drives[u].image.is_none() || f > WRITE_ALL || writes && self.drives[u].lock {
            return self.error(SELECT, now);
        }
        // A drive no longer selected keeps running as it was
        let speed = match self.a & (GO | REVERSE) {
            GO => FULL,
            0o600 => -FULL,
            _ => 0,
        };
        let d = &mut self.drives[u];
        d.go(speed, now, self.fast);
        if speed == 0 {
            return self.idle();
        }
        let same = (old ^ self.a) & !(ENABLE | CONTINUOUS) == 0;
        if same && self.op == Op::Word && !self.first || same && self.op == Op::BlockEnd {
            return; // flags cleared in the middle of a block
        }
        if d.fast || self.fast {
            d.rebase(now, self.fast);
        }
        let (at, p) = d.at_speed(now);
        self.wco = false;
        self.first = f != READ_ALL && f != WRITE_ALL; // these two know no blocks
        let fwd = self.forward();
        match f {
            MOVE => self.plan(Op::End, None),
            SEARCH => self.plan(Op::Search, next_line(p, fwd, if fwd { 9 } else { BLOCK - 10 })),
            READ | WRITE if at == now && in_data(p) => return self.error(TIMING, now),
            // In step with the tape, READ ALL and WRITE ALL go on with the very next word
            READ_ALL | WRITE_ALL if at == now => self.plan(Op::Word, Some(next_word(p, fwd))),
            _ => self.plan(Op::Word, next_data(p, fwd)),
        }
        self.schedule(now);
    }

    /// Word count and current address cycles; the address to use
    fn count(&mut self, mem: &mut Mem) -> usize {
        mem[WC] = (mem[WC] + 1) & 0o7777;
        mem[CA] = (mem[CA] + 1) & 0o7777;
        self.wco |= mem[WC] == 0;
        self.took(mem);
        self.address(mem)
    }

    fn took(&mut self, mem: &Mem) {
        self.breaks = Breaks { words: self.breaks.words + 1, word_count: Some(WC as u16), addr: self.address(mem) as u16 };
    }

    fn address(&self, mem: &Mem) -> usize {
        (self.b as usize & 0o70) << 9 | mem[CA] as usize
    }

    /// The tape has reached `line` at the time `now`.
    fn event(&mut self, now: Ticks, mem: &mut Mem) {
        let fwd = self.forward();
        let continuous = self.a & CONTINUOUS != 0;
        let step = |n: i64| if fwd { n } else { -n };
        let line = self.line;
        let (block, r) = place(line);
        match self.op {
            Op::Idle => {}
            Op::End => return self.error(END, now),
            Op::Search => {
                if self.b & FLAG != 0 {
                    return self.error(TIMING, now);
                }
                mem[WC] = (mem[WC] + 1) & 0o7777;
                mem[self.address(mem)] = block as u16;
                self.took(mem);
                if !continuous || mem[WC] == 0 {
                    self.b |= FLAG;
                }
                self.plan(Op::Search, next_line(line, fwd, r));
            }
            Op::Word if matches!(self.function(), READ_ALL | WRITE_ALL) => {
                if self.b & FLAG != 0 {
                    return self.error(TIMING, now);
                }
                let a = self.count(mem);
                self.all(line, &mut mem[a]);
                if !continuous || self.wco {
                    self.b |= FLAG;
                }
                self.plan(if self.wco { Op::End } else { Op::Word }, (!self.wco).then_some(line + step(4)));
            }
            Op::Word => {
                if self.first && !self.wco && self.b & FLAG != 0 {
                    return self.error(TIMING, now);
                }
                self.first = false;
                self.transfer(line, mem);
                let last = r == if fwd { HDR + DATA - 1 } else { HDR };
                if last {
                    self.plan(Op::BlockEnd, Some(line + step(7)));
                } else {
                    self.line += step(4);
                }
            }
            Op::BlockEnd => {
                if !continuous || self.wco {
                    if self.b & FLAG != 0 {
                        return self.error(TIMING, now);
                    }
                    self.b |= FLAG;
                }
                self.first = true;
                let next = next_data(line, fwd).filter(|_| !(self.wco && self.function() == WRITE));
                self.plan(Op::Word, next);
            }
        }
        self.schedule(now);
    }

    /// READ DATA, WRITE DATA: one word. After the end of the count a block is read
    /// without storing, or filled with zeros.
    fn transfer(&mut self, line: i64, mem: &mut Mem) {
        let (block, r) = place(line);
        let at = block as usize * BLOCK_WORDS + ((r - HDR) / 4) as usize;
        let turn = if self.forward() { |w| w } else { obverse };
        let unused = self.wco;
        let a = if unused { 0 } else { self.count(mem) };
        let d = &mut self.drives[(self.a >> 9) as usize];
        let Some(image) = &mut d.image else { return };
        if self.a >> 3 & 7 == WRITE {
            image[at] = turn(if unused { 0 } else { mem[a] }) & 0o7777;
            d.dirty = true;
        } else if !unused {
            mem[a] = turn(image[at]) & 0o7777;
        }
    }

    /// READ ALL, WRITE ALL: every four lines are a word. Only data words are written.
    fn all(&mut self, line: i64, m: &mut u16) {
        let fwd = self.forward();
        let write = self.function() == WRITE_ALL;
        let (block, r) = place(line);
        let data = in_data(line).then(|| block as usize * BLOCK_WORDS + ((r - HDR) / 4) as usize);
        let d = &mut self.drives[(self.a >> 9) as usize];
        let Some(image) = &mut d.image else { return };
        let turn = if fwd { |w| w } else { obverse };
        match data {
            Some(at) if write => {
                image[at] = turn(*m) & 0o7777;
                d.dirty = true;
            }
            Some(at) => *m = turn(image[at]) & 0o7777,
            None if write => {}
            None => {
                let from = if fwd { line - 3 } else { line };
                *m = turn((from..from + 4).fold(0, |w, l| w << 3 | frame(image, l))) & 0o7777;
            }
        }
    }

    fn catch_up(&mut self, now: Ticks, mem: &mut Mem) {
        while self.op != Op::Idle && self.due <= now {
            self.event(self.due, mem);
        }
    }
}

impl Device for Tc08 {
    fn iot(&mut self, dev: u8, f: u8, c: &mut IotCtx) {
        self.catch_up(c.now, c.mem);
        if dev == 0o76 {
            if f & 1 != 0 {
                c.ac |= self.a; // DTRA
            }
            if f & 6 != 0 {
                let old = self.a;
                if f & 2 != 0 {
                    self.a = 0; // DTCA
                }
                if f & 4 != 0 {
                    // DTXA
                    if c.ac & 2 == 0 {
                        self.b &= !ALL_ERRORS;
                    }
                    if c.ac & 1 == 0 {
                        self.b &= !FLAG;
                    }
                    self.a ^= c.ac & 0o7774;
                    c.ac = 0;
                }
                self.command(old, c.now);
            }
        } else {
            if f & 1 != 0 {
                c.skip = self.b & (ERROR | FLAG) != 0; // DTSF
            }
            if f & 2 != 0 {
                c.ac |= self.b; // DTRB
            }
            if f & 4 != 0 {
                self.b = self.b & !0o70 | c.ac & 0o70; // DTLB
                c.ac = 0;
            }
        }
    }

    /// While the processor stands still the tape runs on, so several events may be due.
    fn tick(&mut self, now: Ticks, mem: &mut Mem) {
        self.catch_up(now, mem);
    }

    /// A shortened tape brings words faster than the processor could give up cycles for,
    /// so there they cost nothing.
    fn take_breaks(&mut self) -> Breaks {
        let b = core::mem::take(&mut self.breaks);
        if self.fast { Breaks::default() } else { b }
    }

    fn next(&self) -> Ticks {
        if self.op == Op::Idle { NEVER } else { self.due }
    }

    fn irq(&self) -> bool {
        self.a & ENABLE != 0 && self.b & (ERROR | FLAG) != 0
    }

    fn clear(&mut self, now: Ticks) {
        self.a = 0;
        self.b = 0;
        self.idle();
        for d in &mut self.drives {
            d.go(0, now, self.fast);
        }
    }
}

/// Rewind, then read block 0 to 7600 and jump there (works for OS/8 and the disk monitor).
pub fn bootstrap(unit: usize) -> Result<(u16, Vec<(u16, u16)>), &'static str> {
    const BOOT: [u16; 19] = [
        0o7600, // 200 CLA
        0o1216, //     TAD MOVE    reverse to the end zone
        0o4210, //     JMS DO
        0o1217, //     TAD ADDR
        0o3620, //     DCA I CA
        0o1222, //     TAD READ    read forward
        0o4210, //     JMS DO
        0o5600, //     JMP I 200
        0o0000, // DO, 0
        0o6766, //     DTCA DTXA
        0o3621, //     DCA I WC
        0o6771, //     DTSF
        0o5213, //     JMP .-1
        0o5610, //     JMP I DO
        0o0600, // MOVE
        0o7577, // ADDR
        0o7755, // CA
        0o7754, // WC
        0o0220, // READ
    ];
    if unit != 0 {
        return Err("DECtape boots from unit 0 only");
    }
    Ok((0o200, (0o200..).zip(BOOT).collect()))
}
