//! The DECtape control seen from its IOTs and the clock.
use rusty8_core::io::tc08::{BLOCKS, LINES};
use rusty8_core::{Io, IotCtx, MediaKind::Dectape, Ticks, UnitStatus, NEVER};

const MS: Ticks = 10_000;
const LINE: f64 = 1000.0 / 3.0; // ticks
const WC: usize = 0o7754;
const CA: usize = 0o7755;

// Status B
const FLAG: u16 = 1;
const END: u16 = 0o5000;
const SELECT: u16 = 0o4400;
const TIMING: u16 = 0o4100;

struct Rig {
    io: Io,
    mem: Box<[u16; 32768]>,
    now: Ticks,
}

/// Word `w` of block `b` on the test tape
fn word(b: usize, w: usize) -> u16 {
    (b * 131 + w * 7 + 1) as u16 & 0o7777
}

fn obverse(w: u16) -> u16 {
    (0..4).fold(0, |r, i| r << 3 | !(w >> (3 * i)) & 7)
}

impl Rig {
    fn new(fast: bool) -> Self {
        let mut r = Rig { io: Io::new(), mem: vec![0; 32768].into_boxed_slice().try_into().unwrap(), now: 1000 };
        r.io.tc08.fast = fast;
        let image = (0..BLOCKS as usize).flat_map(|b| (0..129).flat_map(move |w| word(b, w).to_le_bytes())).collect();
        r.io.attach(Dectape, 0, image, false, r.now).unwrap();
        r
    }

    fn iot(&mut self, dev: u8, f: u8, ac: u16) -> (u16, bool) {
        let mut c = IotCtx { ac, link: false, skip: false, now: self.now, mem: &mut self.mem };
        self.io.iot(dev, f, &mut c);
        let r = (c.ac, c.skip);
        self.now += 30;
        r
    }

    /// Load status A, clear all flags
    fn command(&mut self, a: u16) {
        self.iot(0o76, 6, a);
    }

    fn a(&mut self) -> u16 {
        self.iot(0o76, 1, 0).0
    }

    fn b(&mut self) -> u16 {
        self.iot(0o77, 2, 0).0
    }

    fn run(&mut self, time: Ticks) {
        let end = self.now + time;
        while self.io.next_event <= end {
            self.now = self.now.max(self.io.next_event);
            self.io.tick(self.now, &mut self.mem);
        }
        self.now = end;
    }

    /// Wait for the flag or an error; returns status B
    fn wait(&mut self) -> u16 {
        for _ in 0..100_000 {
            if self.iot(0o77, 1, 0).1 {
                return self.b();
            }
            // the clock ticks as well, so this always ends
            let next = self.io.next_event;
            assert_ne!(next, NEVER);
            self.run(next.saturating_sub(self.now));
        }
        panic!("the flag never came");
    }

    fn status(&self) -> UnitStatus {
        self.io.status(Dectape, 0, self.now)
    }

    /// Find a block and leave the tape just behind its number
    fn search(&mut self, block: u16, reverse: bool) {
        self.mem[CA] = 0o100;
        self.command(if reverse { 0o610 } else { 0o210 });
        for _ in 0..2000 {
            assert_eq!(self.wait(), FLAG);
            if self.mem[0o100] == block {
                return;
            }
            self.iot(0o76, 4, 0o2); // clear the flag
        }
        panic!("block {block} not found");
    }

    fn transfer(&mut self, words: u16, to: u16) {
        self.mem[WC] = 0u16.wrapping_sub(words) & 0o7777;
        self.mem[CA] = to.wrapping_sub(1) & 0o7777;
    }
}

#[test]
fn motion() {
    let mut r = Rig::new(false);
    let s0 = r.status();
    assert!(s0.loaded && !s0.active && s0.motion == 0 && s0.len == LINES as u32);
    r.command(0o200);
    r.run(75 * MS);
    let s = r.status();
    assert!(s.active && s.motion == 1);
    assert!((s.pos - s0.pos).abs_diff(562) < 5, "{}", s.pos - s0.pos); // a quarter of the ramp
    r.run(75 * MS);
    let s1 = r.status();
    assert!((s1.pos - s0.pos).abs_diff(2250) < 5);
    r.run(500 * MS);
    let s2 = r.status();
    assert!((s2.pos - s1.pos).abs_diff(15000) < 5); // full speed: 30 lines per ms
    // turn around: 100 ms further on, 100 ms back to the same place, then at full speed
    r.command(0o600);
    r.run(100 * MS);
    let s3 = r.status();
    assert!((s3.pos - s2.pos).abs_diff(1500) < 5);
    r.run(100 * MS);
    let s4 = r.status();
    assert!(s4.motion == -1 && s4.pos.abs_diff(s2.pos) < 5);
    r.run(10 * MS);
    assert!((s4.pos - r.status().pos).abs_diff(300) < 5);
    // stop
    let p = r.status().pos;
    r.command(0);
    r.run(99 * MS);
    assert!(r.status().active);
    r.run(2 * MS);
    let s = r.status();
    assert!(!s.active && s.motion == 0 && (p - s.pos).abs_diff(1500) < 5);
    // a change of mind in the middle of the start leaves no jump in the place
    r.command(0o200);
    r.run(50 * MS);
    let mut last = r.status().pos;
    for a in [0o600, 0o200, 0, 0o600, 0] {
        r.command(a);
        for _ in 0..30 {
            r.run(MS);
            let p = r.status().pos;
            assert!(p.abs_diff(last) <= 32);
            last = p;
        }
    }
    r.run(1000 * MS);
    assert_eq!(r.status().motion, 0);
}

#[test]
fn end_zones() {
    for fast in [false, true] {
        let mut r = Rig::new(fast);
        r.command(0o600);
        assert_eq!(r.wait(), END);
        assert_eq!(r.a(), 0o400); // GO is off
        r.run(200 * MS);
        assert_eq!(r.status().motion, 0);
        // the whole tape takes about 28.5 s
        let t = r.now;
        r.command(0o200);
        assert_eq!(r.wait(), END);
        let s = (r.now - t) as f64 / 1e7;
        assert!(if fast { s < 2.0 } else { (28.0..29.5).contains(&s) }, "{s} s");
        // out of the end zone in the other direction there is no error
        r.command(0o600);
        r.run(300 * MS);
        assert_eq!(r.b(), 0);
        // Searching ends in the end zone too, with the block numbers in between
        r.command(0o0);
        r.run(200 * MS);
        r.command(0o200);
        assert_eq!(r.wait(), END);
        assert!(!r.status().active || r.status().motion == 1);
    }
}

#[test]
fn a_deselected_tape_runs_on_to_its_end() {
    let mut r = Rig::new(false);
    r.io.attach(Dectape, 1, vec![], true, r.now).unwrap();
    r.command(0o200);
    r.run(500 * MS);
    r.command(0o1000);
    r.run(500 * MS);
    let s = r.status();
    assert!(s.motion == 1 && !s.active);
    r.run(40_000 * MS);
    assert!(r.status().motion == 0 && r.status().pos == LINES as u32);
    // and can be fetched back
    r.command(0o600);
    r.run(300 * MS);
    assert!(r.status().motion == -1 && r.status().active);
}

#[test]
fn select_errors() {
    let mut r = Rig::new(false);
    r.io.attach(Dectape, 1, vec![], true, r.now).unwrap();
    r.command(0o2200); // no tape
    assert_eq!(r.b(), SELECT);
    assert_eq!(r.a(), 0o2000);
    r.iot(0o76, 4, 0); // flags off, but still no tape there
    assert_eq!(r.b(), SELECT);
    r.command(0o1240); // write on a locked tape
    assert_eq!(r.b(), SELECT);
    r.command(0o0260); // write timing track
    assert_eq!(r.b(), SELECT);
    r.command(0o1204);
    assert_eq!(r.b(), 0);
    assert!(!r.io.irq);
    r.io.detach(Dectape, 1);
    assert_eq!(r.b(), SELECT);
    assert!(r.io.irq);
    assert!(r.io.attach(Dectape, 0, vec![0; 295936], false, 0).is_err());
    assert!(r.io.attach(Dectape, 0, vec![0; 591872], false, 0).is_err());
    assert!(r.io.attach(Dectape, 8, vec![], false, 0).is_err());
    assert_eq!(r.io.image(Dectape, 0).unwrap().len(), 380292);
}

#[test]
fn search_both_ways() {
    for fast in [false, true] {
        let mut r = Rig::new(fast);
        r.mem[CA] = 0o100;
        r.command(0o210);
        assert_eq!(r.wait(), FLAG);
        assert_eq!(r.mem[0o100], 0);
        let t = r.now;
        r.iot(0o76, 4, 2);
        assert_eq!(r.wait(), FLAG);
        assert_eq!(r.mem[0o100], 1);
        if !fast {
            assert!(((r.now - t) as f64 - 576.0 * LINE).abs() < 200.0); // 19.2 ms per block
        }
        r.search(20, false);
        // after turning around the same block is met again
        r.command(0o610);
        assert_eq!(r.wait(), FLAG);
        assert_eq!(r.mem[0o100], 19);
        r.search(3, true);
        r.command(0o210);
        assert_eq!(r.wait(), FLAG);
        assert_eq!(r.mem[0o100], 4);
        // flag not cleared before the next block
        assert_eq!(r.wait(), FLAG);
        r.run(20 * MS);
        assert_eq!(r.b(), TIMING | FLAG);
        // continuous: one flag after as many blocks as the word count says
        r.mem[WC] = 0o7766;
        r.command(0o310);
        assert_eq!(r.wait(), FLAG);
        assert_eq!(r.mem[WC], 0);
        let first = r.mem[0o100];
        assert!((13..=22).contains(&first), "{first}");
        r.iot(0o76, 4, 0o2);
        // past the first block: end zone
        r.command(0o710);
        assert_eq!(r.wait(), END);
        assert_eq!(r.mem[0o100], 0);
    }
}

#[test]
fn read_and_write() {
    for fast in [false, true] {
        let mut r = Rig::new(fast);
        r.search(5, false);
        r.transfer(129, 0o1000);
        r.iot(0o76, 4, 0o30); // SEARCH -> READ DATA
        assert_eq!(r.wait(), FLAG);
        assert_eq!((r.mem[WC], r.mem[CA]), (0, 0o1200));
        assert!((0..129).all(|w| r.mem[0o1000 + w] == word(5, w)));
        r.command(0);
        r.run(300 * MS);

        // two blocks and a half, continuous, to field 1: one flag at the end of the last block
        r.search(3, true);
        r.search(9, false);
        r.iot(0o77, 4, 0o10);
        r.transfer(300, 0o1000);
        let t = r.now;
        r.iot(0o76, 4, 0o130);
        assert_eq!(r.b(), 0o10);
        assert_eq!(r.wait(), FLAG | 0o10);
        assert!((0..300).all(|w| r.mem[0o11000 + w] == word(9 + w / 129, w % 129)));
        assert_eq!(r.mem[0o11000 + 300], 0);
        if !fast {
            assert!(((r.now - t) as f64 - (2.0 * 576.0 + 552.0 - 9.0) * LINE).abs() < 300.0);
        }
        // not told to do otherwise the control runs into a timing error a block later
        r.run(60 * MS);
        assert_eq!(r.b(), TIMING | FLAG | 0o10);
        r.iot(0o77, 4, 0);

        // read in reverse: the words come backwards and turned
        r.search(5, true);
        r.transfer(129, 0o2000);
        r.command(0o620);
        assert_eq!(r.wait(), FLAG);
        assert!((0..129).all(|w| r.mem[0o2000 + w] == obverse(word(5, 128 - w))));

    }
}

#[test]
fn written_data() {
    for fast in [false, true] {
        let mut r = Rig::new(fast);
        for w in 0..129 {
            r.mem[0o3000 + w] = 0o4000 + w as u16;
        }
        r.search(30, false);
        r.transfer(100, 0o3000);
        r.command(0o240);
        assert_eq!(r.wait(), FLAG);
        // another one in reverse
        r.search(40, false);
        r.search(35, true);
        r.transfer(129, 0o3000);
        r.command(0o640);
        assert_eq!(r.wait(), FLAG);
        r.command(0);
        assert!(r.status().dirty);
        let tape = r.io.image(Dectape, 0).unwrap();
        let at = |b: usize, w: usize| {
            let i = (b * 129 + w) * 2;
            u16::from_le_bytes([tape[i], tape[i + 1]])
        };
        for w in 0..129 {
            assert_eq!(at(29, w), word(29, w));
            assert_eq!(at(30, w), if w < 100 { 0o4000 + w as u16 } else { 0 });
            assert_eq!(at(31, w), word(31, w));
            assert_eq!(at(34, w), word(34, w));
            assert_eq!(at(35, 128 - w), obverse(0o4000 + w as u16));
            assert_eq!(at(36, w), word(36, w));
        }
    }
}

#[test]
fn function_change_inside_the_data() {
    let mut r = Rig::new(false);
    r.search(5, false);
    r.run(5 * MS);
    r.command(0o220);
    assert_eq!(r.b(), TIMING);
}

#[test]
fn read_all_and_write_all() {
    let mut r = Rig::new(false);
    // Right after the search the next word is the low part of the block number,
    // the data begin five words later
    r.search(3, false);
    r.transfer(5 + 144 + 10, 0o773);
    r.command(0o330);
    assert_eq!(r.wait(), FLAG);
    assert_eq!(r.mem[0o773..0o1000], [0o300, 0, 0, 0, 0o77]);
    let csum = (0..129).fold(0, |s, w| s ^ word(3, w) >> 6 ^ word(3, w) & 0o77);
    assert!((0..129).all(|w| r.mem[0o1000 + w] == word(3, w)));
    // trailer: checksum, turned block number; header: block number, reverse checksum
    let frame = [csum << 6, 0, 0, 0, obverse(0o300), 0o7777, 0, 0, 0, 0o0, 0o400, 0, 0, 0, 0o77];
    assert_eq!(r.mem[0o1000 + 129..0o1000 + 144], frame);
    assert_eq!(r.mem[0o1000 + 144], word(4, 0));

    // word by word, the flag comes every 133 us
    r.search(10, false);
    r.run(7 * MS / 10); // to the first data
    r.transfer(5, 0o1000);
    r.command(0o230);
    for w in 0..3 {
        assert_eq!(r.wait(), FLAG);
        assert_eq!(r.mem[0o1000 + w], word(10, w));
        r.iot(0o76, 4, 2);
    }
    assert_eq!(r.wait(), FLAG);
    r.run(2 * MS);
    assert_eq!(r.b(), TIMING | FLAG);

    r.search(20, false);
    r.run(7 * MS / 10);
    r.transfer(200, 0o1000);
    let sent: Vec<u16> = (0..200).map(|i| r.mem[0o1000 + i]).collect();
    r.command(0o350);
    assert_eq!(r.wait(), FLAG);
    r.command(0);
    let tape = r.io.image(Dectape, 0).unwrap();
    let at = |i: usize| u16::from_le_bytes([tape[i * 2], tape[i * 2 + 1]]);
    assert!((0..129).all(|w| at(20 * 129 + w) == sent[w]));
    assert!((144..200).all(|w| at(21 * 129 + w - 144) == sent[w]));
}

/// The tape moves on while the processor is halted, and stops in the end zone.
#[test]
fn halted_processor() {
    let mut m = rusty8_core::Machine::new(rusty8_core::Model::E);
    m.io.attach(Dectape, 0, vec![], false, 0).unwrap();
    // TAD 205; DTCA DTXA; HLT
    for (a, w) in (0o200..).zip([0o1205, 0o6766, 0o7402, 0, 0, 0o600]) {
        m.write(a, w);
    }
    m.reset(0o200);
    m.running = true;
    for ms in 1..=1000 {
        m.run_until_lamps(ms * MS);
        if ms == 100 {
            assert!(!m.running && m.io.status(Dectape, 0, m.now).motion == -1);
        }
    }
    let s = m.io.status(Dectape, 0, m.now);
    assert!(s.motion == 0 && s.pos > 30000, "{s:?}");
}
