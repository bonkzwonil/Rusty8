//! Pictures of the panel for a look at it without a terminal, and what it costs.
//! `cargo run --release -p rusty8-panel --example snapshot -- FILE.html`

#[allow(dead_code)]
mod blink;
#[allow(dead_code)]
#[path = "../tests/model/mod.rs"]
mod model;

use model::{Screen, DEFAULT, INDEX};
use rusty8_panel::{Area, Options, Panel};
use std::fmt::Write;
use std::time::{Duration, Instant};

const FRAME: Duration = Duration::from_millis(33);

fn css(c: u32) -> String {
    const BASE: [u32; 16] = [
        0x000000, 0xaa2211, 0x22aa22, 0xaa6600, 0x2244aa, 0xaa22aa, 0x22aaaa, 0xbbbbbb, 0x555555, 0xff5544, 0x55ff55,
        0xffdd55, 0x5588ff, 0xff55ff, 0x55ffff, 0xffffff,
    ];
    let rgb = match c {
        c if c < INDEX => c,
        c if c < INDEX + 16 => BASE[(c - INDEX) as usize],
        c if c < INDEX + 232 => {
            let n = c - INDEX - 16;
            [n / 36, n / 6 % 6, n % 6].iter().fold(0, |a, v| a << 8 | if *v > 0 { 55 + 40 * v } else { 0 })
        }
        c => (8 + 10 * (c - INDEX - 232)) * 0x10101,
    };
    format!("#{rgb:06x}")
}

fn html(s: &Screen) -> String {
    let mut out = String::from("<div class=t>");
    for row in s.cells.chunks(s.w) {
        out.push_str("<div>");
        for c in row {
            let (fg, bg) = (if c.fg == DEFAULT { "#ccc".into() } else { css(c.fg) }, if c.bg == DEFAULT { "#000".into() } else { css(c.bg) });
            // block elements as terminals draw them, to the edges of the cell
            let block = match c.ch {
                '█' => "0 0 0 0",
                '▐' => "0 0 0 50%",
                '▌' => "0 50% 0 0",
                '▀' => "0 0 50% 0",
                '▄' => "50% 0 0 0",
                _ => "",
            };
            let _ = if block.is_empty() {
                write!(out, "<i style='color:{fg};background:{bg}'>{}</i>", c.ch)
            } else {
                write!(out, "<i style='background:{bg}'><b style='background:{fg};inset:{block}'></b></i>")
            };
        }
        out.push_str("</div>");
    }
    out + "</div>"
}

fn main() {
    let mut page = String::from(
        "<meta charset=utf-8><style>body{background:#333;color:#fff;font:13px sans-serif;margin:10px}
        .t{font:16px 'DejaVu Sans Mono';margin:4px 0 16px;width:max-content}.t div{display:flex}
        .t i{position:relative;font-style:normal;width:10px;height:20px;line-height:20px;text-align:center;flex:none;overflow:hidden;white-space:pre}
        .t b{position:absolute}</style>",
    );
    for (words, w, h, focus, speed) in [
        ("true", 80, 17, true, 1.0),
        ("true,block", 80, 17, false, 1.0),
        ("256", 80, 17, false, 1.0),
        ("16,block", 80, 17, true, 1.0),
        ("mono,ascii", 80, 17, true, 1.0),
        ("true,compact", 80, 8, true, 1.0),
        ("256", 80, 8, false, 1.0),
        ("16,ascii", 80, 8, false, 1.0),
        ("true", 48, 8, false, 1.0),
        ("true,noglow", 80, 17, false, 1.0),
        ("true,fps=10", 80, 17, false, 1.0),
        ("true", 80, 17, false, 10.0),
    ] {
        let mut o = Options::default();
        o.set(words).unwrap();
        let mut m = blink::machine();
        let mut p = Panel::new(o, Area { left: 0, top: 0, width: w, height: h });
        p.set_focus(focus);
        let mut s = Screen::new(w as usize, h as usize);
        let frame = if words.contains("fps") { p.interval() } else { FRAME };
        let (mut bytes, mut time, mut first, mut most) = (0, Duration::ZERO, 0, 0);
        let frames = 10_000 / frame.as_millis() as usize;
        for n in 0..frames {
            m.run_until_lamps(m.now + (frame.as_micros() as f64 * 10.0 * speed) as u64);
            p.sync(&mut m);
            let duty = m.lamps.take();
            let mut out = Vec::new();
            let t = Instant::now();
            p.update(&duty, frame);
            p.draw(&mut out);
            time += t.elapsed();
            if n == 0 {
                first = out.len();
            } else {
                bytes += out.len();
                most = most.max(out.len());
            }
            s.write(&out);
        }
        let line = format!(
            "{words:14} {w}x{h} speed {speed}: first frame {first} B, then {} B/s, at most {most} B a frame, {:.0} us CPU a frame",
            bytes / 10,
            time.as_secs_f64() * 1e6 / frames as f64
        );
        println!("{line}");
        let _ = write!(page, "{line}{}", html(&s));
    }
    std::fs::write(std::env::args().nth(1).unwrap_or("panel.html".into()), page).unwrap();
}
