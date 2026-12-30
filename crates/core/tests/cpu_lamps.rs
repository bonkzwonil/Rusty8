//! Lamp times: the sums must agree with the states a program goes through.
use rusty8_core::{panel::COLS, Machine, Model};

#[test]
fn duty_cycles() {
    let mut m = Machine::new(Model::E);
    // 200: TAD 300; JMP 200 = fetch, execute, fetch
    m.write(0o200, 0o1300);
    m.write(0o201, 0o5200);
    m.write(0o300, 0);
    m.reset(0o200);
    m.cpu.mq = 0o4321;
    m.running = true;
    m.run_until_lamps(36 * 1000);
    let l = m.lamps.take();
    let near = |row: usize, col: usize, x: f32| {
        let v = l[row * COLS + col];
        assert!((v - x).abs() < 0.001, "row {row} lamp {col}: {v}, not {x}");
    };
    near(5, 1, 2.0 / 3.0); // TAD
    near(5, 5, 1.0 / 3.0); // JMP
    near(5, 8, 2.0 / 3.0); // FETCH
    near(5, 9, 1.0 / 3.0); // EXECUTE
    near(1, 4, 1.0); // MA bit 0200: 200, 300 and 201 have it
    near(1, 5, 1.0 / 3.0); // MA bit 0100 only for 300
    near(1, 11, 1.0 / 3.0); // MA bit 1 only for 201
    for col in 0..COLS {
        near(4, col, (0o4321 >> (11 - col) & 1) as f32); // MQ
        near(3, col, 0.0); // AC
    }
    near(6, 4, 1.0); // RUN
    assert!(m.lamps.take().iter().all(|x| *x == 0.0));
}

/// A character being printed is finished although the machine has halted.
#[test]
fn devices_go_on_while_halted() {
    let mut m = Machine::new(Model::E);
    m.write(0o200, 0o6046); // TLS
    m.write(0o201, 0o7402);
    m.reset(0o200);
    m.running = true;
    m.run_until_lamps(1000);
    assert!(!m.running && !m.io.irq);
    assert_eq!(m.now, 1000);
    m.run_until_lamps(20_000);
    assert!(m.io.irq);
    assert_eq!(m.now, 20_000);
}
