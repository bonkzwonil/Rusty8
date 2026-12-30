//! The machine loop. It knows the machine, the files in the drives and the operator's
//! commands (commands.rs), but no terminal and no network.
//!
//! Whatever shows or controls the machine is a frontend, in a module of its own:
//! - It subscribes with `Session::subscribe` and is told through the trait `Frontend`.
//! - It asks for things from its own threads with a `Handle`: `h.with(|s| s.command(..))`,
//!   `s.type_bytes(..)`, or anything else on `Session`.
//!
//! All `Frontend` methods are called in the thread of the machine and must not block.

use crate::disasm::disasm;
use crate::remote::{Handle, Job};
use rusty8_core::io::LINES;
use rusty8_core::{Machine, Ticks, TICKS_PER_SEC};
use rusty8_host::{unit_name, units, Drives, Pacer, Pending};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Time between two lamp frames
const FRAME: Duration = Duration::from_millis(33);
/// Characters that may wait for the program on a line; more is thrown away
const MAX_TYPED: usize = 64 << 10;

/// How characters pass between a terminal and the machine.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tty {
    /// Like an ASR-33: upper case, bit 7 always set
    Ksr,
    /// Bit 7 always set, small letters stay
    Mark,
    Bits7,
    Bits8,
}

impl Tty {
    const NAMES: [(&'static str, Tty); 4] = [("ksr", Tty::Ksr), ("mark", Tty::Mark), ("7b", Tty::Bits7), ("8b", Tty::Bits8)];

    pub fn parse(s: &str) -> Result<Self, String> {
        Self::NAMES.iter().find(|n| n.0 == s).map(|n| n.1).ok_or(format!("{s}: not ksr, mark, 7b or 8b"))
    }

    pub fn name(self) -> &'static str {
        Self::NAMES.iter().find(|n| n.1 == self).unwrap().0
    }

    pub fn typed(self, b: u8) -> u8 {
        match self {
            Tty::Ksr => b.to_ascii_uppercase() | 0x80, // DEL becomes RUBOUT
            Tty::Mark => b | 0x80,
            Tty::Bits7 => b & 0x7f,
            Tty::Bits8 => b,
        }
    }

    /// Without parity and the fill characters NUL and RUBOUT
    pub fn printed(self, out: Vec<u8>) -> Vec<u8> {
        if self == Tty::Bits8 {
            return out;
        }
        out.into_iter().map(|b| b & 0x7f).filter(|b| *b != 0 && *b != 0x7f).collect()
    }
}

#[derive(Clone, PartialEq, Debug)]
pub struct State {
    pub running: bool,
    /// The PDP-8 console is the local terminal, not a telnet line
    pub console_here: bool,
    /// Show the front panel in the local terminal
    pub panel: Option<rusty8_panel::Options>,
}

pub trait Frontend {
    /// Printed on a line, converted by its `Tty`.
    fn output(&mut self, _line: usize, _text: &[u8]) {}
    /// Something the operator should know, may have several lines.
    fn message(&mut self, _text: &str) {}
    /// The state has changed.
    fn state(&mut self, _s: State) {}
    /// Lamps are only computed if somebody wants them.
    fn wants_frames(&self) -> bool {
        false
    }
    /// About 30 times a second: duty cycles since the last frame, see `rusty8_core::panel`.
    /// The machine is there for its switches and registers.
    fn frame(&mut self, _m: &mut Machine, _lamps: &[f32; 96], _dt: Duration) {}
    /// A line for `show`, None = this frontend has ended and is removed.
    fn describe(&self) -> Option<String>;
}

type Written = Vec<(Pending, Result<(), String>)>;

pub struct Session {
    pub m: Machine,
    pub drives: Drives,
    pub pacer: Pacer,
    pub tty: [Tty; LINES],
    pub breaks: Vec<u16>,
    pub discard: bool,
    /// Time between automatic saves
    pub save_every: Option<Duration>,
    pub console_here: bool,
    /// Front panel in the local terminal
    pub panel: Option<rusty8_panel::Options>,
    /// Settings for panels, see `rusty8_panel::Options::set`
    pub panel_words: String,
    pub has_terminal: bool,
    /// End the main loop
    pub quit: bool,
    pub stop: &'static AtomicBool,
    pub handle: Handle,
    /// Directory for file names in commands, if not the one of this process
    pub dir: Option<PathBuf>,
    /// Depth of `do`
    pub nested: u32,
    /// Why the machine is about to stop
    pub why: Option<&'static str>,
    frontends: Vec<Box<dyn Frontend>>,
    /// What the frontends know
    told: State,
    next_frame: Instant,
    last_frame: Instant,
    next_save: Instant,
    /// Images on their way to disk in another thread
    writing: Option<JoinHandle<Written>>,
}

impl Session {
    pub fn new(m: Machine, drives: Drives, speed: f64, stop: &'static AtomicBool, handle: Handle) -> Self {
        let now = Instant::now();
        Session {
            m,
            drives,
            pacer: Pacer::new(speed),
            tty: [Tty::Ksr; LINES],
            breaks: Vec::new(),
            discard: false,
            save_every: None,
            console_here: true,
            panel: None,
            panel_words: String::new(),
            has_terminal: false,
            quit: false,
            stop,
            handle,
            dir: None,
            nested: 0,
            why: None,
            frontends: Vec::new(),
            told: State { running: false, console_here: true, panel: None },
            next_frame: now,
            last_frame: now,
            next_save: now,
            writing: None,
        }
    }

    // ---- frontends
    pub fn subscribe(&mut self, mut f: Box<dyn Frontend>) {
        f.state(self.told.clone());
        self.frontends.push(f);
    }

    pub fn frontends(&self) -> usize {
        self.frontends.len()
    }

    /// Remove all frontends, which gives the terminal back.
    pub fn close(&mut self) {
        self.frontends.clear();
    }

    pub fn message(&mut self, text: &str) {
        self.frontends.iter_mut().for_each(|f| f.message(text));
    }

    /// Tell the frontends if something in `State` has changed.
    pub fn tell_state(&mut self, running: bool) {
        let s = State { running, console_here: self.console_here, panel: self.panel.clone() };
        if s != self.told {
            self.told = s.clone();
            self.frontends.iter_mut().for_each(|f| f.state(s.clone()));
        }
    }

    /// RUN as the frontends know it; the main loop tells them of changes.
    pub fn told_running(&self) -> bool {
        self.told.running
    }

    pub fn descriptions(&mut self) -> Vec<String> {
        self.frontends.retain(|f| f.describe().is_some());
        self.frontends.iter().filter_map(|f| f.describe()).filter(|d| !d.is_empty()).collect()
    }

    /// Characters typed at a terminal.
    pub fn type_bytes(&mut self, line: usize, bytes: &[u8]) {
        let room = MAX_TYPED.saturating_sub(self.m.io.lines[line].pending());
        let keys: Vec<u8> = bytes.iter().take(room).map(|b| self.tty[line].typed(*b)).collect();
        self.m.io.type_bytes(line, &keys, self.m.now);
    }

    // ---- main loop
    /// Run until `quit` or a signal.
    pub fn run(&mut self, jobs: Receiver<Job>) {
        self.next_save = Instant::now() + self.save_every.unwrap_or_default();
        while !self.quit && !self.stop.load(Ordering::Relaxed) {
            let deadline = Instant::now() + self.slice();
            while let Ok(job) = jobs.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
                let before = self.m.running;
                job(self);
                // a changed state is passed on before the next request; and many requests
                // must not hold up the machine
                if self.quit || self.m.running != before || Instant::now() > deadline + Duration::from_millis(20) {
                    break;
                }
            }
        }
    }

    /// A few milliseconds of the machine's life. Returns how long to wait then.
    fn slice(&mut self) -> Duration {
        if self.m.running {
            self.tell_state(true);
        }
        let watched = self.frontends.iter().any(|f| f.wants_frames());
        let exact = watched && self.pacer.speed() <= 4.0;
        let (breaks, why) = (&self.breaks, &mut self.why);
        let mut wait = self.pacer.run_with(&mut self.m, &mut |m, end| go(m, end, exact, breaks, why));
        for line in 0..LINES {
            let out = self.m.io.take_output(line);
            let text = if out.is_empty() { out } else { self.tty[line].printed(out) };
            if !text.is_empty() {
                self.frontends.iter_mut().for_each(|f| f.output(line, &text));
            }
        }
        if !self.m.running {
            wait = if watched { FRAME } else { Duration::from_millis(200) };
            if self.told.running {
                let why = self.why.take().unwrap_or("Halted before");
                let text = format!("{why} {}\n{}", self.next_instruction(), self.registers());
                self.message(&text);
                self.tell_state(false);
            }
            self.why = None;
        }
        if watched && Instant::now() >= self.next_frame {
            self.next_frame = Instant::now() + FRAME - Duration::from_millis(5);
            self.frame(exact);
        }
        self.save_in_background();
        wait
    }

    fn frame(&mut self, exact: bool) {
        if self.m.running && !exact && self.breaks.is_empty() {
            let end = self.m.now + 3000; // at high speed the lamps show a short sample
            self.m.run_until_lamps(end);
        }
        let lamps = self.m.lamps.take();
        let dt = std::mem::replace(&mut self.last_frame, Instant::now()).elapsed().min(Duration::from_millis(200));
        self.frontends.iter_mut().for_each(|f| f.frame(&mut self.m, &lamps, dt));
    }

    /// Stop the machine as with the STOP key.
    pub fn halt(&mut self) {
        if self.m.running {
            self.m.running = false;
            self.why = Some("Stopped before");
        }
    }

    /// Address, contents and name of the next instruction.
    pub fn next_instruction(&self) -> String {
        let a = self.m.pc15();
        let ir = self.m.read(a);
        format!("{a:05o}  {ir:04o}  {}", disasm(self.m.cpu.pc, ir))
    }

    // ---- files
    /// From now on no medium is written back.
    pub fn discard(&mut self) {
        self.discard = true;
        for (k, u) in units() {
            self.drives.forget(k, u);
        }
    }

    /// Wait until the other thread has written its images. Every operation on the files
    /// begins with it, so an old image can never replace a newer one.
    pub fn settle(&mut self) {
        let Some(t) = self.writing.take() else { return };
        for (p, r) in t.join().unwrap_or_default() {
            match r {
                Ok(()) => self.drives.written(&p),
                Err(e) => self.message(&format!("not saved: {e}")),
            }
        }
    }

    fn save_in_background(&mut self) {
        if self.writing.as_ref().is_some_and(|t| t.is_finished()) {
            self.settle();
        }
        let Some(every) = self.save_every else { return };
        if self.writing.is_some() || Instant::now() < self.next_save {
            return;
        }
        self.next_save = Instant::now() + every;
        let images = self.drives.pending(&self.m);
        if !images.is_empty() {
            let write = |p: Pending| {
                let r = p.write();
                (p, r)
            };
            self.writing = std::thread::Builder::new().spawn(move || images.into_iter().map(write).collect()).ok();
        }
    }

    /// Write changed media back now and say so in `out`.
    pub fn save(&mut self, out: &mut String) -> Result<(), String> {
        self.settle();
        let mut errors = Vec::new();
        for p in self.drives.pending(&self.m) {
            match p.write() {
                Ok(()) => {
                    self.drives.written(&p);
                    *out += &format!("{}: saved to {}\n", unit_name(p.kind, p.unit), p.path.display());
                }
                Err(e) => errors.push(e),
            }
        }
        if errors.is_empty() { Ok(()) } else { Err(errors.join("; ")) }
    }
}

/// Run until `end`, a halt or a breakpoint.
pub fn go(m: &mut Machine, end: Ticks, lamps: bool, breaks: &[u16], why: &mut Option<&'static str>) {
    if breaks.is_empty() || !m.running {
        return if lamps { m.run_until_lamps(end) } else { m.run_until(end) };
    }
    while m.running && m.now < end {
        m.step();
        if m.running && breaks.contains(&m.pc15()) {
            m.running = false;
            *why = Some("Breakpoint at");
        }
    }
}

/// Time of a character with start, stop and data bits.
pub fn char_time(baud: u32) -> Ticks {
    let bits = if baud <= 110 { 11 } else { 10 };
    bits * TICKS_PER_SEC / baud as u64
}
