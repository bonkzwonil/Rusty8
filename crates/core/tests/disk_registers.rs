//! Behaviour of the disk controls that the operating systems do not show: flags,
//! interrupts, errors, times.
mod disk_common;
use disk_common::Pdp8;
use rusty8_core::io::{Device, IotCtx};
use rusty8_core::MediaKind::{Rf08, Rk05, Rx01};
use rusty8_core::{Ticks, NEVER, TICKS_PER_SEC};

const MS: Ticks = TICKS_PER_SEC / 1000;

/// One IOT: returns AC and skip.
fn iot(p: &mut Pdp8, code: u16, ac: u16) -> (u16, bool) {
    let mut c = IotCtx { ac, link: false, skip: false, now: p.m.now, mem: &mut p.m.mem };
    p.m.io.iot((code >> 3 & 0o77) as u8, (code & 7) as u8, &mut c);
    (c.ac, c.skip)
}

/// Next event of the disks.
fn next(p: &Pdp8) -> Ticks {
    p.m.io.rk8e.next().min(p.m.io.rx8e.next()).min(p.m.io.rf08.next())
}

fn advance(p: &mut Pdp8, to: Ticks) {
    p.m.now = to;
    p.m.io.tick(to, &mut p.m.mem);
}

/// Let the disks work until nothing is left to do, or up to a limit; returns the time taken.
fn settle(p: &mut Pdp8, limit: Ticks) -> Ticks {
    let from = p.m.now;
    while next(p) != NEVER && next(p) <= from + limit {
        let t = next(p);
        advance(p, t);
    }
    p.m.now - from
}

#[test]
fn bootstraps() {
    use rusty8_core::io::{rf08, rk8e, rx8e};
    assert!(rk8e::bootstrap(3).unwrap().1.contains(&(0o32, 6)));
    assert!(rx8e::bootstrap(1).unwrap().1.contains(&(0o60, 0o7024)));
    assert_eq!(rf08::bootstrap(0).unwrap().0, 0o7750);
    assert!(rk8e::bootstrap(4).is_err() && rx8e::bootstrap(2).is_err() && rf08::bootstrap(1).is_err());
}

#[test]
fn image_sizes() {
    let mut p = Pdp8::new(false);
    for (kind, size) in [(Rk05, 3_325_952), (Rx01, 256_256), (Rf08, 524_288)] {
        p.attach(kind, 0, &[]);
        assert!(p.image(kind, 0) == vec![0; size]);
        p.attach(kind, 0, &[1, 2, 3, 4]);
        assert_eq!(p.image(kind, 0)[..6], [1, 2, 3, 4, 0, 0]);
        let too_long = vec![0; size * 4 + 2];
        assert!(p.m.io.attach(kind, 0, too_long, false, 0).is_err());
        assert!(!p.m.io.status(kind, 0, 0).dirty);
        p.m.io.detach(kind, 0);
        assert!(p.m.io.image(kind, 0).is_none());
    }
    p.attach(Rf08, 0, &vec![0; 524_290]);
    assert_eq!(p.image(Rf08, 0).len(), 2 * 524_288);
}

#[test]
fn rk_seek_and_interrupt() {
    let mut p = Pdp8::new(false);
    p.attach(Rk05, 0, &[]);
    p.attach(Rk05, 1, &[]);
    iot(&mut p, 0o6742, 1);
    // seek on drive 0 to cylinder 202, done at once, interrupt enabled
    iot(&mut p, 0o6746, 0o3401);
    iot(&mut p, 0o6743, (202 - 128) << 5);
    assert!(p.m.io.irq);
    assert_eq!(iot(&mut p, 0o6745, 0).0, 0o6000);
    // meanwhile a read on drive 1, which ends first
    iot(&mut p, 0o6746, 0o0402);
    assert!(!p.m.io.irq);
    iot(&mut p, 0o6743, 0);
    assert!(!iot(&mut p, 0o6741, 0).1);
    let t = settle(&mut p, 45 * MS);
    assert!(t >= 25 * MS / 10 && t <= 43 * MS, "{t}");
    assert!(iot(&mut p, 0o6741, 0).1 && p.m.io.irq);
    // drive 0 selected with "done on seek done"
    iot(&mut p, 0o6746, 0o3200);
    assert_eq!(iot(&mut p, 0o6745, 0).0, 0o2000);
    let t = p.m.now + settle(&mut p, 100 * MS);
    assert!(t >= 85 * MS, "{t}");
    assert_eq!(iot(&mut p, 0o6745, 0).0, 0o4000);
    assert_eq!(p.m.io.status(Rk05, 0, 0).pos, 202);
}

#[test]
fn rk_errors() {
    let mut p = Pdp8::new(false);
    p.attach(Rk05, 0, &[]);
    // no disk in drive 2
    iot(&mut p, 0o6746, 0o0004);
    iot(&mut p, 0o6743, 0);
    assert_eq!(iot(&mut p, 0o6745, 0).0, 0o4202);
    // cylinder 203
    iot(&mut p, 0o6746, 0o0001);
    iot(&mut p, 0o6743, (203 - 128) << 5);
    assert_eq!(iot(&mut p, 0o6745, 0).0, 0o4002);
    // busy: registers cannot be loaded; clear control ends the transfer
    iot(&mut p, 0o6746, 0);
    iot(&mut p, 0o6743, 0);
    iot(&mut p, 0o6744, 0o1234);
    assert_eq!(iot(&mut p, 0o6745, 0).0, 0o0100);
    iot(&mut p, 0o6742, 1);
    assert_eq!(settle(&mut p, 1000 * MS), 0);
    // write lock by command, then a write
    iot(&mut p, 0o6746, 0o2000);
    iot(&mut p, 0o6743, 0);
    assert!(p.m.io.status(Rk05, 0, 0).write_locked);
    iot(&mut p, 0o6746, 0o4000);
    iot(&mut p, 0o6743, 0);
    assert_eq!(iot(&mut p, 0o6745, 0).0, 0o4020);
}

/// Command, sector and track; returns the status word and the time taken.
fn rx(p: &mut Pdp8, cmd: u16, sector: u16, track: u16) -> (u16, Ticks) {
    iot(p, 0o6751, cmd);
    for w in [sector, track] {
        assert!(iot(p, 0o6753, 0).1);
        iot(p, 0o6752, w);
        let t = next(p);
        advance(p, t);
    }
    let t = settle(p, 2000 * MS);
    assert!(iot(p, 0o6755, 0).1);
    (iot(p, 0o6752, 0).0, t)
}

#[test]
fn rx_flags_errors_and_times() {
    let mut p = Pdp8::new(false);
    p.attach(Rx01, 0, &[]);
    iot(&mut p, 0o6757, 0);
    assert!(!iot(&mut p, 0o6755, 0).1);
    settle(&mut p, 3000 * MS);
    assert!(iot(&mut p, 0o6755, 0).1 && !iot(&mut p, 0o6755, 0).1, "a skip clears the flag");
    assert_eq!(iot(&mut p, 0o6752, 0).0, 0o204);
    iot(&mut p, 0o6756, 1);
    // write deleted data, read it back
    let (status, _) = rx(&mut p, 0o14, 5, 10);
    assert_eq!(status & 0o100, 0o100);
    let (status, same_track) = rx(&mut p, 0o6, 5, 10);
    assert_eq!(status & 0o100, 0o100);
    assert!(same_track <= 174 * MS);
    let (status, far) = rx(&mut p, 0o6, 5, 60);
    assert_eq!(status & 0o100, 0);
    assert!(far >= 500 * MS && far < 700 * MS, "{far}");
    // errors: bad track, no disk; then the error register
    rx(&mut p, 0o6, 5, 77);
    assert!(iot(&mut p, 0o6754, 0).1);
    rx(&mut p, 0o26, 5, 7);
    assert!(iot(&mut p, 0o6754, 0).1);
    iot(&mut p, 0o6751, 0o16);
    assert!(!p.m.io.irq);
    settle(&mut p, MS);
    assert!(p.m.io.irq);
    assert_eq!(iot(&mut p, 0o6752, 0).0, 0o110);
    // write lock
    p.m.io.attach(Rx01, 0, Vec::new(), true, 0).unwrap();
    rx(&mut p, 0o4, 1, 1);
    assert!(iot(&mut p, 0o6754, 0).1);
}

#[test]
fn rf_time_photocell_and_lock() {
    let mut p = Pdp8::new(false);
    p.m.io.attach(Rf08, 0, vec![1; 524_288], true, 0).unwrap();
    // DCMA, DCIM, clear extended address
    iot(&mut p, 0o6601, 0);
    iot(&mut p, 0o6611, 0);
    iot(&mut p, 0o6641, 0);
    p.m.mem[0o7750] = 0o7000;
    p.m.mem[0o7751] = 0o7777;
    iot(&mut p, 0o6615, 0o110); // done interrupt, field 1
    iot(&mut p, 0o6603, 0);
    settle(&mut p, 100 * MS);
    let t = p.m.now;
    assert!(t == 511 * 162, "512 words from position 0: {t}");
    assert!(p.m.io.irq && iot(&mut p, 0o6622, 0).1);
    assert_eq!([p.m.mem[0o10777], p.m.mem[0o11000], p.m.mem[0o7751]], [0o401, 0, 0o777]);
    // write to a locked disk
    p.m.mem[0o7750] = 0o7000;
    iot(&mut p, 0o6605, 0);
    settle(&mut p, 100 * MS);
    assert!(iot(&mut p, 0o6621, 0).1);
    assert_eq!(iot(&mut p, 0o6616, 0).0 & 0o1000, 0o1000);
    // photocell interrupt once per turn
    iot(&mut p, 0o6601, 0);
    iot(&mut p, 0o6615, 0o200);
    let mut n = 0;
    let end = p.m.now + 1000 * MS;
    while next(&p) < end {
        let t = next(&p);
        advance(&mut p, t);
        assert!(p.m.io.irq);
        p.m.now += 7 * 162;
        iot(&mut p, 0o6616, 0);
        assert!(!p.m.io.irq);
        n += 1;
    }
    assert!((29..=31).contains(&n), "{n}");
}
