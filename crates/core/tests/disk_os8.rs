//! OS/8 from RX01, with blank disks written, read back and booted.
mod disk_common;
use disk_common::{load, os8_files, Pdp8};
use rusty8_core::MediaKind::{Rk05, Rx01};

const OS8: &str = "mainframe/pdp8/build/os8_rx.dsk";

#[test]
fn boot_and_dir() {
    let Some([sys]) = load([OS8]) else { return };
    let mut p = Pdp8::new(true);
    p.attach(Rx01, 0, &sys);
    p.boot(Rx01, 0);
    let dir = p.cmd("DIR");
    assert!(dir.contains("PIP   .SV") && dir.contains("FREE BLOCKS"), "{dir}");
    p.send(0, "R RESORC\r", &["*"], 30);
    let devices = p.star("SYS:/E");
    assert!(devices.contains("RKB1 RK8E") && devices.contains("437 BLOCKS"), "{devices}");
}

/// Files go RX0 -> RK0 -> RX1 -> (reboot) -> RK1, all disks but the first blank at the start.
#[test]
fn copy_to_blank_disks() {
    let Some([sys]) = load([OS8]) else { return };
    let mut p = Pdp8::new(false);
    p.attach(Rx01, 0, &sys);
    for (k, u) in [(Rx01, 1), (Rk05, 0), (Rk05, 1)] {
        p.attach(k, u, &[]);
    }
    p.boot(Rx01, 0);
    p.send(0, "R PIP\r", &["*"], 30);
    for d in ["RXA1:", "RKA0:", "RKA1:", "RKB0:"] {
        p.star(&format!("{d}</Z"));
    }
    p.send(0, "\x03", &["\n."], 30);
    p.cmd("COPY RKA0:<SYS:*.*");
    p.cmd("COPY RXA1:<RKA0:*.*");
    p.boot(Rx01, 0);
    p.cmd("COPY RKA1:<RXA1:*.*");
    println!("{}", p.cmd("DIR RKA1:"));
    let (a, b) = (os8_files(&p.image(Rk05, 0)), os8_files(&p.image(Rk05, 1)));
    assert_eq!(a.len(), 36);
    assert!(a == b, "files differ after the round trip");
}

/// BUILD makes a system disk of a blank RK05, which then boots without the floppy.
#[test]
fn system_on_rk05() {
    let Some([sys]) = load([OS8]) else { return };
    let mut p = Pdp8::new(true);
    p.attach(Rx01, 0, &sys);
    p.attach(Rk05, 0, &[]);
    p.boot(Rx01, 0);
    p.send(0, "RUN SYS BUILD\r", &["$"], 30);
    for c in ["DELETE SYS", "SYSTEM RK8E", "INSERT RK8E:SYS", "DSK RK8E:SYS"] {
        p.send(0, &format!("{c}\r"), &["$"], 30);
    }
    p.send(0, "BOOT\r", &["DIRECT?"], 30);
    assert!(p.cmd("Y").contains("SYS BUILT"));
    p.send(0, "RUN RXA0 FOTP\r", &["*"], 30);
    p.star("SYS:<RXA0:*.*");
    p.send(0, "\x03", &["\n."], 30);

    p.m.io.detach(Rx01, 0);
    p.boot(Rk05, 0);
    p.cmd("R CCL");
    let dir = p.cmd("DIR");
    assert!(dir.contains("36 FILES IN  437 BLOCKS - 2755 FREE BLOCKS"), "{dir}");
}
