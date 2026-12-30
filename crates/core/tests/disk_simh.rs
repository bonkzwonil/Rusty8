//! The same random transfers on this machine and on simh-pdp8: memory, status words and
//! disk images must agree. Skipped with a message if simh-pdp8 is not on the PATH.
mod disk_common;
use disk_common::Pdp8;
use rusty8_core::MediaKind::{self, Rf08, Rk05, Rx01};
use std::fmt::Write;
use std::process::Command;

/// Words of the program table; results and buffers
const LIST: u16 = 0o1000;
const RESULTS: u16 = 0o6000;

struct Random(u64);

impl Random {
    fn next(&mut self, below: u32) -> u16 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 20) % below as u64) as u16
    }

    fn pick(&mut self, from: &[u16]) -> u16 {
        from[self.next(from.len() as u32) as usize]
    }
}

struct Job<'a> {
    kind: MediaKind,
    start: u16,
    code: &'a [u16],
    /// More locations of field 0
    vars: &'a [(u16, u16)],
    /// Table read through auto-index 10
    list: Vec<u16>,
    count: u16,
    images: Vec<Vec<u8>>,
}

/// Random contents of fields 1-7.
fn buffers(r: &mut Random) -> Vec<(u16, u16)> {
    (0o10000..0o100000u32).map(|a| (a as u16, r.next(4096))).collect()
}

fn compare(job: Job, r: &mut Random) {
    let mut mem = buffers(r);
    mem.extend([(0o10, LIST - 1), (0o11, RESULTS - 1), (0o20, (4096 - job.count) & 0o7777)]);
    mem.extend(job.vars);
    mem.extend((job.start..).zip(job.code.iter().copied()));
    mem.extend((LIST..).zip(job.list.iter().copied()));
    assert!(job.list.len() < (RESULTS - LIST) as usize);

    let (name, dev) = match job.kind {
        Rk05 => ("rk", "rk"),
        Rx01 => ("rx", "rx"),
        _ => ("rf", "rf"),
    };
    let dir = std::env::temp_dir().join(format!("rusty8-simh-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut script = format!("set cpu 32k\nset df disabled\nset {dev} enabled\n");
    for (i, image) in job.images.iter().enumerate() {
        let unit = if job.kind == Rf08 { String::new() } else { i.to_string() };
        std::fs::write(dir.join(format!("disk{i}")), image).unwrap();
        writeln!(script, "attach {dev}{unit} disk{i}").unwrap();
    }
    for (a, w) in &mem {
        writeln!(script, "dep {a:o} {w:o}").unwrap();
    }
    writeln!(script, "run {:o}\nex 0-77777\ndetach all\nquit", job.start).unwrap();
    std::fs::write(dir.join("script"), script).unwrap();
    let out = match Command::new("simh-pdp8").arg("script").current_dir(&dir).output() {
        Ok(o) => String::from_utf8_lossy(&o.stdout).into_owned(),
        Err(e) => {
            eprintln!("SKIPPED: simh-pdp8: {e}");
            std::fs::remove_dir_all(&dir).unwrap();
            return;
        }
    };
    assert!(out.contains("HALT instruction"), "{}", &out[..out.len().min(2000)]);

    let mut p = Pdp8::new(true);
    for (i, image) in job.images.iter().enumerate() {
        p.attach(job.kind, i, image);
    }
    for (a, w) in &mem {
        p.m.write(*a, *w);
    }
    p.start(job.start);
    p.run_ms(100_000);
    assert!(!p.m.running, "{name}: still running at {:05o}", p.m.pc15());

    let mut seen = 0;
    for line in out.lines() {
        let Some((a, w)) = line.split_once(':') else { continue };
        let (Ok(a), Ok(w)) = (u16::from_str_radix(a.trim(), 8), u16::from_str_radix(w.trim(), 8)) else { continue };
        assert_eq!(p.m.read(a), w, "{name}: memory at {a:05o} (left: ours, right: SIMH; octal {:04o} {w:04o})", p.m.read(a));
        seen += 1;
    }
    assert_eq!(seen, 32768);
    for i in 0..job.images.len() {
        let simh = std::fs::read(dir.join(format!("disk{i}"))).unwrap();
        assert!(p.image(job.kind, i) == simh, "{name}: disk {i} differs");
        assert!(simh != job.images[i], "{name}: nothing was written to disk {i}");
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

fn words(r: &mut Random, n: usize) -> Vec<u8> {
    (0..n).flat_map(|_| r.next(4096).to_le_bytes()).collect()
}

#[test]
fn rk8e() {
    let r = &mut Random(0x1234_5678_9abc);
    // CLA CLL; TAD I 10; DLCA; TAD I 10; DLDC; TAD I 10; DLAG; DSKP; JMP .-1; DRST;
    // DCA I 11; ISZ 20; JMP 200; HLT
    let code = [
        0o7300, 0o1410, 0o6744, 0o1410, 0o6746, 0o1410, 0o6743, 0o6741, 0o5207, 0o6745, 0o3411, 0o2020, 0o5200, 0o7402,
    ];
    let count = 300;
    let mut list = Vec::new();
    for _ in 0..count {
        let func = r.pick(&[0, 1, 4, 5]) << 9;
        let field = (1 + r.next(7)) << 3;
        // two drives, few cylinders, so that written blocks are read again; some do not exist
        let (high, da) = (r.next(2), r.pick(&[0, 0o40, 0o2240, 0o2300, 0o7740]) + r.next(32));
        list.extend([r.next(4096), func | r.next(2) << 6 | field | r.next(2) << 1 | high, da]);
    }
    let images = vec![words(r, 831_488 * 2), words(r, 831_488 * 2)];
    compare(Job { kind: Rk05, start: 0o200, code: &code, vars: &[], list, count, images }, r);
}

#[test]
fn rx8e() {
    let r = &mut Random(0xfeed_beef);
    let mut code = vec![0; 0o75];
    let mut at = |a: usize, w: &[u16]| code[a - 0o176..][..w.len()].copy_from_slice(w);
    // wait for the end of the initialization
    at(0o176, &[0o6755, 0o5176]);
    // routine address to 21, command to LCD, JMP I 21
    at(0o200, &[0o7300, 0o1410, 0o3021, 0o1410, 0o6751, 0o5421]);
    // fill: CDF 10; STR; JMP 217; TAD I 12; XDR; CLA; JMP 211; SDN; JMP 211; JMP 260
    at(0o210, &[0o6211, 0o6753, 0o5217, 0o1412, 0o6752, 0o7200, 0o5211, 0o6755, 0o5211, 0o5260]);
    // empty: CDF 10; STR; JMP 236; XDR; DCA I 13; JMP 231; SDN; JMP 231; JMP 260
    at(0o230, &[0o6211, 0o6753, 0o5236, 0o6752, 0o3413, 0o5231, 0o6755, 0o5231, 0o5260]);
    // sector and track: twice STR; JMP .-1; TAD I 10; XDR; CLA. Then SDN; JMP .-1; JMP 260
    at(0o241, &[0o6753, 0o5241, 0o1410, 0o6752, 0o7200, 0o6753, 0o5246, 0o1410, 0o6752, 0o7200, 0o6755, 0o5253, 0o5260]);
    // status and error flag: CDF 0; CLA; XDR; DCA I 11; SER; SKP; IAC; DCA I 11; ISZ 20; JMP 200; HLT
    at(0o260, &[0o6201, 0o7200, 0o6752, 0o3411, 0o6754, 0o7410, 0o7001, 0o3411, 0o2020, 0o5200, 0o7402]);
    let count = 400;
    let mut list = Vec::new();
    for _ in 0..count {
        let mode = r.next(2) << 6;
        match r.next(9) {
            0..=2 => list.extend([0o210, mode]),
            3 | 4 => list.extend([0o230, mode | 2]),
            5 => list.extend([0o253, mode | r.pick(&[0o10, 0o12, 0o16])]), // no-op, status, error code
            _ => {
                let func = r.pick(&[2, 3]) << 1;
                let (sector, track) = (r.next(28), r.pick(&[0, 1, 2, 40, 75, 76, 77]));
                list.extend([0o241, mode | func | r.next(2) << 4, sector, track]);
            }
        }
    }
    let images = (0..2).map(|_| (0..256_256).map(|_| r.next(256) as u8).collect()).collect();
    compare(Job { kind: Rx01, start: 0o176, code: &code, vars: &[(0o12, 0), (0o13, 0o3000)], list, count, images }, r);
}

#[test]
fn rf08() {
    let r = &mut Random(0xdead_cafe);
    // CLA CLL; count to 7750; address to 7751; DIML; DXAL; store the IOT at 214; TAD low address;
    // IOT; DFSC; JMP .-1; DIMA; AND 24; DCA I 11; DMAC; DCA I 11; ISZ 20; JMP 200; HLT
    let code = [
        0o7300, 0o1410, 0o3421, 0o1410, 0o3422, 0o1410, 0o6615, 0o1410, 0o6643, 0o1410, 0o3214, 0o1410, 0, 0o6622,
        0o5215, 0o6616, 0o0024, 0o3411, 0o6626, 0o3411, 0o2020, 0o5200, 0o7402,
    ];
    let count = 150;
    let mut list = Vec::new();
    for _ in 0..count {
        let low = r.next(4096);
        list.extend([
            4096 - 1 - r.next(2000),           // word count
            r.next(4096),                      // address
            (1 + r.next(7)) << 3,              // field
            r.pick(&[0, 1, 0o77, 0o77, 0o100]), // one disk ends at 100
            r.pick(&[0o6603, 0o6605]),
            if r.next(2) == 0 { low } else { low | 0o7000 },
        ]);
    }
    // the photocell bit depends on time and is masked
    let vars = [(0o21, 0o7750), (0o22, 0o7751), (0o24, 0o3777)];
    let images = vec![words(r, 262_144)];
    compare(Job { kind: Rf08, start: 0o200, code: &code, vars: &vars, list, count, images }, r);
}
