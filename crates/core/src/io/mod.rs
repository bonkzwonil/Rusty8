//! The I/O bus. Every device is a plain struct in `Io` and is reached by a `match`
//! on the device code, so there is no dynamic dispatch.
//!
//! Timing: a device that is busy stores the time it will be done and returns it from
//! `next()`. The CPU loop calls `Io::tick` once that time has come and otherwise only
//! compares two numbers. After each IOT and tick, `irq` and `next_event` are updated.

pub mod clock;
pub mod kl8e;
pub mod paper;
pub mod rf08;
pub mod rk8e;
pub mod rx8e;
pub mod tc08;

use crate::cpu::Mem;
use crate::{Ticks, NEVER};
use alloc::vec::Vec;

/// What a device sees of the CPU during an IOT.
pub struct IotCtx<'a> {
    pub ac: u16,
    pub link: bool,
    pub skip: bool,
    pub now: Ticks,
    pub mem: &'a mut Mem,
}

pub trait Device {
    /// `dev` = device code (6 bits), `f` = the three pulse bits.
    fn iot(&mut self, dev: u8, f: u8, c: &mut IotCtx);
    /// Called when `now >= next()`.
    fn tick(&mut self, _now: Ticks, _mem: &mut Mem) {}
    /// Data breaks since the last call.
    fn take_breaks(&mut self) -> Breaks {
        Breaks::default()
    }
    /// When this device wants its next tick (`NEVER` = idle).
    fn next(&self) -> Ticks {
        NEVER
    }
    fn irq(&self) -> bool {
        false
    }
    /// CAF, START key: clear flags. Media stay mounted.
    fn clear(&mut self, now: Ticks);
}

/// Things that hold a medium. The numbers are part of the WebAssembly interface.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum MediaKind {
    /// Paper tape reader (PC8-E), unit 0; raw bytes
    Reader = 0,
    /// Paper tape punch, unit 0; raw bytes
    Punch = 1,
    /// DECtape TC08/TU56, units 0-7; SIMH .tu56 image
    Dectape = 2,
    /// RK05 on RK8-E, units 0-3; SIMH image, 16-bit words
    Rk05 = 3,
    /// RX01 floppy on RX8-E, units 0-1; byte image
    Rx01 = 4,
    /// RF08/RS08 fixed-head disk, unit 0 (holds all platters); SIMH image, 16-bit words
    Rf08 = 5,
}

impl MediaKind {
    pub fn from_u8(n: u8) -> Option<Self> {
        use MediaKind::*;
        [Reader, Punch, Dectape, Rk05, Rx01, Rf08].get(n as usize).copied()
    }
}

/// Memory cycles a device has taken in a tick (data breaks).
#[derive(Clone, Copy, Default)]
pub struct Breaks {
    pub words: u16,
    /// Three cycles a word: where the word count lies; the current address follows it.
    /// `None` = the device counts for itself, one cycle a word.
    pub word_count: Option<u16>,
    /// Address (15 bits) of the last word
    pub addr: u16,
}

/// For the tape and disk displays.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct UnitStatus {
    pub loaded: bool,
    pub write_locked: bool,
    /// Changed since it was attached
    pub dirty: bool,
    /// Selected or transferring now (select lamp)
    pub active: bool,
    /// Tape motion: -1 reverse, 0 stopped, 1 forward
    pub motion: i8,
    /// Position and length in the same unit (tape: bytes or lines; disk: cylinder or track)
    pub pos: u32,
    pub len: u32,
}

/// KL8-E lines: 0 = console (03/04), 1-4 = 40/41, 42/43, 44/45, 46/47.
pub const LINES: usize = 5;

pub struct Io {
    pub lines: [kl8e::Kl8e; LINES],
    pub paper: paper::Paper,
    pub clock: clock::Clock,
    pub tc08: tc08::Tc08,
    pub rk8e: rk8e::Rk8e,
    pub rx8e: rx8e::Rx8e,
    pub rf08: rf08::Rf08,
    pub irq: bool,
    pub next_event: Ticks,
    /// Data breaks of the last tick: TC08, RK8-E, RF08
    pub breaks: [Breaks; 3],
}

macro_rules! each {
    ($io:expr, $d:ident => $e:expr) => {{
        for $d in $io.lines.iter_mut() { $e; }
        { let $d = &mut $io.paper; $e; }
        { let $d = &mut $io.clock; $e; }
        { let $d = &mut $io.tc08; $e; }
        { let $d = &mut $io.rk8e; $e; }
        { let $d = &mut $io.rx8e; $e; }
        { let $d = &mut $io.rf08; $e; }
    }};
}

impl Io {
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        Io {
            lines: Default::default(),
            paper: Default::default(),
            clock: Default::default(),
            tc08: Default::default(),
            rk8e: Default::default(),
            rx8e: Default::default(),
            rf08: Default::default(),
            irq: false,
            next_event: NEVER,
            breaks: Default::default(),
        }
    }

    pub fn iot(&mut self, dev: u8, f: u8, c: &mut IotCtx) {
        // Most IOTs only ask for a flag, so look at the other devices only if this one
        // changed what it wants. True = refresh is needed.
        fn run(d: &mut impl Device, dev: u8, f: u8, c: &mut IotCtx) -> bool {
            let before = (d.irq(), d.next());
            d.iot(dev, f, c);
            before != (d.irq(), d.next())
        }
        let changed = match dev {
            0o01 | 0o02 => run(&mut self.paper, dev, f, c),
            0o03 | 0o04 => run(&mut self.lines[0], dev - 0o03, f, c),
            0o13 => run(&mut self.clock, dev, f, c),
            0o40..=0o47 => run(&mut self.lines[1 + (dev as usize - 0o40) / 2], dev & 1, f, c),
            0o60..=0o64 => run(&mut self.rf08, dev, f, c),
            0o74 => run(&mut self.rk8e, dev, f, c),
            0o75 => run(&mut self.rx8e, dev, f, c),
            0o76 | 0o77 => run(&mut self.tc08, dev, f, c),
            _ => false, // nobody answers
        };
        if changed {
            self.refresh();
        }
    }

    pub fn tick(&mut self, now: Ticks, mem: &mut Mem) {
        each!(self, d => if d.next() <= now { d.tick(now, mem) });
        self.breaks = [self.tc08.take_breaks(), self.rk8e.take_breaks(), self.rf08.take_breaks()];
        self.refresh();
    }

    pub fn clear(&mut self, now: Ticks) {
        each!(self, d => d.clear(now));
        self.refresh();
    }

    /// Recompute `irq` and `next_event`. Call it after changing a device from outside.
    pub fn refresh(&mut self) {
        let (mut irq, mut next) = (false, NEVER);
        each!(self, d => { irq |= d.irq(); next = next.min(d.next()) });
        self.irq = irq;
        self.next_event = next;
    }

    /// Characters typed at a terminal.
    pub fn type_bytes(&mut self, line: usize, bytes: &[u8], now: Ticks) {
        self.lines[line].feed(bytes, now);
        self.refresh();
    }

    /// Characters printed since the last call (8 bits, as sent).
    pub fn take_output(&mut self, line: usize) -> Vec<u8> {
        core::mem::take(&mut self.lines[line].out)
    }

    /// Mount a medium. An empty image makes a blank one where that makes sense.
    pub fn attach(&mut self, kind: MediaKind, unit: usize, image: Vec<u8>, write_lock: bool, now: Ticks) -> Result<(), &'static str> {
        let r = match kind {
            MediaKind::Reader | MediaKind::Punch => self.paper.attach(kind, image, now),
            MediaKind::Dectape => self.tc08.attach(unit, image, write_lock),
            MediaKind::Rk05 => self.rk8e.attach(unit, image, write_lock),
            MediaKind::Rx01 => self.rx8e.attach(unit, image, write_lock),
            MediaKind::Rf08 => self.rf08.attach(unit, image, write_lock),
        };
        self.refresh();
        r
    }

    /// The present contents as an image file, without unmounting.
    pub fn image(&self, kind: MediaKind, unit: usize) -> Option<Vec<u8>> {
        match kind {
            MediaKind::Reader | MediaKind::Punch => self.paper.image(kind),
            MediaKind::Dectape => self.tc08.image(unit),
            MediaKind::Rk05 => self.rk8e.image(unit),
            MediaKind::Rx01 => self.rx8e.image(unit),
            MediaKind::Rf08 => self.rf08.image(unit),
        }
    }

    pub fn detach(&mut self, kind: MediaKind, unit: usize) {
        match kind {
            MediaKind::Reader | MediaKind::Punch => self.paper.detach(kind),
            MediaKind::Dectape => self.tc08.detach(unit),
            MediaKind::Rk05 => self.rk8e.detach(unit),
            MediaKind::Rx01 => self.rx8e.detach(unit),
            MediaKind::Rf08 => self.rf08.detach(unit),
        }
        self.refresh();
    }

    pub fn status(&self, kind: MediaKind, unit: usize, now: Ticks) -> UnitStatus {
        match kind {
            MediaKind::Reader | MediaKind::Punch => self.paper.status(kind),
            MediaKind::Dectape => self.tc08.status(unit, now),
            MediaKind::Rk05 => self.rk8e.status(unit, now),
            MediaKind::Rx01 => self.rx8e.status(unit, now),
            MediaKind::Rf08 => self.rf08.status(unit, now),
        }
    }
}
