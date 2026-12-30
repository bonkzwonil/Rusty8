//! A database in OS/8 FORTRAN IV (~/mainframe/pdp8) as a system test: floating point
//! package, EAE, direct access files on RK05, programs on RX01.
//!
//! The long tests are ignored by default. To start them:
//!     ./mk test --release -p rusty8-core --test disk_database -- --ignored --nocapture
mod disk_common;
use disk_common::{home, load, os8_files, Pdp8};
use rusty8_core::MediaKind::{Rk05, Rx01};
use std::process::Command;

const DIR: &str = "mainframe/pdp8";
const F4: &str = "mainframe/pdp8/build/os8f4_rx.dsk";
const OS8: &str = "mainframe/pdp8/build/os8_rx.dsk";
const PROGRAMS: &str = "mainframe/pdp8/build/pdp8db.rx01";
const DISK: &str = "mainframe/pdp8/build/pdp8db.rk05";
const DATA: &str = "mainframe/pdp8/data/data.tsv";
const DB: [&str; 2] = ["RKA0:DB.DA/7", "RKA0:DB.IX/8"];

/// ID, symbol, quantity * 100, price * 100
type Row = (u32, String, i64, i64);

fn rows(tsv: &[u8]) -> Vec<Row> {
    let hundredths = |s: &str| -> i64 {
        let (whole, part) = s.split_once('.').unwrap_or((s, ""));
        format!("{whole}{part:0<2}").parse().unwrap()
    };
    let row = |l: &str| {
        let f: Vec<_> = l.split_whitespace().collect();
        (f[0].parse().unwrap(), f[1].to_string(), hundredths(f[2]), hundredths(f[3]))
    };
    String::from_utf8_lossy(tsv).lines().map(row).collect()
}

/// OS/8 with FORTRAN IV, and room on the system floppy for its temporary files.
fn boot(eae: bool, f4: &[u8], floppy: &[u8], disk: &[u8]) -> Pdp8 {
    let mut p = Pdp8::new(eae);
    p.attach(Rx01, 0, f4);
    p.attach(Rx01, 1, floppy);
    p.attach(Rk05, 0, disk);
    p.boot(Rx01, 0);
    p.cmd("RENAME SYS:PASS2O.SV<SYS:PASS20.SV"); // the kit has a zero there
    p.cmd("DEL SYS:BUILD.SV,SYS:FUTIL.SV,SYS:IDS.SV");
    p
}

/// Start a program with the run time system.
fn frts(p: &mut Pdp8, program: &str, files: &[&str], until: &str) -> String {
    p.send(0, "R FRTS\r", &["*"], 60);
    p.star(program);
    for f in files {
        p.star(f);
    }
    p.send(0, "\x1b", &[until], 3600)
}

fn query(p: &mut Pdp8, rows: &[Row], ids: &[u32]) -> String {
    let from = p.log[0].len();
    frts(p, "RXA1:QUERY.LD", &DB, "ID?");
    for id in ids {
        let out = p.send(0, &format!("{id}\r"), &["ID?"], 60);
        let want = match rows.iter().find(|r| r.0 == *id) {
            Some((_, sym, q, price)) => {
                format!("FOUND{id:8} {sym:6} Q={:9.2} PRC={:9.2}", *q as f64 / 100.0, *price as f64 / 100.0)
            }
            None => format!("NOT FOUND{id:8}"),
        };
        assert!(out.contains(&want), "wanted {want:?}, got {out:?}");
    }
    p.cmd("0");
    p.log[0][from..].to_string()
}

fn append(p: &mut Pdp8, new: &[Row]) {
    frts(p, "RXA1:APPEND.LD", &DB, "NEW ID?");
    for (id, sym, q, price) in new {
        p.send(0, &format!("{id}\r"), &["SYMBOL?"], 60);
        p.send(0, &format!("{sym}\r"), &["QUANTITY*100?"], 60);
        p.send(0, &format!("{q}\r"), &["PRICE*100?"], 60);
        let out = p.send(0, &format!("{price}\r"), &["NEW ID?"], 60);
        assert!(!out.contains("REJECTED"), "{out}");
    }
    p.cmd("0");
}

/// Compare every row and the index with tools/check.py of the database project.
fn check(p: &Pdp8, name: &str, new: &[Row]) {
    let image = std::env::temp_dir().join(format!("rusty8-{}-{name}.rk05", std::process::id()));
    std::fs::write(&image, p.image(Rk05, 0)).unwrap();
    let r = Command::new("python3")
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .arg(home(DIR).join("tools/check.py"))
        .arg(&image)
        .arg(home(DATA))
        .args(new.iter().map(|(i, s, q, p)| format!("{i},{s},{q},{p}")))
        .output();
    std::fs::remove_file(&image).unwrap();
    match r {
        Ok(o) => {
            println!("check.py: {}", String::from_utf8_lossy(&o.stdout));
            assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        }
        Err(e) => eprintln!("check.py not run, no python3: {e}"),
    }
}

/// Query, append 25 rows (more than a page), restart, query again.
/// Returns the terminal log and the database disk.
fn session(eae: bool) -> Option<(String, Vec<u8>)> {
    let [f4, floppy, disk, data] = load([F4, PROGRAMS, DISK, DATA])?;
    let mut rows = rows(&data);
    let last = rows.last().unwrap().0;
    let mut p = boot(eae, &f4, &floppy, &disk);
    let ids = [1, 21, 22, 31, 32, 42, 78, 882, 883, 1764, 1765, 4905, 5000, 9432, 9433, last, last + 1, 999999];
    query(&mut p, &rows, &ids);
    let new: Vec<Row> = (1..=25).map(|k| (last + 10 * k, "NEW".into(), 100 * k as i64, 12345 + k as i64)).collect();
    append(&mut p, &new);
    rows.extend(new.clone());

    let (rx0, rx1, rk) = (p.image(Rx01, 0), p.image(Rx01, 1), p.image(Rk05, 0));
    let log = p.log[0].clone();
    let mut p = boot(eae, &rx0, &rx1, &rk);
    query(&mut p, &rows, &[1, last, last + 10, last + 15, last + 210, last + 250, last + 251]);
    check(&p, if eae { "eae" } else { "plain" }, &new);
    Some((log + &p.log[0], p.image(Rk05, 0)))
}

#[test]
fn query_and_append() {
    let (Some(a), Some(b)) = (session(true), session(false)) else { return };
    println!("{}", a.0);
    assert_eq!(a.0, b.0, "output with and without EAE differs");
    assert!(a.1 == b.1, "disk with and without EAE differs");
}

/// Compile all sources, link, load all rows and build the index, on an empty disk.
fn rebuild(eae: bool) {
    let Some([f4, os8, floppy, disk, data]) = load([F4, OS8, PROGRAMS, DISK, DATA]) else { return };
    // OS/8 zeroes the work disk and copies the load text to it
    let mut p = boot(eae, &f4, &os8, &[]);
    p.attach(Rk05, 1, &disk);
    p.send(0, "RUN RXA1:PIP\r", &["*"], 60);
    p.star("RKA0:</Z");
    p.send(0, "\x03", &["\n."], 60);
    p.cmd("COPY RKA0:<RKA1:DB.TX");
    p.attach(Rx01, 1, &floppy);
    p.cmd("COPY RKA0:<RXA1:*.FT");
    p.cmd("COPY RKA0:<RXA1:DB.BI");

    // DB.BI is written for RXA1; here everything is on RKA0. The commands are typed.
    let files = os8_files(&p.image(Rk05, 0));
    let batch = text(&files.iter().find(|f| f.0 == "DB    BI").unwrap().1).replace("RXA1:", "RKA0:");
    for line in batch.lines() {
        let (first, rest) = line.split_at(1.min(line.len()));
        match first {
            "." => p.send(0, &format!("{rest}\r"), &["\n.", "*"], 600),
            "*" if rest.ends_with('$') => {
                p.star(rest.trim_end_matches('$'));
                p.send(0, "\x1b", &["\n."], 600)
            }
            "*" => p.star(rest),
            _ => continue, // $JOB, $END
        };
    }
    let built = os8_files(&p.image(Rk05, 0));
    let simh = os8_files(&disk);
    p.cmd("DEL RKA0:DB.BI");
    p.cmd("COPY RKA1:<RXA1:*.LD");
    let original = os8_files(&p.image(Rk05, 1));
    for (name, words) in original.iter().filter(|f| f.0.ends_with("LD")) {
        let new = built.iter().find(|f| f.0 == *name).unwrap_or_else(|| panic!("{name} not built:\n{}", p.log[0]));
        assert!(new.1 == *words, "{name} differs from the one on the floppy");
        println!("{name}: identical, {} blocks", words.len() / 256);
    }

    let out = frts(&mut p, "RKA0:LOADDB.LD", &["RKA0:DB.TX/1", "RKA0:DB.DA</7"], "\n.");
    assert!(out.contains("LOADED") && !out.contains("REJECTED"), "{out}");
    let out = frts(&mut p, "RKA0:MKIDX.LD", &["RKA0:DB.DA/7", "RKA0:DB.IX</8"], "\n.");
    assert!(out.contains("INDEXED"), "{out}");
    let ours = os8_files(&p.image(Rk05, 0));
    for name in ["DB    DA", "DB    IX"] {
        let find = |files: &[(String, Vec<u16>)]| files.iter().find(|f| f.0 == name).unwrap().1.clone();
        assert!(find(&ours) == find(&simh), "{name} differs from the one made under SIMH");
    }
    let rows = rows(&data);
    query(&mut p, &rows, &[1, 5000, 9999]);
    println!("{}\n{} s of PDP-8 time", p.log[0], p.m.now / rusty8_core::TICKS_PER_SEC);
    check(&p, if eae { "rebuild-eae" } else { "rebuild" }, &[]);
}

/// OS/8 text: three characters in two words, ^Z at the end.
fn text(words: &[u16]) -> String {
    words
        .chunks_exact(2)
        .flat_map(|w| [w[0], w[1], w[0] >> 8 << 4 | w[1] >> 8])
        .map(|c| (c & 0x7f) as u8 as char)
        .take_while(|&c| c != '\x1a')
        .filter(|&c| c != '\0' && c != '\r')
        .collect()
}

#[test]
#[ignore = "long; see the top of this file"]
fn compile_and_load_with_eae() {
    rebuild(true);
}

#[test]
#[ignore = "long; see the top of this file"]
fn compile_and_load_without_eae() {
    rebuild(false);
}
