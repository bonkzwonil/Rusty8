//! SING STEP: single memory cycles must add up to the same instructions.
use rusty8_core::{panel::Key, Machine, Model};

fn random_machine(seed: u32, model: Model) -> Machine {
    let mut m = Machine::new(model);
    let mut x = seed.wrapping_mul(2654435761) | 1;
    for a in 0..0o20000 {
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        // mostly memory reference instructions, no HLT
        let w = (x >> 8) as u16 & 0o7777;
        m.write(a, if w & 0o7402 == 0o7402 { w & !2 } else { w });
    }
    m.reset(0o200);
    m
}

#[test]
fn cycles_add_up_to_instructions() {
    for seed in 0..200 {
        for model in [Model::I, Model::E] {
            let (mut a, mut b) = (random_machine(seed, model), random_machine(seed, model));
            for n in 0..300 {
                a.key(Key::SingInst);
                let mut cycles = 0;
                loop {
                    b.key(Key::SingStep);
                    cycles += 1;
                    if b.cpu.pending.is_none() {
                        break;
                    }
                }
                assert!(cycles <= 3);
                assert_eq!((&a.cpu, a.now, a.icount), (&b.cpu, b.now, b.icount), "seed {seed}, instruction {n}");
            }
            assert!(a.mem == b.mem, "seed {seed}");
        }
    }
}

/// CONT in the middle of an instruction finishes it first.
#[test]
fn run_on_from_the_middle() {
    let mut m = Machine::new(Model::I);
    for (a, w) in [(0o200, 0o1610), (0o201, 0o7402), (0o210, 0o300), (0o300, 5)] {
        m.write(a, w);
    }
    m.reset(0o200);
    m.key(Key::SingStep);
    m.key(Key::SingStep);
    assert_eq!((m.cpu.ma, m.cpu.lac), (0o210, 0));
    m.key(Key::Cont);
    m.run_until(m.now + 1000);
    assert_eq!((m.running, m.cpu.pc, m.cpu.lac), (false, 0o202, 5));
}
