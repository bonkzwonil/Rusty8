//! The operator's commands: one implementation for the console, start files, scripts,
//! and ctl.

use crate::disasm::disasm;
use crate::session::{char_time, Session, Tty};
use crate::{panel, telnet};
use rusty8_core::cpu::WORDS;
use rusty8_core::io::LINES;
use rusty8_core::{MediaKind, Model, TICKS_PER_SEC};
use rusty8_host::{parse_octal, parse_speed, parse_unit, unit_name, units, MediaSpec};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

/// Name, arguments, explanation. An abbreviation means the first one that fits, so the
/// order gives `s` = step, `b` = boot, `d` = deposit and so on, as in SIMH.
const COMMANDS: [(&str, &str, &str); 24] = [
    ("continue", "", "go on where the machine stopped"),
    ("run", "[ADDR]", "clear registers and devices, then start"),
    ("go", "[ADDR]", "start without clearing anything"),
    ("step", "[N]", "run one or N instructions and show each"),
    ("stop", "", "halt the machine"),
    ("boot", "UNIT", "start from a drive"),
    ("break", "ADDR", "stop when the program gets there"),
    ("nobreak", "[ADDR]", "remove one breakpoint or all"),
    ("examine", "[-m] WHAT...", "show memory (200, 200-277; -m = as instructions) or registers"),
    ("deposit", "ADDR WORD...", "write to memory; also 200-277 WORD, or a register: pc ac l mq ..."),
    ("regs", "", "show the registers"),
    ("list", "ADDR[-ADDR]", "show memory as instructions"),
    ("load", "FILE", "load a BIN or RIM tape and set the PC to its start address"),
    ("attach", "[-r] UNIT FILE", "put a medium in a drive; -r or FILE,ro = write locked"),
    ("detach", "UNIT", "write a medium back and take it out"),
    ("show", "[WHAT]", "devices, media, lines, breakpoints; without WHAT an overview"),
    ("set", "WHAT VALUE...", "see `help set`"),
    ("save", "", "write all changed media back now"),
    ("do", "FILE", "run the commands of a file"),
    ("help", "[COMMAND]", "this list"),
    ("exit", "", "write changed media back and leave"),
    ("quit", "", "the same"),
    ("exit!", "", "leave without writing back"),
    ("quit!", "", "the same"),
];

const SET: &str = "\
  set speed N|max            1 = the real speed
  set model 8i|8e            processor
  set eae on|off             extended arithmetic element
  set memory 4..32           K words
  set UNIT locked|writable   write lock of a drive, e.g. set rk0 locked
  set line N baud N          speed of a line; 0 = console; 110 = Teletype
  set line N tty MODE        ksr = upper case with mark parity, mark, 7b, 8b
  set line N telnet [ADDR:]PORT
  set telnet [ADDR:]PORT     console and lines 1-4 on five ports from here on
  set panel on|off           front panel in this terminal; F2 = keyboard to and from it
  set panel telnet [ADDR:]PORT   the panel alone, for a second window
  set panel WORDS            true 256 16 mono, circle block ascii, auto full compact, calm
";

const REGISTERS: [&str; 14] = ["pc", "ac", "l", "mq", "sc", "ir", "ma", "mb", "df", "if", "ib", "sf", "ion", "sr"];

/// Address and word, or a range
type Range = (u16, u16);

impl Session {
    /// Run a command of somebody in the directory `dir`.
    pub fn command_from(&mut self, line: &str, dir: PathBuf, out: &mut String) -> Result<(), String> {
        let old = self.dir.replace(dir);
        let r = self.command(line, out);
        self.dir = old;
        r
    }

    /// Run a command. Text goes to `out`, also if it fails later. The machine is not
    /// waited for.
    pub fn command(&mut self, line: &str, out: &mut String) -> Result<(), String> {
        let (word, arg) = split(line);
        if word.is_empty() || word.starts_with([';', '#']) {
            return Ok(());
        }
        let lower = word.to_lowercase();
        let Some((name, usage, _)) = COMMANDS.iter().find(|c| c.0.starts_with(&lower)) else {
            return Err(format!("{word}: no such command, see `help`"));
        };
        let optional = usage.is_empty() || usage.starts_with('[') && *name != "attach";
        if arg.is_empty() && !optional || !arg.is_empty() && usage.is_empty() {
            return Err(format!("usage: {name} {usage}").trim_end().to_string());
        }
        if self.m.running && ["continue", "run", "go", "step", "load"].contains(name) {
            return Err(format!("{name}: the machine is running, `stop` it first"));
        }
        match *name {
            "continue" => self.m.running = true,
            "run" | "go" => {
                let start = if arg.is_empty() { self.m.pc15() } else { parse_octal(arg, 0o77777)? };
                if *name == "run" { self.m.reset(start) } else { self.set_pc(start) }
                self.m.running = true;
            }
            "step" => self.step(arg, out)?,
            "stop" => self.halt(),
            "boot" => {
                let (kind, unit) = drive(arg)?;
                self.m.boot(kind, unit).map_err(|e| format!("{arg}: {e}"))?;
            }
            "break" => {
                let a = parse_octal(arg, 0o77777)?;
                if !self.breaks.contains(&a) {
                    self.breaks.push(a);
                }
            }
            "nobreak" if arg.is_empty() => self.breaks.clear(),
            "nobreak" => {
                let a = parse_octal(arg, 0o77777)?;
                let n = self.breaks.len();
                self.breaks.retain(|b| *b != a);
                if self.breaks.len() == n {
                    return Err(format!("{a:05o}: no breakpoint there"));
                }
            }
            "examine" => self.examine(arg, out)?,
            "list" => self.memory(range(arg, 15)?, true, out),
            "regs" => *out += &format!("{}\nnext {}\n", self.registers(), self.next_instruction()),
            "deposit" => self.deposit(arg)?,
            "load" => {
                let tape = std::fs::read(self.path(arg)).map_err(|e| format!("{arg}: {e}"))?;
                let start = self.m.load_bin(&tape).map_err(|e| format!("{arg}: {e}"))?;
                self.m.reset(start);
                *out += &format!("loaded, start address {start:05o}\n");
            }
            "attach" => self.attach(arg, out)?,
            "detach" => {
                let (kind, unit) = drive(arg)?;
                if !self.m.io.status(kind, unit, self.m.now).loaded {
                    return Err(format!("{arg}: nothing in it"));
                }
                self.settle();
                self.drives.unmount(&mut self.m, kind, unit)?;
            }
            "show" => self.show(arg, out)?,
            "set" => self.set(arg, out)?,
            "save" => self.save(out)?,
            "do" => self.command_file(&self.path(arg), out)?,
            "exit" | "quit" => {
                // stay if something could not be written
                self.save(out).map_err(|e| format!("not saved: {e}\n`{name}!` leaves anyway"))?;
                self.quit = true;
            }
            "exit!" | "quit!" => {
                self.settle();
                self.discard();
                self.quit = true;
            }
            _ => help(arg, out)?,
        }
        Ok(())
    }

    /// Run the commands of a file. Names in it are relative to its directory.
    pub fn command_file(&mut self, file: &Path, out: &mut String) -> Result<(), String> {
        let at = file.display();
        let bytes = std::fs::read(file).map_err(|e| format!("{at}: {e}"))?;
        let text = String::from_utf8(bytes).ok().filter(|t| !t.contains('\0')).ok_or(format!("{at}: not a text file"))?;
        if self.nested >= 5 {
            return Err(format!("{at}: `do` is nested too deeply"));
        }
        let dir = std::path::absolute(file).ok().and_then(|p| p.parent().map(Path::to_path_buf)).unwrap_or_default();
        self.nested += 1;
        let mut r = Ok(());
        for (n, line) in text.lines().enumerate() {
            r = self.command_from(line, dir.clone(), out).map_err(|e| format!("{at}:{}: {e}", n + 1));
            if r.is_err() || self.quit {
                break;
            }
        }
        self.nested -= 1;
        r
    }

    /// The shell does not see the commands, so `~/` is expanded here.
    fn path(&self, s: &str) -> PathBuf {
        let p = match (s.strip_prefix("~/"), std::env::var_os("HOME")) {
            (Some(rest), Some(h)) => Path::new(&h).join(rest),
            _ => s.into(),
        };
        match &self.dir {
            Some(d) => d.join(p),
            None => p,
        }
    }

    // ---- processor
    pub fn registers(&self) -> String {
        let (c, m) = (&self.m.cpu, &self.m);
        let mut s = format!("PC {:05o}  L {}  AC {:04o}  MQ {:04o}  SC {:02o}  DF {}", m.pc15(), c.lac >> 12, c.lac & 0o7777,
            c.mq, c.sc, c.df);
        if c.ib != c.ifl {
            s += &format!("  IB {}", c.ib);
        }
        let flags = [(c.ion, "ION"), (c.ii, "inhibit"), (c.uf, "user"), (c.mode_b, "EAE-B"), (c.gt, "GT"), (m.io.irq, "IRQ")];
        for (_, name) in flags.iter().filter(|f| f.0) {
            s += &format!("  {name}");
        }
        s
    }

    fn set_pc(&mut self, a: u16) {
        let c = &mut self.m.cpu;
        c.pc = a & 0o7777;
        c.ifl = (a >> 12) as u8;
        c.ib = c.ifl;
        c.pending = None;
    }

    fn step(&mut self, arg: &str, out: &mut String) -> Result<(), String> {
        let n: u32 = if arg.is_empty() { 1 } else { arg.parse().map_err(|_| format!("{arg}: not a number"))? };
        for i in 0..n {
            let at = self.next_instruction();
            self.m.running = true;
            self.m.step();
            let halted = !std::mem::take(&mut self.m.running);
            if i < 1000 {
                *out += &format!("{at:36} {}\n", self.registers());
            }
            if halted || self.stop.load(Ordering::Relaxed) {
                break;
            }
        }
        if n > 1000 {
            *out += &format!("... now {}\n", self.registers());
        }
        if self.console_here {
            let text = self.tty[0].printed(self.m.io.take_output(0));
            if !text.is_empty() {
                *out += &format!("printed: {:?}\n", String::from_utf8_lossy(&text));
            }
        }
        Ok(())
    }

    fn register(&self, name: &str) -> Option<String> {
        let (m, c) = (&self.m, &self.m.cpu);
        Some(match name {
            "pc" => format!("{:05o}", m.pc15()),
            "ac" => format!("{:04o}", c.lac & 0o7777),
            "l" => format!("{}", c.lac >> 12),
            "mq" => format!("{:04o}", c.mq),
            "sc" => format!("{:02o}", c.sc),
            "ir" => format!("{:04o}", c.ir),
            "ma" => format!("{:05o}", c.ma),
            "mb" => format!("{:04o}", c.mb),
            "df" => c.df.to_string(),
            "if" => c.ifl.to_string(),
            "ib" => c.ib.to_string(),
            "sf" => format!("{:03o}", c.sf),
            "ion" => (c.ion as u8).to_string(),
            "sr" => format!("{:04o}", m.sr),
            _ => return None,
        })
    }

    fn examine(&self, arg: &str, out: &mut String) -> Result<(), String> {
        let mut code = false;
        if arg.is_empty() {
            *out += &format!("{}\n", self.registers());
        }
        for w in arg.split([' ', ',']).filter(|w| !w.is_empty()) {
            if w == "-m" {
                code = true;
            } else if let Some(v) = self.register(&w.to_lowercase()) {
                *out += &format!("{} {v}\n", w.to_uppercase());
            } else {
                self.memory(range(w, 0)?, code, out);
            }
        }
        Ok(())
    }

    fn memory(&self, (from, to): Range, code: bool, out: &mut String) {
        if code {
            for a in from..=to {
                let w = self.m.read(a);
                *out += &format!("{a:05o}  {w:04o}  {}\n", disasm(a & 0o7777, w));
            }
            return;
        }
        for a in (from..=to).step_by(8) {
            let line: String = (a..=to.min(a + 7)).map(|a| format!(" {:04o}", self.m.read(a))).collect();
            *out += &format!("{a:05o} {line}\n");
        }
    }

    fn deposit(&mut self, arg: &str) -> Result<(), String> {
        let (what, words) = split(arg);
        let words: Vec<&str> = words.split_whitespace().collect();
        let usage = "usage: deposit ADDR WORD..., ADDR-ADDR WORD, or REGISTER VALUE";
        let first = *words.first().ok_or(usage)?;
        let name = what.to_lowercase();
        if REGISTERS.contains(&name.as_str()) {
            if words.len() > 1 {
                return Err(usage.into());
            }
            let v = |max| parse_octal(first, max);
            let c = &mut self.m.cpu;
            match name.as_str() {
                "pc" => {
                    let a = v(0o77777)?;
                    self.set_pc(a);
                }
                "ac" => c.lac = c.lac & 0o10000 | v(0o7777)?,
                "l" => c.lac = c.lac & 0o7777 | v(1)? << 12,
                "mq" => c.mq = v(0o7777)?,
                "sc" => c.sc = v(0o37)? as u8,
                "df" => c.df = v(7)? as u8,
                "if" => (c.ifl, c.ib) = (v(7)? as u8, v(7)? as u8),
                "ion" => c.ion = v(1)? != 0,
                "sr" => self.m.sr = v(0o7777)?,
                _ => return Err(format!("{what}: cannot be set")),
            }
            return Ok(());
        }
        let (from, to) = range(what, 0)?;
        let words = words.into_iter().map(|w| parse_octal(w, 0o7777)).collect::<Result<Vec<_>, _>>()?;
        if what.contains('-') {
            if words.len() > 1 {
                return Err(usage.into());
            }
            (from..=to).for_each(|a| self.m.write(a, words[0]));
        } else if from as usize + words.len() > WORDS {
            return Err("beyond the end of memory".into());
        } else {
            (from..).zip(words).for_each(|(a, w)| self.m.write(a, w));
        }
        Ok(())
    }

    // ---- media
    fn attach(&mut self, arg: &str, out: &mut String) -> Result<(), String> {
        let (locked, arg) = match arg.strip_prefix("-r ") {
            Some(rest) => (true, rest.trim()),
            None => (false, arg),
        };
        let (unit, file) = split(arg);
        let (kind, n) = drive(unit)?;
        if file.is_empty() {
            return Err("usage: attach [-r] UNIT FILE".into());
        }
        let mut spec = MediaSpec::new(kind, n, file);
        spec.path = self.path(spec.path.to_str().unwrap_or(file));
        spec.read_only |= locked;
        self.mount(&spec, out)
    }

    fn mount(&mut self, spec: &MediaSpec, out: &mut String) -> Result<(), String> {
        let (kind, n) = (spec.kind, spec.unit);
        let new = !spec.path.exists();
        self.settle();
        self.drives.mount(&mut self.m, spec)?;
        let unit = unit_name(kind, n);
        if new {
            *out += &format!("{unit}: new blank medium\n");
        } else if !spec.read_only && self.drives.get(kind, n).is_some_and(|s| s.read_only) {
            *out += &format!("{unit}: write locked, no permission to write {}\n", spec.path.display());
        }
        if self.discard {
            self.drives.forget(kind, n);
        }
        Ok(())
    }

    fn set_lock(&mut self, (kind, unit): (MediaKind, usize), locked: bool, out: &mut String) -> Result<(), String> {
        let name = unit_name(kind, unit);
        let s = self.m.io.status(kind, unit, self.m.now);
        if !s.loaded || matches!(kind, MediaKind::Reader | MediaKind::Punch) {
            return Err(format!("{name}: no medium with a write lock in it"));
        }
        if s.active || s.motion != 0 {
            return Err(format!("{name}: the drive is busy"));
        }
        if let Some(spec) = self.drives.get(kind, unit) {
            let spec = MediaSpec { read_only: locked, ..spec.clone() };
            return self.mount(&spec, out);
        }
        let image = self.m.io.image(kind, unit).ok_or(format!("{name}: empty"))?;
        self.m.io.attach(kind, unit, image, locked, self.m.now).map_err(|e| format!("{name}: {e}"))
    }

    // ---- show and set
    fn show(&mut self, arg: &str, out: &mut String) -> Result<(), String> {
        let all = arg.is_empty();
        let is = |name: &str| all || name.starts_with(&arg.to_lowercase());
        let before = out.len();
        if all {
            let speed = self.pacer.speed();
            *out += &format!("PDP-8/{:?}, {} K words, {}, speed {}\n", self.m.model, self.m.mem_words / 1024,
                if self.m.eae { "EAE" } else { "no EAE" }, if speed.is_infinite() { "max".into() } else { speed.to_string() });
            *out += &format!("{} {}, {} s of its own time\n", if self.m.running { "running at" } else { "halted before" },
                self.next_instruction(), self.m.now / TICKS_PER_SEC);
        }
        if is("lines") {
            for l in 0..LINES {
                let rate = TICKS_PER_SEC as f64 / self.m.io.lines[l].char_time.max(1) as f64;
                let name = telnet::line_name(l);
                *out += &format!("{name:8} {rate:.0} characters/s, tty {}\n", self.tty[l].name());
            }
            for d in self.descriptions() {
                *out += &format!("{d}\n");
            }
        }
        let devices = !all && is("devices");
        if devices || is("media") {
            let mut any = false;
            for (kind, unit) in units() {
                let s = self.m.io.status(kind, unit, self.m.now);
                if !s.loaded && !devices {
                    continue;
                }
                any = true;
                let file = match self.drives.get(kind, unit) {
                    Some(d) => d.path.display().to_string(),
                    None => if s.loaded { "(not saved to a file)" } else { "empty" }.into(),
                };
                let flags = [(s.write_locked && s.loaded, "write locked"), (s.dirty, "changed"), (s.active, "busy")];
                let flags: String = flags.iter().filter(|f| f.0).map(|f| format!("  {}", f.1)).collect();
                *out += &format!("{:4} {file}{flags}\n", unit_name(kind, unit));
            }
            if !any {
                *out += "All drives are empty.\n";
            }
        }
        if is("breakpoints") && !(all && self.breaks.is_empty()) {
            let list: String = self.breaks.iter().map(|b| format!(" {b:05o}")).collect();
            *out += &format!("breakpoints:{}\n", if list.is_empty() { " none" } else { &list });
        }
        if out.len() == before { Err(format!("{arg}: there are devices, media, lines, breakpoints")) } else { Ok(()) }
    }

    fn set(&mut self, arg: &str, out: &mut String) -> Result<(), String> {
        let words: Vec<&str> = arg.split_whitespace().collect();
        let on = |v: &str| match v {
            "on" => Ok(true),
            "off" => Ok(false),
            _ => Err(format!("{v}: not on or off")),
        };
        match words[..] {
            ["speed", v] => self.pacer.set_speed(parse_speed(v)?),
            ["model", v] => self.m.model = match v.to_lowercase().as_str() {
                "8i" => Model::I,
                "8e" => Model::E,
                _ => return Err(format!("{v}: not 8i or 8e")),
            },
            ["eae", v] => self.m.eae = on(v)?,
            ["memory", v] => {
                let k: Option<usize> = v.trim_end_matches(['k', 'K']).parse().ok().filter(|k| (4..=32).contains(k) && k % 4 == 0);
                self.m.mem_words = k.ok_or(format!("{v}: not 4, 8, ... 32"))? * 1024;
            }
            ["telnet", v] => {
                let a = telnet::address(v)?;
                for line in 0..LINES {
                    let port = if a.port() == 0 { 0 } else { a.port().checked_add(line as u16).ok_or("the port is too high")? };
                    telnet::open(self, line, (a.ip(), port).into(), out)?;
                }
            }
            ["panel", "telnet", v] => {
                let words = self.panel_words.clone();
                panel::open(self, telnet::address(v)?, &words, out)?;
            }
            ["panel", "off"] => {
                self.panel = None;
                self.tell_state(self.told_running());
            }
            ["panel", ref words @ ..] if !words.is_empty() => {
                let on = words == ["on"];
                if !on {
                    panel::options(&words.join(" "))?;
                    self.panel_words = words.join(" ");
                }
                if on && !self.has_terminal {
                    return Err("there is no terminal here; see `set panel telnet`".into());
                }
                if on || self.panel.is_some() {
                    self.panel = Some(panel::options(&self.panel_words)?);
                    self.tell_state(self.told_running());
                }
            }
            ["line", n, what, v] => {
                let n: usize = n.parse().ok().filter(|n| *n < LINES).ok_or(format!("{n}: not a line, 0 to 4"))?;
                match what {
                    "baud" => {
                        let baud = parse_baud(v)?;
                        self.m.io.lines[n].char_time = char_time(baud);
                    }
                    "tty" => self.tty[n] = Tty::parse(v)?,
                    "telnet" => telnet::open(self, n, telnet::address(v)?, out)?,
                    _ => return Err(format!("{what}: not baud, tty or telnet")),
                }
            }
            [unit, v @ ("locked" | "writable")] => self.set_lock(drive(unit)?, v == "locked", out)?,
            _ => return Err(format!("the possible settings are\n{}", SET.trim_end())),
        }
        Ok(())
    }
}

fn help(arg: &str, out: &mut String) -> Result<(), String> {
    let lower = arg.to_lowercase();
    if lower == "set" {
        *out += SET;
        return Ok(());
    }
    if !lower.is_empty() {
        let c = COMMANDS.iter().find(|c| c.0.starts_with(&lower)).ok_or(format!("{arg}: no such command"))?;
        *out += &format!("{} {}: {}\n", c.0, c.1, c.2);
        return Ok(());
    }
    for (name, usage, text) in COMMANDS {
        *out += &format!("  {:23} {text}\n", format!("{name} {usage}"));
    }
    *out += "\
Numbers are octal, addresses have up to 5 digits with the field first.
Units: dt0-7 rk0-3 rx0-1 rf ptr ptp.
Commands can be shortened: c, s 5, e 200-207, a dt1 work.tu56, q
";
    Ok(())
}

pub fn parse_baud(s: &str) -> Result<u32, String> {
    s.parse().ok().filter(|n| (1..=1_000_000).contains(n)).ok_or(format!("{s}: not a number from 1 to 1000000"))
}

/// First word and the rest
fn split(s: &str) -> (&str, &str) {
    let s = s.trim();
    let (a, b) = s.split_once(char::is_whitespace).unwrap_or((s, ""));
    (a, b.trim())
}

fn drive(s: &str) -> Result<(MediaKind, usize), String> {
    parse_unit(&s.to_lowercase()).ok_or(format!("{s}: no such drive; there are dt0-7, rk0-3, rx0-1, rf, ptr, ptp"))
}

/// `ADDR` or `ADDR-ADDR`; a single address stands for `more` additional words.
fn range(s: &str, more: u16) -> Result<Range, String> {
    let (a, b) = match s.split_once('-') {
        Some((a, b)) => (parse_octal(a.trim(), 0o77777)?, parse_octal(b.trim(), 0o77777)?),
        None => {
            let a = parse_octal(s, 0o77777)?;
            (a, (a + more).min(0o77777))
        }
    };
    if a <= b { Ok((a, b)) } else { Err(format!("{s}: the second address is lower")) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::remote::Handle;
    use rusty8_core::Machine;
    use rusty8_host::Drives;

    #[test]
    fn abbreviations() {
        let first = |s: &str| COMMANDS.iter().find(|c| c.0.starts_with(s)).unwrap().0;
        for (short, name) in [("c", "continue"), ("s", "step"), ("sto", "stop"), ("b", "boot"), ("br", "break"), ("d", "deposit"),
            ("e", "examine"), ("ex", "examine"), ("exi", "exit"), ("l", "list"), ("lo", "load"), ("r", "run"), ("g", "go"),
            ("a", "attach"), ("det", "detach"), ("sh", "show"), ("q", "quit"), ("do", "do"), ("h", "help")] {
            assert_eq!(first(short), name, "{short}");
        }
        // every name reaches itself
        assert!(COMMANDS.iter().all(|c| first(c.0) == c.0));
    }

    #[test]
    fn processor_commands() {
        let (h, _jobs) = Handle::new();
        let mut s = Session::new(Machine::new(Model::E), Drives::default(), 1.0, rusty8_host::catch_signals(), h);
        let mut run = |line: &str| {
            let mut out = String::new();
            s.command(line, &mut out).map(|()| out)
        };
        for ok in ["d 200 7001 2345 5200", "d 300-310 1111", "D AC 7777", "d pc 10200", "d sr 1234", "set memory 8", "set model 8i",
            "set line 1 baud 110", "set line 1 tty 8b", "break 201", "; comment", "", "set eae off", "d 77777 1"] {
            assert_eq!(run(ok).as_deref(), Ok(""), "{ok}");
        }
        assert_eq!(run("e 200-202 pc,ac 307-311").unwrap(), "00200  7001 2345 5200\nPC 10200\nAC 7777\n00307  1111 1111 0000\n");
        assert_eq!(run("e -m 200").unwrap(), "00200  7001  IAC\n");
        assert_eq!(run("e 77777").unwrap(), "77777  0000\n"); // no memory there
        assert!(run("show").unwrap().contains("PDP-8/I, 8 K words, no EAE, speed 1\n"));
        assert!(run("show l").unwrap().contains("line 1   10 characters/s, tty 8b\n"));
        assert_eq!(run("show b").unwrap(), "breakpoints: 00201\n");
        for bad in ["d 8 1", "d 200", "d 300-310 1 2", "d ir 5", "d ac 10000", "d 77777 1 2", "e 300-200", "e xx", "nobreak 5",
            "set", "set speed x", "set memory 5", "set rk0 locked", "set line 5 baud 110", "attach rk0", "attach rk9 x", "boot ptp",
            "detach rk0", "regs 1", "show nothing", "do /", "help xyz"] {
            assert!(run(bad).is_err(), "{bad}");
        }
        assert!(run("go").is_ok());
        assert!(run("step").unwrap_err().contains("running"));
        assert!(run("stop").is_ok());
    }

    #[test]
    fn breakpoints() {
        let (h, _jobs) = Handle::new();
        let mut s = Session::new(Machine::new(Model::E), Drives::default(), 1.0, rusty8_host::catch_signals(), h);
        for (i, w) in [0o7001, 0o7001, 0o5200].into_iter().enumerate() {
            s.m.write(0o200 + i as u16, w);
        }
        s.command("break 202", &mut String::new()).unwrap();
        s.command("run 200", &mut String::new()).unwrap();
        for ac in [2, 4] {
            s.m.running = true;
            crate::session::go(&mut s.m, u64::MAX, false, &s.breaks, &mut s.why);
            assert_eq!((s.m.running, s.m.pc15(), s.m.cpu.lac, s.why), (false, 0o202, ac, Some("Breakpoint at")));
        }
    }
}
