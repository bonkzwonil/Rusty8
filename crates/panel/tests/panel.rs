#[allow(dead_code)]
#[path = "../examples/blink/mod.rs"]
mod blink;
mod model;

use model::Screen;
use rusty8_core::panel::Key;
use rusty8_panel::{Area, Depth, Event, Glyphs, Options, Panel, Switches};
use std::time::Duration;

const FRAME: Duration = Duration::from_millis(33);
const FULL: Area = Area { left: 0, top: 0, width: 80, height: 24 };

fn options(words: &str) -> Options {
    let mut o = Options::default();
    o.set(words).unwrap();
    o
}

fn draw(p: &mut Panel) -> Vec<u8> {
    let mut out = Vec::new();
    p.draw(&mut out);
    out
}

fn sr(e: Option<&Event>) -> u16 {
    match e {
        Some(Event::Switches(s)) => s.sr,
        e => panic!("{e:?}"),
    }
}

/// The changes added up are the same picture as one drawn at once, in every mode.
#[test]
fn changes_add_up() {
    for depth in ["true", "true,noglow", "256", "16", "mono"] {
        for glyphs in ["circle", "block", "ascii"] {
            for (width, height) in [(80, 24), (80, 10), (50, 8)] {
                let mut p = Panel::new(options(&format!("{depth},{glyphs}")), Area { left: 3, top: 2, width, height });
                let (mut m, mut s) = (blink::machine(), Screen::new(90, 30));
                s.state = (7, 28, 1, 2);
                for n in 0..60 {
                    m.run_until_lamps(m.now + 330_000);
                    p.sync(&mut m);
                    p.update(&m.lamps.take(), FRAME);
                    match n {
                        20 => p.set_focus(true),
                        25 => drop(p.input(b"7 \x1b[C s")),
                        40 => p.set_focus(false),
                        _ => {}
                    }
                    if n % 7 != 3 {
                        s.write(&draw(&mut p)); // skipped frames are made up for
                    }
                    assert_eq!(s.state, (7, 28, 1, 2), "cursor and attributes");
                }
                s.write(&draw(&mut p));
                p.redraw();
                let mut whole = Screen::new(90, 30);
                whole.write(&draw(&mut p));
                assert!(s.cells == whole.cells, "{depth} {glyphs} {width}x{height}");
                if depth == "mono" {
                    assert!(s.cells.iter().all(|c| c.fg == model::DEFAULT && c.bg == model::DEFAULT));
                }
                if glyphs == "ascii" {
                    assert!(s.cells.iter().all(|c| c.ch.is_ascii()));
                }
            }
        }
    }
}

#[test]
fn stays_in_its_area() {
    for size in ["auto", "full", "compact"] {
        for width in [0, 1, 5, 23, 24, 30, 47, 48, 49, 79, 80, 81, 200] {
            for height in [0, 1, 2, 7, 8, 9, 16, 17, 18, 40] {
                let area = Area { left: 4, top: 3, width, height };
                let mut p = Panel::new(options(size), area);
                p.set_focus(true);
                p.update(&[1.0; 96], FRAME);
                let mut s = Screen::new(210, 50);
                s.write(&draw(&mut p));
                p.input(b"\x1b[D\x1b[C\x1b[C 7\x1b[<0;30;20M");
                s.write(&draw(&mut p));
                let (w, h) = p.size();
                assert!(w <= width && h <= height);
                for (i, touched) in s.touched.iter().enumerate() {
                    let (x, y) = (i % 210, i / 210);
                    let inside = (4..4 + w as usize).contains(&x) && (3..3 + h as usize).contains(&y);
                    assert_eq!(*touched, inside, "{size} {width}x{height} at {x},{y}");
                }
            }
        }
    }
}

#[test]
fn quiet_when_nothing_changes() {
    let mut p = Panel::new(options("true"), FULL);
    p.update(&[0.4; 96], Duration::from_secs(5));
    assert!(!draw(&mut p).is_empty());
    for n in 0..100 {
        // a little noise of the samples
        p.update(&[0.4 + 0.004 * (n % 3) as f32; 96], FRAME);
        assert!(draw(&mut p).is_empty());
    }
    p.update(&[0.0; 96], Duration::from_secs(5));
    let mut s = Screen::new(80, 24);
    p.redraw();
    s.write(&draw(&mut p));
    let mut dark = Screen::new(80, 24);
    dark.write(&draw(&mut Panel::new(options("true"), FULL)));
    assert!(s.cells == dark.cells);
}

#[test]
fn keys() {
    let mut p = Panel::new(options("true"), FULL);
    assert_eq!(sr(p.input(b"1234").last()), 0o1234);
    assert_eq!(sr(p.input(b" ").last()), 0o5234); // the cursor begins at bit 0
    assert_eq!(p.input(b"\x1b[B").len(), 1); // down
    assert_eq!(p.input(b"\x1b[B"), []); // is down already
    assert_eq!(p.switches().sr, 0o1234);
    p.input(b"\x1bOD5"); // to the field switches, cursor key in application mode
    assert_eq!(p.switches(), Switches { sr: 0o1234, ifl: 5, ..Default::default() });
    let keys = [Key::Start, Key::LoadAdd, Key::Dep, Key::Exam, Key::Cont, Key::Stop].map(Event::Key);
    assert_eq!(p.input(b"sldeCH"), keys);
    assert!(matches!(p.input(b"i")[..], [Event::Switches(Switches { sing_inst: true, .. })]));
    assert_eq!(p.input(b"q\x03"), [Event::Leave; 2]);
}

#[test]
fn sequences_in_pieces() {
    // every division of the input gives the same events
    let input = b"\x1b[C \x1b[<0;66;16M\x1b[<0;66;16m\x1b[3~7\x1b[<64;5;5M\x1b\x1b";
    let run = |cuts: &[usize]| {
        let mut p = Panel::new(options("true"), FULL);
        let mut from = 0;
        let mut events = vec![];
        for to in cuts.iter().copied().chain([input.len()]) {
            events.extend(p.input(&input[from..to]));
            from = to;
        }
        events
    };
    let whole = run(&[]);
    assert_eq!(whole.len(), 4);
    assert_eq!((sr(whole.first()), whole[1], sr(whole.get(2)), whole[3]), (0o2000, Event::Key(Key::Exam), 0o0007, Event::Leave));
    for a in 0..input.len() {
        for b in a..input.len() {
            assert_eq!(run(&[a, b]), whole, "{a} {b}");
        }
    }
    let mut p = Panel::new(options("true"), FULL);
    assert_eq!(p.input(b"\x1b"), []);
    assert_eq!(p.input_idle(), [Event::Leave]);
    assert_eq!(p.input_idle(), []);
}

#[test]
fn mouse_apart_from_other_input() {
    let input = b"ab\x1b[<0;20;16Mc\x1b[A\x1b\x1b[<0;20;16M\x1b[<x";
    for a in 0..input.len() {
        let mut p = Panel::new(options("true"), FULL);
        let mut rest = vec![];
        let mut events = p.split_mouse(&input[..a], &mut rest);
        events.extend(p.split_mouse(&input[a..], &mut rest));
        assert_eq!((events.len(), sr(events.first()), sr(events.last())), (2, 0o4000, 0));
        assert_eq!(rest, b"abc\x1b[A\x1b\x1b[<x");
        p.split_mouse(b"\x1b", &mut rest);
        assert_eq!(rest.len(), 11);
        p.split_idle(&mut rest);
        assert_eq!(rest.len(), 12);
    }
}

#[test]
fn works_the_machine() {
    let mut m = rusty8_core::Machine::new(rusty8_core::Model::I);
    let mut p = Panel::new(options("true"), FULL);
    // deposit CLA CLL IAC; HLT, look at it, run it
    for e in p.input(b"0200l7301d7402d0200le0200l") {
        p.apply(e, &mut m);
    }
    assert_eq!((m.cpu.pc, m.cpu.mb, m.read(0o201)), (0o200, 0o7301, 0o7402));
    for e in p.input(b"is") {
        p.apply(e, &mut m); // one instruction at a time
    }
    assert_eq!((m.cpu.pc, m.cpu.lac, m.running), (0o201, 1, false));
    for e in p.input(b"ic") {
        p.apply(e, &mut m);
    }
    assert!(m.running);
    m.sr = 0o1111;
    p.sync(&mut m);
    assert_eq!(p.switches().sr, 0o1111);
}

#[test]
fn detection() {
    let look = |vars: &[(&str, &str)]| {
        let o = Options::detect(|n| vars.iter().find(|v| v.0 == n).map(|v| v.1.to_string()));
        (o.depth, o.glyphs)
    };
    let utf = ("LANG", "de_DE.UTF-8");
    assert_eq!(look(&[]), (Depth::Mono, Glyphs::Ascii));
    assert_eq!(look(&[("TERM", "xterm-256color"), ("COLORTERM", "truecolor"), utf]), (Depth::True, Glyphs::Circle));
    assert_eq!(look(&[("TERM", "xterm-256color"), utf, ("LC_ALL", "C")]), (Depth::C256, Glyphs::Ascii));
    assert_eq!(look(&[("TERM", "linux"), utf]), (Depth::C16, Glyphs::Block));
    assert_eq!(look(&[("TERM", "VT100")]), (Depth::Mono, Glyphs::Ascii));
    assert_eq!(look(&[("TERM", "xterm-256color"), ("NO_COLOR", "1"), utf]), (Depth::Mono, Glyphs::Circle));
    assert!(Options::default().set("fps=0").is_err() && Options::default().set("blue").is_err());
}
