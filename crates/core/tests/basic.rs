use rusty8_core::{panel::Key, Machine, Model};

/// Prints "HI" with the usual TLS / TSF / JMP .-1 loop, toggled in at the panel.
#[test]
fn toggle_in_and_print() {
    let mut m = Machine::new(Model::I);
    m.sr = 0o200;
    m.key(Key::LoadAdd);
    // 200: CLA; TAD I 10; SNA; HLT; TLS; TSF; JMP .-1; JMP 200
    for w in [0o7200, 0o1410, 0o7450, 0o7402, 0o6046, 0o6041, 0o5205, 0o5200] {
        m.sr = w;
        m.key(Key::Dep);
    }
    m.write(0o10, 0o277);
    m.write(0o300, 0o310);
    m.write(0o301, 0o311);
    m.sr = 0o200;
    m.key(Key::LoadAdd);
    m.key(Key::Start);
    m.run_until_lamps(1_000_000);
    assert!(!m.running);
    assert_eq!(m.io.take_output(0), [0o310, 0o311]);
    assert_eq!(m.cpu.pc, 0o204);
}
