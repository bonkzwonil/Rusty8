//! Terminal input: keys, cursor keys and mouse reports, in pieces of any length.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Token {
    Char(u8),
    Up,
    Down,
    Left,
    Right,
    /// Left button pressed at column, row (from 0)
    Click(u16, u16),
}

/// Collects sequences that arrive in pieces.
#[derive(Default)]
pub(crate) struct Decoder {
    held: Vec<u8>,
}

const LONGEST: usize = 32;

impl Decoder {
    /// Everything the panel understands; other sequences are swallowed.
    pub fn feed(&mut self, input: &[u8]) -> Vec<Token> {
        let mut out = Vec::new();
        for &b in input {
            if self.held.is_empty() && b != 0x1b {
                out.push(Token::Char(b));
                continue;
            }
            if b == 0x1b {
                // a second Esc ends whatever was begun; Esc Esc is one Esc
                if self.held == [0x1b] {
                    out.push(Token::Char(0x1b));
                    self.held.clear();
                    continue;
                }
                self.held.clear();
            }
            self.held.push(b);
            let done = match self.held.len() {
                1 => false,
                2 => b != b'[' && b != b'O',
                n => (0x40..=0x7e).contains(&b) || !(0x20..0x40).contains(&b) || n >= LONGEST,
            };
            if done {
                out.extend(match b {
                    _ if self.held.len() == 2 => None,
                    b'A' => Some(Token::Up),
                    b'B' => Some(Token::Down),
                    b'C' => Some(Token::Right),
                    b'D' => Some(Token::Left),
                    _ => click(&self.held),
                });
                self.held.clear();
            }
        }
        out
    }

    /// Mouse reports only; all other bytes go to `rest`.
    pub fn split(&mut self, input: &[u8], rest: &mut Vec<u8>) -> Vec<Token> {
        const START: &[u8] = b"\x1b[<";
        let mut out = Vec::new();
        for &b in input {
            self.held.push(b);
            let n = self.held.len();
            if n <= START.len() {
                if !START.starts_with(&self.held) {
                    // the last byte may begin a new report
                    let keep = (b == 0x1b) as usize;
                    rest.extend(self.held.drain(..n - keep));
                }
            } else if b == b'M' || b == b'm' {
                out.extend(click(&self.held));
                self.held.clear();
            } else if !(b.is_ascii_digit() || b == b';') || n >= LONGEST {
                rest.append(&mut self.held);
            }
        }
        out
    }

    /// Nothing came for a while: what is held is no sequence.
    pub fn flush(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.held)
    }
}

/// `ESC [ < button ; column ; row M`; button 0 with or without shift, meta, control
fn click(seq: &[u8]) -> Option<Token> {
    let text = std::str::from_utf8(seq).ok()?.strip_prefix("\x1b[<")?.strip_suffix('M')?;
    let mut n = text.split(';').map(|v| v.parse::<u16>().ok());
    let (button, x, y) = (n.next()??, n.next()??, n.next()??);
    (button & !0o34 == 0).then_some(Token::Click(x.checked_sub(1)?, y.checked_sub(1)?))
}
