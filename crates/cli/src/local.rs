//! The frontend in the terminal where the program was started. It is the PDP-8 console
//! while that is not on telnet, and the operator console: with the PDP-8 console here only
//! while the machine is stopped, otherwise all the time.

use crate::console::{Editor, Event, PROMPT};
use crate::remote::{spawn, Handle};
use crate::session::{Frontend, Session, State};
use crate::{panel, term};
use rusty8_core::Machine;
use rusty8_panel::{Area, Event as PanelEvent, Panel, MOUSE_OFF, MOUSE_ON};
use std::io::{Read, Write};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

const CTRL_E: u8 = 5;
const CTRL_L: u8 = 12;
/// The function key F2 of the usual terminals
const F2: [&[u8]; 3] = [b"\x1bOQ", b"\x1b[12~", b"\x1b[[B"];
/// Lines that stay for the console below the panel
const CONSOLE_ROWS: usize = 6;

struct Screen {
    /// Standard input is a terminal, in raw mode
    tty: bool,
    /// Reading has begun; before that there is no prompt
    active: bool,
    eof: bool,
    /// A command is being executed
    busy: bool,
    state: State,
    editor: Editor,
    /// Line from a pipe, so far
    partial: Vec<u8>,
    handle: Handle,
    /// Front panel at the top; the rest of the screen is a scroll region
    panel: Option<Panel>,
    /// The panel has the keyboard
    focus: bool,
    size: (usize, usize),
    /// The PDP-8 is in the middle of an escape sequence
    escape: Escape,
}

#[derive(PartialEq, Clone, Copy)]
enum Escape {
    No,
    Start,
    Sequence,
}

impl Escape {
    fn after(self, text: &[u8]) -> Escape {
        text.iter().fold(self, |e, b| match (e, b) {
            (_, 0o33) => Escape::Start,
            (Escape::Start, b'[') => Escape::Sequence,
            (Escape::Sequence, 0x20..=0x3f) => Escape::Sequence,
            _ => Escape::No,
        })
    }
}

impl Screen {
    /// Keys go to the command line, not to the PDP-8.
    fn prompting(&self) -> bool {
        !(self.state.running && self.state.console_here)
    }

    fn write(&mut self, b: &[u8]) {
        let mut o = std::io::stdout();
        if o.write_all(b).and_then(|()| o.flush()).is_err() && self.state.console_here {
            self.handle.send(|s| s.quit = true); // nobody is listening any more
        }
    }

    /// Divide the screen anew: panel, scroll region, command line.
    fn divide(&mut self) {
        self.size = term::size();
        let (w, h) = self.size;
        let Some(p) = &mut self.panel else { return };
        p.resize(Area { left: 0, top: 0, width: w as u16, height: h.saturating_sub(CONSOLE_ROWS) as u16 });
        let top = p.size().1 as usize + 1;
        self.write(format!("\x1b[r\x1b[0m\x1b[2J\x1b[{top};{h}r\x1b[{top};1H").as_bytes());
        self.escape = Escape::No;
        if self.prompting() && !self.busy {
            self.prompt();
        }
    }

    fn show_panel(&mut self) {
        match self.state.panel.clone() {
            Some(o) if self.tty && self.active => {
                self.panel = Some(Panel::new(o, Area { left: 0, top: 0, width: 80, height: 24 }));
                self.divide();
            }
            Some(_) => {}
            None => self.close_panel(),
        }
    }

    /// Give the whole screen back to the console.
    fn close_panel(&mut self) {
        self.set_focus(false);
        if self.panel.take().is_some() {
            let h = term::size().1;
            self.write(format!("\x1b[r\x1b[0m\x1b[{h};1H\r\n").as_bytes());
        }
    }

    fn set_focus(&mut self, on: bool) {
        let Some(p) = &mut self.panel else { return };
        p.set_focus(on);
        if on != self.focus {
            self.focus = on;
            self.write(if on { MOUSE_ON } else { MOUSE_OFF });
        }
    }

    fn flush(&mut self) {
        let s = std::mem::take(&mut self.editor.out);
        self.write(s.as_bytes());
    }

    fn prompt(&mut self) {
        if self.tty {
            self.editor.draw(term::size().0);
            self.flush();
        } else if !self.eof {
            self.write(PROMPT.as_bytes());
        }
    }

    /// Lines of text where no command line has to be saved.
    fn plain(&mut self, text: &str) {
        if self.tty && self.active {
            self.editor.plain(text);
            self.flush();
        } else if !text.is_empty() {
            self.write(format!("{}\n", text.trim_end_matches('\n')).as_bytes());
        }
    }

    fn message(&mut self, text: &str) {
        if !self.tty && !self.state.console_here {
            // a service without a terminal: this is its log
            text.lines().for_each(|l| eprintln!("{}: {l}", env!("CARGO_BIN_NAME")));
        } else if !self.active || self.busy {
            self.plain(text);
        } else if self.tty && self.prompting() {
            self.editor.above(text, term::size().0);
            self.flush();
        } else {
            self.plain(&format!("\n{text}")); // the PDP-8 may have left the cursor anywhere
        }
    }
}

type Shared = Arc<Mutex<Screen>>;

fn lock(s: &Shared) -> MutexGuard<'_, Screen> {
    s.lock().unwrap_or_else(|e| e.into_inner())
}

pub struct Local(Shared);

impl Frontend for Local {
    fn output(&mut self, line: usize, text: &[u8]) {
        let mut s = lock(&self.0);
        if line != 0 || !s.state.console_here {
            return;
        }
        if s.tty && s.active && s.prompting() {
            s.message(&String::from_utf8_lossy(text));
        } else {
            s.escape = s.escape.after(text);
            s.write(text);
            // the program may have cleared the screen
            if text.contains(&0o33) {
                if let Some(p) = &mut s.panel {
                    p.redraw();
                }
            }
        }
    }

    fn wants_frames(&self) -> bool {
        lock(&self.0).panel.is_some()
    }

    fn frame(&mut self, m: &mut Machine, lamps: &[f32; 96], dt: Duration) {
        let mut s = lock(&self.0);
        if s.panel.is_some() && term::size() != s.size {
            s.divide();
        }
        let whole = s.escape == Escape::No;
        let Some(p) = &mut s.panel else { return };
        p.sync(m);
        p.update(lamps, dt);
        if whole {
            let mut out = Vec::new();
            p.draw(&mut out);
            s.write(&out);
        }
    }

    fn message(&mut self, text: &str) {
        lock(&self.0).message(text);
    }

    fn state(&mut self, state: State) {
        let mut s = lock(&self.0);
        let before = s.prompting();
        let changed = s.state.panel != state.panel;
        s.state = state;
        if changed {
            s.show_panel();
        }
        if s.active && !s.busy && s.prompting() && !before {
            s.prompt();
            if s.eof {
                s.handle.send(end_if_alone);
            }
        }
    }

    fn describe(&self) -> Option<String> {
        Some(if lock(&self.0).state.console_here { "console: this terminal" } else { "" }.into())
    }
}

impl Drop for Local {
    fn drop(&mut self) {
        let mut s = lock(&self.0);
        if s.tty && s.active {
            s.close_panel();
            term::raw(false);
            s.write(b"\r\n");
        }
    }
}

impl Local {
    pub fn new(s: &Session) -> Local {
        Local(Arc::new(Mutex::new(Screen {
            tty: s.has_terminal,
            active: false,
            eof: false,
            busy: false,
            state: State { running: false, console_here: true, panel: None },
            editor: Editor::default(),
            partial: Vec::new(),
            handle: s.handle.clone(),
            panel: None,
            focus: false,
            size: (80, 24),
            escape: Escape::No,
        })))
    }

    /// Greet, show the text so far, subscribe, and begin to read.
    pub fn start(self, s: &mut Session, text: &str) -> Result<(), String> {
        let screen = self.0.clone();
        let mut l = lock(&screen);
        l.state = State { running: s.m.running, console_here: s.console_here, panel: s.panel.clone() };
        if !text.is_empty() {
            l.message(text);
        }
        if l.tty {
            let how = if s.console_here { "Ctrl-E: command prompt." } else { "Operator console; `help` lists the commands." };
            l.plain(&format!("PDP-8/{:?}. {how}", s.m.model));
            if !s.m.running {
                l.plain("Nothing to run yet. For example: attach rk0 os8.rk05, then boot rk0; or help.");
            }
            term::raw(true);
        }
        l.active = true;
        l.show_panel();
        if l.prompting() && l.panel.is_none() && (l.tty || s.console_here) {
            l.prompt();
        }
        drop(l);
        s.subscribe(Box::new(self));
        let h = s.handle.clone();
        spawn("terminal", move || {
            let _ = read(h, screen);
        })
    }
}

fn read(h: Handle, screen: Shared) -> Option<()> {
    let mut b = [0; 4096];
    let mut input = std::io::stdin();
    while let Ok(n @ 1..) = input.read(&mut b) {
        let mut rest = b[..n].to_vec();
        while !rest.is_empty() {
            let screen = screen.clone();
            rest = h.with(move |s| {
                let used = keys(s, &screen, &rest);
                rest.split_off(used)
            })?;
        }
    }
    h.send(move |s| {
        let partial = std::mem::take(&mut lock(&screen).partial);
        if !partial.is_empty() {
            command(s, &screen, &String::from_utf8_lossy(&partial));
        }
        lock(&screen).eof = true;
        end_if_alone(s);
    });
    Some(())
}

/// At the end of the input: without anybody else to give commands, that is the end.
fn end_if_alone(s: &mut Session) {
    if s.console_here && !s.m.running && s.frontends() == 1 {
        s.quit = true;
    }
}

/// Handle keys up to a point where the machine must go on first. Returns their number.
fn keys(s: &mut Session, screen: &Shared, bytes: &[u8]) -> usize {
    let running = s.m.running;
    let tty = lock(screen).tty;
    if lock(screen).panel.is_some() {
        let focus = lock(screen).focus;
        if F2.contains(&bytes) {
            lock(screen).set_focus(!focus);
            return bytes.len();
        }
        if focus {
            panel_keys(s, screen, bytes);
            return bytes.len();
        }
        if bytes == [CTRL_L] && !(s.m.running && s.console_here) {
            lock(screen).divide();
            return 1;
        }
    }
    for (i, &b) in bytes.iter().enumerate() {
        if s.m.running && s.console_here {
            if b == CTRL_E {
                s.halt();
            } else {
                // a line end in a file or pipe stands for the RETURN key
                s.type_bytes(0, &[if b == b'\n' && !tty { b'\r' } else { b }]);
            }
        } else {
            let mut l = lock(screen);
            let event = if tty {
                let e = l.editor.key(b, term::size().0);
                l.flush();
                e
            } else if b == b'\n' {
                let line = std::mem::take(&mut l.partial);
                Some(Event::Line(String::from_utf8_lossy(&line).into_owned()))
            } else {
                if b != CTRL_E {
                    l.partial.push(b);
                }
                None
            };
            drop(l);
            match event {
                Some(Event::Line(line)) => command(s, screen, &line),
                Some(Event::End) if s.console_here => command(s, screen, "exit"),
                Some(Event::End) => s.message("`exit` ends the PDP-8 and this program."),
                None => {}
            }
        }
        if s.quit || s.m.running != running {
            return i + 1;
        }
    }
    bytes.len()
}

/// Keys while the panel has the keyboard. A terminal sends a sequence in one piece, so an
/// Esc at the end is the key.
fn panel_keys(s: &mut Session, screen: &Shared, bytes: &[u8]) {
    let mut l = lock(screen);
    let Some(p) = &mut l.panel else { return };
    let mut events = p.input(bytes);
    if bytes.last() == Some(&0o33) {
        events.append(&mut p.input_idle());
    }
    let leave = events.contains(&PanelEvent::Leave);
    panel::apply(s, p, events);
    if leave {
        l.set_focus(false);
    }
}

fn command(s: &mut Session, screen: &Shared, line: &str) {
    lock(screen).busy = true;
    let mut out = String::new();
    if let Err(e) = s.command(line, &mut out) {
        out += &e;
    }
    let mut l = lock(screen);
    l.busy = false;
    l.plain(&out);
    if !s.quit && !(s.m.running && s.console_here) {
        l.prompt();
    }
}
