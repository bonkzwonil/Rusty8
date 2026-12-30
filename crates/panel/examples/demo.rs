//! The panel on the local terminal, with a small blinking program.
//! `cargo run -p rusty8-panel --example demo -- [settings]`, for instance `-- 256,block,fps=15`

mod blink;

use rusty8_core::TICKS_PER_SEC;
use rusty8_panel::{Area, Event, Options, Panel, MOUSE_OFF, MOUSE_ON};
use std::io::{Read, Write};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

fn stty(args: &[&str]) -> Option<String> {
    let out = Command::new("stty").args(args).stdin(Stdio::inherit()).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// Lines and columns
fn size() -> (u16, u16) {
    let s = stty(&["size"]).unwrap_or_default();
    let mut n = s.split(' ').filter_map(|v| v.parse().ok()).filter(|v| *v > 0);
    (n.next().unwrap_or(24), n.next().unwrap_or(80))
}

/// Puts the terminal back, whatever happens.
struct Raw(String);

impl Drop for Raw {
    fn drop(&mut self) {
        let mut out = std::io::stdout();
        let _ = out.write_all(MOUSE_OFF);
        let _ = out.write_all(b"\x1b[m\x1b[?25h\x1b[?1049l");
        let _ = out.flush();
        stty(&[&self.0]);
    }
}

fn main() {
    let mut options = Options::detect(|n| std::env::var(n).ok());
    if let Err(e) = options.set(&std::env::args().skip(1).collect::<Vec<_>>().join(" ")) {
        return eprintln!("{e}");
    }
    let Some(old) = stty(&["-g"]) else { return eprintln!("standard input is not a terminal") };
    let _raw = Raw(old);
    stty(&["raw", "-echo", "min", "0", "time", "0"]);

    let mut m = blink::machine();
    let area = |(height, width)| Area { left: 0, top: 0, width, height };
    let mut now = size();
    let mut panel = Panel::new(options, area(now));
    panel.set_focus(true);
    let mut out = [MOUSE_ON, b"\x1b[?1049h\x1b[?25l\x1b[2J"].concat();
    let (mut last, mut second) = (Instant::now(), Instant::now());
    let (mut idle, mut bytes, mut busy) = (0, 0, Duration::ZERO);
    loop {
        let mut keys = [0; 256];
        let n = std::io::stdin().read(&mut keys).unwrap_or(0);
        idle = if n > 0 { 0 } else { idle + 1 };
        let events = if idle == 2 { panel.input_idle() } else { panel.input(&keys[..n]) };
        for e in events {
            if e == Event::Leave {
                return;
            }
            panel.apply(e, &mut m);
        }

        let dt = last.elapsed();
        last = Instant::now();
        let end = m.now + (dt.as_secs_f64().min(0.1) * TICKS_PER_SEC as f64) as u64;
        panel.sync(&mut m);
        m.run_until_lamps(if m.running { end } else { m.now + 10 }); // a halted machine shows its state
        let duty = m.lamps.take();

        let t = Instant::now();
        panel.update(&duty, dt);
        panel.draw(&mut out);
        busy += t.elapsed();
        bytes += out.len();
        if second.elapsed() >= Duration::from_secs(1) {
            let new = size();
            if new != now {
                now = new;
                panel.resize(area(now));
                out.extend_from_slice(b"\x1b[2J");
            } else if now.0 > panel.size().1 + 1 {
                let (kb, ms) = (bytes as f64 / 1000.0, busy.as_secs_f64() * 1000.0);
                let _ = write!(out, "\x1b[{};1H\x1b[m{kb:.1} kB/s, {ms:.1} ms of CPU time a second for the panel\x1b[K", panel.size().1 + 2);
            }
            (second, bytes, busy) = (Instant::now(), 0, Duration::ZERO);
        }
        let mut tty = std::io::stdout();
        if tty.write_all(&out).and_then(|()| tty.flush()).is_err() {
            return;
        }
        out.clear();
        std::thread::sleep(panel.interval().saturating_sub(last.elapsed()));
    }
}
