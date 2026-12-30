//! The front panel (crate rusty8-panel) alone on a telnet connection, for a window of its
//! own. The panel above the local terminal is in local.rs.

use crate::remote::{spawn, Handle};
use crate::session::{Frontend, Session};
use crate::telnet::{double_iac, lock, serve, Telnet};
use rusty8_core::Machine;
use rusty8_panel::{Area, Event, Options, Panel, LAMPS, MOUSE_OFF, MOUSE_ON};
use std::io::{Read, Write};
use std::net::{Shutdown, SocketAddr, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, SyncSender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const MAX_VIEWERS: usize = 8;

/// What the local terminal can show, changed by the user's `words`.
pub fn options(words: &str) -> Result<Options, String> {
    let mut o = Options::detect(|n| std::env::var(n).ok());
    o.set(words).map(|()| o)
}

/// For a telnet client only TERM is known; whatever is not an old VT takes UTF-8.
fn remote_options(term: &str, words: &str) -> Options {
    let mut o = Options::detect(|n| match n {
        "TERM" => Some(term.to_string()),
        "LANG" if !term.is_empty() && !term.to_lowercase().starts_with("vt") => Some("C.UTF-8".into()),
        _ => None,
    });
    let _ = o.set(words); // checked in `open`
    o
}

struct Port {
    addr: SocketAddr,
    viewers: Arc<AtomicUsize>,
}

impl Frontend for Port {
    fn describe(&self) -> Option<String> {
        let n = self.viewers.load(Ordering::Relaxed);
        Some(format!("panel: telnet {} {}, {n} connected", self.addr.ip(), self.addr.port()))
    }
}

pub fn open(s: &mut Session, addr: SocketAddr, words: &str, out: &mut String) -> Result<(), String> {
    Options::default().set(words)?;
    let viewers = Arc::new(AtomicUsize::new(0));
    let (h, n, words) = (s.handle.clone(), viewers.clone(), words.to_string());
    let addr = serve(addr, s.handle.clone(), move |stream| {
        if n.fetch_add(1, Ordering::Relaxed) < MAX_VIEWERS {
            session(stream, &words, h.clone());
        }
        n.fetch_sub(1, Ordering::Relaxed);
    })?;
    *out += &format!("panel: telnet {} {}\n", addr.ip(), addr.port());
    s.subscribe(Box::new(Port { addr, viewers }));
    Ok(())
}

/// Frontend for one connection. It ends when the reading thread clears `open`.
struct Viewer {
    panel: Arc<Mutex<Panel>>,
    tx: SyncSender<Vec<u8>>,
    open: Arc<AtomicBool>,
    /// The last frame is not yet written
    busy: Arc<AtomicBool>,
}

impl Frontend for Viewer {
    fn describe(&self) -> Option<String> {
        self.open.load(Ordering::Relaxed).then(String::new)
    }
    fn wants_frames(&self) -> bool {
        self.open.load(Ordering::Relaxed)
    }
    fn frame(&mut self, m: &mut Machine, lamps: &[f32; LAMPS], dt: Duration) {
        let mut p = lock(&self.panel);
        p.sync(m);
        p.update(lamps, dt);
        if self.busy.load(Ordering::Acquire) {
            return; // the next frame has all the changes, too
        }
        let mut out = Vec::new();
        p.draw(&mut out);
        if !out.is_empty() {
            self.busy.store(true, Ordering::Release);
            let _ = self.tx.try_send(out);
        }
    }
}

fn session(mut s: TcpStream, words: &str, h: Handle) -> Option<()> {
    s.set_nodelay(true).ok()?;
    s.set_write_timeout(Some(Duration::from_secs(10))).ok()?;
    let mut t = Telnet::for_panel();
    let area = |(width, height)| Area { left: 0, top: 0, width, height };
    let mut p = Panel::new(remote_options("", words), area((80, 24)));
    p.set_focus(true);
    let panel = Arc::new(Mutex::new(p));
    let (tx, rx) = mpsc::sync_channel::<Vec<u8>>(8);
    let (open, busy) = (Arc::new(AtomicBool::new(true)), Arc::new(AtomicBool::new(false)));
    let mut w = s.try_clone().ok()?;
    w.write_all(&t.greeting()).ok()?;
    w.write_all(&[MOUSE_ON, b"\x1b[2J"].concat()).ok()?;
    let sent = busy.clone();
    spawn("panel out", move || {
        // replies to the client go this way, too: telnet commands begin with IAC, frames do not
        for b in rx {
            let is_reply = b[0] == 255;
            if w.write_all(&if is_reply { b } else { double_iac(&b) }).is_err() {
                break;
            }
            if !is_reply {
                sent.store(false, Ordering::Release);
            }
        }
        let _ = w.write_all(&[MOUSE_OFF, b"\x1b[0m\x1b[2J\x1b[H\x1b[?25h"].concat());
        let _ = w.shutdown(Shutdown::Both);
    })
    .ok()?;
    let v = Viewer { panel: panel.clone(), tx: tx.clone(), open: open.clone(), busy };
    h.with(move |s| s.subscribe(Box::new(v)))?;
    let mut b = [0; 1024];
    let mut leave = false;
    while !leave {
        let events = match s.read(&mut b) {
            Ok(0) => break,
            Ok(n) => {
                let mut reply = Vec::new();
                let keys = t.receive(&b[..n], &mut reply);
                let mut p = lock(&panel);
                let (term, size) = (t.term.take(), t.size.take());
                if let Some(term) = &term {
                    p.set_options(remote_options(term, words));
                }
                if let Some(size) = size {
                    p.resize(area(size));
                }
                if term.is_some() || size.is_some() {
                    let _ = tx.try_send(b"\x1b[0m\x1b[2J".into());
                    p.redraw();
                }
                if !reply.is_empty() {
                    let _ = tx.try_send(reply);
                }
                let _ = s.set_read_timeout(Some(Duration::from_millis(50)));
                p.input(&keys)
            }
            // quiet after some input: a lone Esc is complete
            Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {
                let _ = s.set_read_timeout(None);
                lock(&panel).input_idle()
            }
            Err(_) => break,
        };
        leave = events.contains(&Event::Leave);
        if !events.is_empty() {
            let panel = panel.clone();
            h.with(move |s| apply(s, &lock(&panel), events))?;
        }
    }
    open.store(false, Ordering::Relaxed);
    h.send(|s| drop(s.descriptions())); // removes this frontend
    Some(())
}

/// Do what keys and switches of a panel say.
pub fn apply(s: &mut Session, panel: &Panel, events: Vec<Event>) {
    for e in events {
        if e == Event::Key(rusty8_core::panel::Key::Stop) {
            s.halt();
        }
        panel.apply(e, &mut s.m);
    }
}

#[test]
fn choice_of_the_picture() {
    use rusty8_panel::{Depth, Glyphs};
    let o = |t, w| remote_options(t, w);
    assert_eq!((o("", "").depth, o("", "").glyphs), (Depth::Mono, Glyphs::Ascii));
    assert_eq!((o("XTERM-256COLOR", "").depth, o("xterm-256color", "").glyphs), (Depth::C256, Glyphs::Circle));
    assert_eq!(o("vt100", "").glyphs, Glyphs::Ascii);
    assert_eq!(o("xterm", "true,ascii").glyphs, Glyphs::Ascii);
}
