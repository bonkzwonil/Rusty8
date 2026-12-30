//! OS/8 from DECtape: boot, list, write a file, find it again. Real tape and shortened waits.
mod disk_common;
mod tape_common;
use disk_common::Pdp8;
use rusty8_core::{MediaKind::Dectape, TICKS_PER_SEC};
use tape_common::media;

const SYS: &str = "os8/al-4711c-ba-os8-v3d-1.1978.tu56";

fn boot(p: &mut Pdp8) {
    p.m.boot(Dectape, 0).unwrap();
    p.wait(0, &["\n."], 60);
}

fn session(fast: bool) {
    let Some(tape) = media(SYS) else { return };
    let mut p = Pdp8::new(true);
    p.m.io.tc08.fast = fast;
    p.attach(Dectape, 0, &tape);
    boot(&mut p);
    let t = p.m.now;
    let dir = p.cmd("DIR");
    let seconds = (p.m.now - t) / TICKS_PER_SEC;
    assert!(dir.contains("PAL8  .SV  19") && dir.contains(" 315 FREE BLOCKS"), "{dir}");
    assert!(if fast { seconds < 8 } else { (10..40).contains(&seconds) }, "DIR took {seconds} s");
    assert!(!p.m.io.status(Dectape, 0, p.m.now).dirty);

    p.send(0, "R PIP\r", &["*"], 60);
    p.send(0, "SYS:RUST.TX<TTY:\r", &["\n"], 60);
    p.send(0, "HELLO FROM RUST\r\x1a", &["*"], 60);
    p.send(0, "\x03", &["\n."], 60);
    assert!(p.m.io.status(Dectape, 0, p.m.now).dirty);

    // the image alone must hold everything
    let image = p.image(Dectape, 0);
    let changed: Vec<_> =
        image.chunks(258).zip(tape.chunks(258)).enumerate().filter(|(_, (a, b))| a != b).map(|(n, _)| n).collect();
    // the same tape after the same commands in SIMH differs from the original in these blocks too
    assert_eq!(changed, [2, 3, 844, 845]);
    let mut p = Pdp8::new(true);
    p.m.io.tc08.fast = fast;
    p.attach(Dectape, 0, &image);
    boot(&mut p);
    let dir = p.cmd("DIR RUST.TX");
    assert!(dir.contains("RUST  .TX   1") && dir.contains(" 314 FREE BLOCKS"), "{dir}");
    assert!(p.cmd("TYPE RUST.TX").contains("\nHELLO FROM RUST\r\n"));

    // a second drive with a blank tape
    p.attach(Dectape, 1, &[]);
    p.cmd("ZERO DTA1:");
    p.cmd("COPY DTA1:<SYS:PIP.SV,RUST.TX");
    let dir = p.cmd("DIR DTA1:");
    assert!(dir.contains("PIP   .SV  11") && dir.contains("RUST  .TX   1"), "{dir}");
    assert!(p.cmd("TYPE DTA1:RUST.TX").contains("\nHELLO FROM RUST\r\n"));
}

#[test]
fn real_speed() {
    session(false);
}

#[test]
fn shortened() {
    session(true);
}
