//! Terminals over TCP: one port per KL8-E line, with the little of telnet that makes a
//! client send single characters and leave echoing to the PDP-8.

use crate::remote::{spawn, Handle};
use crate::session::{Frontend, Session, Tty};
use std::collections::VecDeque;
use std::io::{Read, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, SyncSender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

const IAC: u8 = 255;
const DONT: u8 = 254;
const DO: u8 = 253;
const WONT: u8 = 252;
const WILL: u8 = 251;
const SB: u8 = 250;
const AYT: u8 = 246;
const IP: u8 = 244;
const SE: u8 = 240;

const BINARY: u8 = 0;
const ECHO: u8 = 1;
const SGA: u8 = 3;
const TERM: u8 = 24;
const SIZE: u8 = 31;

/// `PORT` on this computer only, or `ADDR:PORT`
pub fn address(s: &str) -> Result<SocketAddr, String> {
    match s.parse::<u16>() {
        Ok(port) => Ok(SocketAddr::from(([127, 0, 0, 1], port))),
        Err(_) => s.parse().map_err(|_| format!("{s}: not [ADDR:]PORT")),
    }
}

#[derive(Default, PartialEq, Debug)]
enum State {
    #[default]
    Data,
    Cr,
    Iac,
    /// After WILL, WONT, DO, DONT
    Option(u8),
    Sub,
    SubIac,
}

/// What a client sends, taken apart.
pub struct Telnet {
    /// All 8 bits both ways
    binary: bool,
    /// Ask for name and size of the terminal; they arrive in `term` and `size`
    ask: bool,
    state: State,
    sub: Vec<u8>,
    pub term: Option<String>,
    pub size: Option<(u16, u16)>,
}

impl Telnet {
    pub fn new(binary: bool) -> Self {
        Telnet { binary, ask: false, state: State::Data, sub: Vec::new(), term: None, size: None }
    }

    /// For the front panel, which wants to know the terminal.
    pub fn for_panel() -> Self {
        Telnet { ask: true, ..Self::new(true) }
    }

    /// Sent first: we echo (so the client does not) and want no line mode.
    pub fn greeting(&self) -> Vec<u8> {
        let mut v = vec![IAC, WILL, ECHO, IAC, WILL, SGA, IAC, DO, SGA];
        if self.binary {
            v.extend([IAC, WILL, BINARY, IAC, DO, BINARY]);
        }
        if self.ask {
            v.extend([IAC, DO, TERM, IAC, DO, SIZE]);
        }
        v
    }

    fn offered(&self, opt: u8) -> bool {
        opt == SGA || opt == BINARY && self.binary
    }

    /// A complete sub-negotiation: the client tells what `ask` wanted.
    fn answer(&mut self) {
        match *std::mem::take(&mut self.sub) {
            [SIZE, a, b, c, d] if self.ask => {
                let known = |hi, lo, default| Some(u16::from_be_bytes([hi, lo])).filter(|n| *n > 0).unwrap_or(default);
                self.size = Some((known(a, b, 80).min(1000), known(c, d, 24).min(1000)));
            }
            [TERM, 0, ref name @ ..] if self.ask => self.term = Some(String::from_utf8_lossy(name).to_lowercase()),
            _ => {}
        }
    }

    /// Characters typed; answers for the client go to `reply`.
    pub fn receive(&mut self, data: &[u8], reply: &mut Vec<u8>) -> Vec<u8> {
        let mut out = Vec::new();
        for &b in data {
            let after_cr = self.state == State::Cr;
            self.state = match self.state {
                State::Data | State::Cr => match b {
                    IAC => State::Iac,
                    // the return key comes as CR NUL or CR LF
                    0 | b'\n' if after_cr => State::Data,
                    _ => {
                        out.push(b);
                        if b == b'\r' && !self.binary { State::Cr } else { State::Data }
                    }
                },
                State::Iac => match b {
                    WILL | WONT | DO | DONT => State::Option(b),
                    SB => State::Sub,
                    _ => {
                        match b {
                            IAC => out.push(IAC),
                            IP => out.push(3), // ctrl-C
                            AYT => reply.extend(b"\r\n[yes]\r\n"),
                            _ => {}
                        }
                        State::Data
                    }
                },
                State::Option(verb) => {
                    // What we asked for needs no answer, everything else is refused.
                    // WONT and DONT are never answered, so there can be no loop.
                    match verb {
                        WILL if self.ask && b == TERM => reply.extend([IAC, SB, TERM, 1, IAC, SE]), // send it
                        WILL if self.ask && b == SIZE => {}
                        DO if b != ECHO && !self.offered(b) => reply.extend([IAC, WONT, b]),
                        WILL if !self.offered(b) => reply.extend([IAC, DONT, b]),
                        _ => {}
                    }
                    State::Data
                }
                State::Sub if b == IAC => State::SubIac,
                State::Sub | State::SubIac if b != SE || self.state == State::Sub => {
                    if self.sub.len() < 64 {
                        self.sub.push(b);
                    }
                    State::Sub
                }
                State::Sub | State::SubIac => {
                    self.answer();
                    State::Data
                }
            };
        }
        out
    }
}

/// Output kept for a client that comes later
const HISTORY: usize = 64 << 10;
const MAX_CLIENTS: usize = 4;
type Bytes = Arc<Vec<u8>>;

/// A connection. When it is dropped, its writing thread closes it.
struct Client {
    id: u64,
    tx: SyncSender<Bytes>,
}

#[derive(Default)]
struct Clients {
    list: Vec<Client>,
    /// Printed while nobody was connected
    missed: VecDeque<u8>,
}

impl Clients {
    /// Pass output on. A client that does not read for long is dropped.
    fn print(&mut self, text: &[u8]) {
        let bytes = Arc::new(text.to_vec());
        self.list.retain(|c| c.tx.try_send(bytes.clone()).is_ok());
        if self.list.is_empty() {
            self.missed.extend(text);
            let old = self.missed.len().saturating_sub(HISTORY);
            self.missed.drain(..old);
        }
    }

    /// The first client gets what was printed while nobody was there. False = too many.
    fn connect(&mut self, c: Client) -> bool {
        if self.list.len() >= MAX_CLIENTS {
            return false;
        }
        if !self.missed.is_empty() {
            let _ = c.tx.try_send(Arc::new(std::mem::take(&mut self.missed).into()));
        }
        self.list.push(c);
        true
    }
}

/// The frontend: a line with its port.
struct Port {
    line: usize,
    addr: SocketAddr,
    clients: Arc<Mutex<Clients>>,
}

pub fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Frontend for Port {
    fn output(&mut self, line: usize, text: &[u8]) {
        if line == self.line {
            lock(&self.clients).print(text);
        }
    }
    fn describe(&self) -> Option<String> {
        let n = lock(&self.clients).list.len();
        Some(format!("{}: telnet {} {}, {n} connected", line_name(self.line), self.addr.ip(), self.addr.port()))
    }
}

pub fn line_name(line: usize) -> String {
    if line == 0 { "console".into() } else { format!("line {line}") }
}

/// Listen for a line. With line 0 the PDP-8 console leaves the local terminal.
pub fn open(s: &mut Session, line: usize, addr: SocketAddr, out: &mut String) -> Result<(), String> {
    let clients = Arc::new(Mutex::new(Clients::default()));
    let (h, c) = (s.handle.clone(), clients.clone());
    let addr = serve(addr, s.handle.clone(), move |stream| {
        let _ = session(stream, line, h.clone(), c.clone());
    })?;
    let port = Port { line, addr, clients };
    *out += &format!("{}: telnet {} {}\n", line_name(line), addr.ip(), addr.port());
    if !addr.ip().is_loopback() {
        *out += "Others can reach this address, and there is no password.\n";
    }
    s.subscribe(Box::new(port));
    if line == 0 {
        s.console_here = false;
        s.tell_state(s.told_running());
    }
    Ok(())
}

/// Accept connections, each gets a thread with `f`. Returns the address, with the real
/// port if 0 was asked for.
pub fn serve(a: SocketAddr, h: Handle, f: impl Fn(TcpStream) + Send + Sync + 'static) -> Result<SocketAddr, String> {
    let l = TcpListener::bind(a).map_err(|e| format!("{a}: {e}"))?;
    let a = l.local_addr().map_err(|e| e.to_string())?;
    let f = Arc::new(f);
    spawn("telnet", move || {
        for s in l.incoming() {
            let f = f.clone();
            if let Err(e) = s.map_err(|e| e.to_string()).and_then(|s| spawn("terminal", move || f(s))) {
                h.send(move |s| s.message(&format!("telnet: {e}"))); // perhaps too many open files
                std::thread::sleep(Duration::from_millis(500));
            }
        }
    })?;
    Ok(a)
}

/// This thread reads what is typed, a second one writes what is printed.
fn session(mut s: TcpStream, line: usize, h: Handle, clients: Arc<Mutex<Clients>>) -> Option<()> {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let peer = s.peer_addr().ok()?;
    s.set_nodelay(true).ok()?;
    s.set_write_timeout(Some(Duration::from_secs(10))).ok()?;
    let out = Arc::new(Mutex::new(s.try_clone().ok()?));
    let write = |b: &[u8]| lock(&out).write_all(b).is_ok();
    let mut t = Telnet::new(h.with(move |s| s.tty[line] == Tty::Bits8)?);
    if !write(&t.greeting()) {
        return None;
    }
    let (tx, rx) = mpsc::sync_channel(1024);
    let ok = lock(&clients).connect(Client { id, tx });
    let what = if ok { "connected" } else { "in use, refused" };
    h.send(move |s| s.message(&format!("{}: {what} from {peer}", line_name(line))));
    if !ok {
        write(b"This line is in use.\r\n");
        return None;
    }
    let to = out.clone();
    let writer = spawn("terminal out", move || {
        // ends when the client is dropped from the list, or with an error
        for text in rx {
            if lock(&to).write_all(&double_iac(&text)).is_err() {
                break;
            }
        }
        let _ = lock(&to).shutdown(Shutdown::Both);
    });
    let mut buf = [0; 4096];
    while let (Ok(()), Ok(n @ 1..)) = (&writer, s.read(&mut buf)) {
        let mut reply = Vec::new();
        let typed = t.receive(&buf[..n], &mut reply);
        if !reply.is_empty() && !write(&reply) {
            break;
        }
        // waits until it is done, so a client cannot pile up requests
        if !typed.is_empty() && h.with(move |s| s.type_bytes(line, &typed)).is_none() {
            break;
        }
    }
    lock(&clients).list.retain(|c| c.id != id);
    h.send(move |s| s.message(&format!("{}: disconnected from {peer}", line_name(line))));
    Some(())
}

/// A data byte 255 is sent twice.
pub fn double_iac(b: &[u8]) -> Vec<u8> {
    b.iter().flat_map(|&b| std::iter::repeat_n(b, 1 + (b == IAC) as usize)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn negotiation() {
        let mut t = Telnet::new(false);
        let mut r = Vec::new();
        // agreed options: no answer; others: refused; a refusal is not answered
        let s = [IAC, DO, ECHO, IAC, DO, SGA, IAC, WILL, SGA, IAC, WILL, 31, IAC, DO, 24, IAC, DONT, ECHO, IAC, WILL, ECHO];
        assert_eq!(t.receive(&s, &mut r), []);
        assert_eq!(r, [IAC, DONT, 31, IAC, WONT, 24, IAC, DONT, ECHO]);
        // a sub-negotiation with IAC IAC inside is skipped, split anywhere
        r.clear();
        let s = [b'A', IAC, SB, 31, 0, IAC, IAC, SE, 24, IAC, SE, b'B'];
        for cut in 0..s.len() {
            let mut got = t.receive(&s[..cut], &mut r);
            got.extend(t.receive(&s[cut..], &mut r));
            assert_eq!(got, b"AB");
        }
        assert_eq!(r, []);
    }

    #[test]
    fn terminal_name_and_size() {
        let mut t = Telnet::for_panel();
        let mut r = Vec::new();
        assert_eq!(t.receive(&[IAC, WILL, SIZE, IAC, WILL, TERM, IAC, SB, SIZE, 1, IAC, IAC, 0, 50, IAC, SE], &mut r), []);
        assert_eq!((t.size, &r[..]), (Some((511, 50)), &[IAC, SB, TERM, 1, IAC, SE][..]));
        t.receive(&[&[IAC, SB, TERM, 0][..], b"XTERM", &[IAC, SE]].concat(), &mut r);
        assert_eq!(t.term.as_deref(), Some("xterm"));
        t.receive(&[&[IAC, SB, SIZE][..], &[1; 1000], &[IAC, SE, b'x']].concat(), &mut r);
        assert_eq!(t.size, Some((511, 50)));
    }

    #[test]
    fn return_key() {
        let mut r = Vec::new();
        assert_eq!(Telnet::new(false).receive(b"a\r\0b\r\nc\rd\n", &mut r), b"a\rb\rc\rd\n");
        assert_eq!(Telnet::new(true).receive(&[13, 0, IAC, IAC, 7], &mut r), [13, 0, 255, 7]);
    }

    #[test]
    fn addresses() {
        assert_eq!(address("2330").unwrap().to_string(), "127.0.0.1:2330");
        assert_eq!(address("[::1]:23").unwrap().to_string(), "[::1]:23");
        for bad in ["", "70000", "host:23", "1.2.3.4"] {
            assert!(address(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn late_clients_get_what_they_missed() {
        let mut l = Clients::default();
        let client = |id| {
            let (tx, rx) = mpsc::sync_channel(4);
            (Client { id, tx }, rx)
        };
        l.print(b"one");
        let (a, ra) = client(1);
        assert!(l.connect(a));
        l.print(b"two");
        let (b, rb) = client(2);
        assert!(l.connect(b));
        l.print(b"three");
        let all = |r: mpsc::Receiver<Bytes>| r.try_iter().map(|b| b.to_vec()).collect::<Vec<_>>().concat();
        assert_eq!(all(ra), b"onetwothree"); // and its receiver is gone now
        assert_eq!(all(rb), b"three");
        l.print(b"four");
        assert_eq!(l.list.len(), 0);
        let (c, rc) = client(3);
        l.connect(c);
        assert_eq!(all(rc), b"four");
    }
}
