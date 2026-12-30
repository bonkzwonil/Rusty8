//! Helpers of the disk tests: a machine with a terminal that types and waits for answers.
//! The systems tested are DEC software and not part of this repository. A test whose files
//! are missing prints a message (seen with --nocapture) and passes.
#![allow(dead_code)]

use rusty8_core::{io, Machine, MediaKind, Model, TICKS_PER_SEC};
use std::path::PathBuf;

/// `web/media/...` is in this project (./mk fetch), everything else under the home directory.
pub fn home(path: &str) -> PathBuf {
    if path.starts_with("web/") {
        return PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..").join(path);
    }
    PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(path)
}

/// Contents of files, or None with a message.
pub fn load<const N: usize>(paths: [&str; N]) -> Option<[Vec<u8>; N]> {
    let mut out = [const { Vec::new() }; N];
    for (o, p) in out.iter_mut().zip(paths) {
        match std::fs::read(home(p)) {
            Ok(v) => *o = v,
            Err(e) => {
                eprintln!("SKIPPED: {p}: {e}");
                return None;
            }
        }
    }
    Some(out)
}

pub struct Pdp8 {
    pub m: Machine,
    /// Everything printed so far, per line
    pub log: Vec<String>,
}

impl Pdp8 {
    pub fn new(eae: bool) -> Self {
        let mut m = Machine::new(Model::E);
        m.eae = eae;
        Pdp8 { m, log: vec![String::new(); io::LINES] }
    }

    pub fn attach(&mut self, kind: MediaKind, unit: usize, image: &[u8]) {
        self.m.io.attach(kind, unit, image.to_vec(), false, self.m.now).unwrap();
    }

    pub fn image(&self, kind: MediaKind, unit: usize) -> Vec<u8> {
        self.m.io.image(kind, unit).unwrap()
    }

    pub fn boot(&mut self, kind: MediaKind, unit: usize) -> String {
        let (start, code) = match kind {
            MediaKind::Rk05 => io::rk8e::bootstrap(unit),
            MediaKind::Rx01 => io::rx8e::bootstrap(unit),
            _ => io::rf08::bootstrap(unit),
        }
        .unwrap();
        for (a, w) in code {
            self.m.write(a, w);
        }
        self.start(start);
        self.wait(0, &["\n."], 30)
    }

    pub fn start(&mut self, pc: u16) {
        self.m.reset(pc);
        self.m.io.refresh();
        self.m.running = true;
    }

    fn collect(&mut self) {
        for (i, log) in self.log.iter_mut().enumerate() {
            log.extend(self.m.io.take_output(i).iter().map(|b| (b & 0x7f) as char).filter(|&c| c != '\0'));
        }
    }

    /// Run for a time in milliseconds.
    pub fn run_ms(&mut self, ms: u64) {
        self.m.run_until(self.m.now + ms * TICKS_PER_SEC / 1000);
        self.collect();
    }

    /// Run until the line has been quiet for 60 ms after one of the texts.
    /// Returns what was printed.
    pub fn wait(&mut self, line: usize, until: &[&str], seconds: u64) -> String {
        let from = self.log[line].len();
        self.wait_from(line, from, until, seconds)
    }

    fn wait_from(&mut self, line: usize, from: usize, until: &[&str], seconds: u64) -> String {
        let end = self.m.now + seconds * TICKS_PER_SEC;
        let mut quiet = 0;
        while self.m.now < end && self.m.running {
            let n = self.log[line].len();
            self.run_ms(20);
            quiet = if self.log[line].len() == n { quiet + 1 } else { 0 };
            let new = self.log[line][from..].trim_end_matches(' ');
            if quiet >= 3 && until.iter().any(|u| new.ends_with(u)) {
                return self.log[line][from..].to_string();
            }
        }
        panic!(
            "line {line}: no {until:?} within {seconds} s, PC {:05o}, running {}, output:\n{}",
            self.m.pc15(),
            self.m.running,
            self.log[line]
        );
    }

    pub fn send(&mut self, line: usize, text: &str, until: &[&str], seconds: u64) -> String {
        let from = self.log[line].len();
        self.m.io.type_bytes(line, &text.bytes().map(|b| b | 0x80).collect::<Vec<_>>(), self.m.now);
        self.wait_from(line, from, until, seconds)
    }

    /// An OS/8 monitor command.
    pub fn cmd(&mut self, text: &str) -> String {
        self.send(0, &format!("{text}\r"), &["\n."], 300)
    }

    /// A line for a program that prompts with an asterisk.
    pub fn star(&mut self, text: &str) -> String {
        self.send(0, &format!("{text}\r"), &["*"], 300)
    }
}

/// Name and contents of all files on the first half (RKA) of an OS/8 RK05 image.
pub fn os8_files(rk05: &[u8]) -> Vec<(String, Vec<u16>)> {
    let w: Vec<u16> = rk05.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect();
    let sixbit = |c: u16| match c & 0o77 {
        0 => ' ',
        c if c < 0o40 => (c as u8 + 0o100) as char,
        c => c as u8 as char,
    };
    let mut files = Vec::new();
    let mut segment = 1;
    while segment != 0 {
        // entry count, first block, next segment, tentative file, extra words; then entries
        let s = &w[segment * 256..][..256];
        let (entries, mut block, extra) = (4096 - s[0] as usize, s[1] as usize, (4096 - s[4] as usize) & 0o7777);
        let mut i = 5;
        for _ in 0..entries {
            let name: String = if s[i] == 0 {
                i += 1; // a hole
                String::new()
            } else {
                i += 4 + extra;
                s[i - 4 - extra..][..4].iter().flat_map(|&c| [sixbit(c >> 6), sixbit(c)]).collect()
            };
            let len = (4096 - s[i] as usize) & 0o7777;
            i += 1;
            if !name.is_empty() {
                files.push((name, w[block * 256..(block + len) * 256].to_vec()));
            }
            block += len;
        }
        segment = s[2] as usize;
    }
    files
}
