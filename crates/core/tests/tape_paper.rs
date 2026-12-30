//! Paper tape: the RIM loader reads the BIN loader, that reads FOCAL-69, and FOCAL calculates.
mod disk_common;
mod tape_common;
use disk_common::Pdp8;
use rusty8_core::{MediaKind::Punch, MediaKind::Reader, TICKS_PER_SEC};
use tape_common::media;

fn calculate(p: &mut Pdp8) {
    p.start(0o200);
    p.wait(0, &["*"], 5);
    let out = p.send(0, "TYPE 355/113, FSQT(2)\r", &["*"], 5);
    assert!(out.contains("3.1416") && out.contains("1.4142"), "{out}");
    p.send(0, "1.1 FOR I=1,3; TYPE I^2,!\r", &["*"], 5);
    let out = p.send(0, "GO\r", &["*"], 5);
    assert!(out.contains("9.0000"), "{out}");
}

#[test]
fn focal_through_the_loaders() {
    let (Some(loader), Some(focal)) = (media("dec/binloader.pt"), media("dec/focal69.pt")) else { return };
    let mut p = Pdp8::new(true);
    p.attach(Reader, 0, &loader);
    p.m.boot(Reader, 0).unwrap();
    let t = p.m.now;
    p.run_ms(3000);
    let s = p.m.io.status(Reader, 0, p.m.now);
    assert!(s.pos == s.len && p.m.read(0o7777) == 0o5301);
    p.attach(Reader, 0, &focal);
    p.m.sr = 0; // bit 0 down: high-speed reader
    p.start(0o7777);
    let t2 = p.m.now;
    while p.m.running && p.m.now < t2 + 60 * TICKS_PER_SEC {
        p.run_ms(10);
    }
    assert!(!p.m.running && p.m.cpu.lac & 0o7777 == 0, "checksum");
    let seconds = (p.m.now - t2) / TICKS_PER_SEC;
    assert!(t2 > t && (20..25).contains(&seconds), "{seconds} s"); // 6757 characters, 300 per second
    calculate(&mut p);
}

#[test]
fn focal_loaded_directly() {
    let Some(focal) = media("dec/focal69.pt") else { return };
    let mut p = Pdp8::new(true);
    assert_eq!(p.m.load_bin(&focal), Ok(0o200));
    calculate(&mut p);
}

/// Copies a tape with the usual RFC/RSF/RRB and PLS/PSF loops.
#[test]
fn copy_with_reader_and_punch() {
    let mut p = Pdp8::new(true);
    // 200 RFC; RSF; JMP .-1; CLA RRB; PLS; PSF; JMP .-1; JMP 200
    for (a, w) in (0o200..).zip([0o6014, 0o6011, 0o5201, 0o7200, 0o6012, 0o6026, 0o6021, 0o5206, 0o5200]) {
        p.m.write(a, w);
    }
    p.attach(Reader, 0, b"PAPER");
    p.attach(Punch, 0, b"OLD ");
    p.start(0o200);
    p.run_ms(60);
    assert_eq!(p.m.io.status(Reader, 0, p.m.now).pos, 3);
    p.run_ms(1000);
    assert_eq!(p.image(Punch, 0), b"OLD PAPER");
    // the open request is served by the next tape
    p.attach(Reader, 0, b"!");
    p.run_ms(100);
    assert_eq!(p.image(Punch, 0), b"OLD PAPER!");
    assert!(p.m.io.status(Punch, 0, p.m.now).dirty);
}

#[test]
fn clock_interrupts() {
    let mut p = Pdp8::new(true);
    // 0: return address; 1: CLSC; HLT; ISZ 20; ION; JMP I 0
    for (a, w) in (1..).zip([0o6133, 0o7402, 0o2020, 0o6001, 0o5400]) {
        p.m.write(a, w);
    }
    for (a, w) in (0o200..).zip([0o6131, 0o6001, 0o5202]) {
        p.m.write(a, w); // CLEI; ION; JMP .
    }
    p.start(0o200);
    p.run_ms(1000);
    assert!(p.m.running);
    assert!((59..=61).contains(&p.m.read(0o20)));
}
