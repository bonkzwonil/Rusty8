//! Data breaks light their lamps and take time from the processor.
use rusty8_core::{Machine, MediaKind, Model};

#[test]
fn dectape_read_lights_the_break_lamps() {
    let mut m = Machine::new(Model::I);
    m.io.attach(MediaKind::Dectape, 0, vec![], true, 0).unwrap();
    // 200: TAD 210; DTLB; TAD 211; DTXA; JMP .     read drive 0 into field 1, continuous
    for (a, w) in [(0o200, 0o1210), (0o201, 0o6774), (0o202, 0o1211), (0o203, 0o6764), (0o204, 0o5204), (0o210, 0o10), (0o211, 0o320)] {
        m.write(a, w);
    }
    m.reset(0o200);
    m.running = true;
    m.run_until(4_000_000);
    m.lamps.take();
    m.run_until_lamps(6_000_000);
    let l = m.lamps.take();
    let (wc, ca, brk) = (l[5 * 12 + 11], l[6 * 12], l[6 * 12 + 1]);
    // a word each 133 us, one cycle of 1.5 us: about 1 %, less the block marks
    assert!((0.008..0.0125).contains(&brk), "break {brk}");
    assert!((wc - brk).abs() < 1e-3 && (ca - brk).abs() < 1e-3, "{wc} {ca} {brk}");
}
