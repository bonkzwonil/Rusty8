//! The operator's line: editing, history, and messages that appear above it.

use std::collections::VecDeque;

pub const PROMPT: &str = concat!(env!("CARGO_BIN_NAME"), "> ");
const HISTORY: usize = 200;

#[derive(Debug, PartialEq)]
pub enum Event {
    Line(String),
    /// Ctrl-D in an empty line
    End,
}

#[derive(Default)]
enum Escape {
    #[default]
    No,
    /// After ESC
    Start,
    /// After ESC [ or ESC O, with the parameter so far
    Sequence(String),
}

/// Edits a line in a raw terminal. Everything to show is collected in `out`.
#[derive(Default)]
pub struct Editor {
    line: Vec<char>,
    pos: usize,
    history: VecDeque<String>,
    /// Lines back in the history, 0 = the new line, which `draft` keeps meanwhile
    back: usize,
    draft: Vec<char>,
    escape: Escape,
    utf8: Vec<u8>,
    pub out: String,
}

impl Editor {
    /// Show prompt and line, for a terminal of `width` columns. Long lines scroll sideways.
    pub fn draw(&mut self, width: usize) {
        let room = width.saturating_sub(PROMPT.len() + 1).max(8);
        let from = (self.pos + 1).saturating_sub(room);
        let shown: String = self.line[from..].iter().take(room).collect();
        self.out += &format!("\r{PROMPT}{shown}\x1b[K\r\x1b[{}C", PROMPT.len() + self.pos - from);
    }

    /// Put text above the line.
    pub fn above(&mut self, text: &str, width: usize) {
        self.out += "\r\x1b[K";
        self.plain(text);
        self.draw(width);
    }

    /// Text and a line end, as a raw terminal needs it.
    pub fn plain(&mut self, text: &str) {
        for l in text.lines() {
            self.out += l;
            self.out += "\r\n";
        }
    }

    pub fn key(&mut self, b: u8, width: usize) -> Option<Event> {
        match std::mem::take(&mut self.escape) {
            Escape::Start if b == b'[' || b == b'O' => {
                self.escape = Escape::Sequence(String::new());
                return None;
            }
            Escape::Start => return None,
            Escape::Sequence(mut s) => {
                if (0x20..0x40).contains(&b) {
                    s.push(b as char);
                    self.escape = Escape::Sequence(s);
                    return None;
                }
                match (b, s.as_str()) {
                    (b'A', _) => self.recall(1),
                    (b'B', _) => self.recall(-1),
                    (b'C', _) => self.pos = (self.pos + 1).min(self.line.len()),
                    (b'D', _) => self.pos = self.pos.saturating_sub(1),
                    (b'H', _) | (b'~', "1" | "7") => self.pos = 0,
                    (b'F', _) | (b'~', "4" | "8") => self.pos = self.line.len(),
                    (b'~', "3") => self.delete(),
                    _ => {}
                }
                self.draw(width);
                return None;
            }
            Escape::No => {}
        }
        match b {
            b'\r' | b'\n' => {
                self.pos = self.line.len();
                self.draw(width);
                self.out += "\r\n";
                let s: String = std::mem::take(&mut self.line).into_iter().collect();
                (self.pos, self.back) = (0, 0);
                if !s.trim().is_empty() && self.history.back() != Some(&s) {
                    self.history.push_back(s.clone());
                    if self.history.len() > HISTORY {
                        self.history.pop_front();
                    }
                }
                return Some(Event::Line(s));
            }
            4 if self.line.is_empty() => return Some(Event::End),
            4 => self.delete(),
            1 => self.pos = 0,
            5 => self.pos = self.line.len(),
            2 => self.pos = self.pos.saturating_sub(1),
            6 => self.pos = (self.pos + 1).min(self.line.len()),
            16 => self.recall(1),
            14 => self.recall(-1),
            // Ctrl-C drops the line; it must not end the machine
            3 => {
                self.out += "^C\r\n";
                self.line.clear();
                (self.pos, self.back) = (0, 0);
            }
            8 | 127 if self.pos > 0 => {
                self.pos -= 1;
                self.delete();
            }
            11 => self.line.truncate(self.pos),
            21 => {
                self.line.drain(..self.pos);
                self.pos = 0;
            }
            23 => {
                let mut from = self.pos;
                while from > 0 && self.line[from - 1] == ' ' {
                    from -= 1;
                }
                while from > 0 && self.line[from - 1] != ' ' {
                    from -= 1;
                }
                self.line.drain(from..self.pos);
                self.pos = from;
            }
            12 => self.out += "\x1b[H\x1b[2J",
            0o33 => {
                self.escape = Escape::Start;
                return None;
            }
            b' '..=126 | 128.. => {
                self.utf8.push(b);
                match std::str::from_utf8(&self.utf8) {
                    Ok(s) => {
                        for c in s.chars() {
                            self.line.insert(self.pos, c);
                            self.pos += 1;
                        }
                        self.utf8.clear();
                    }
                    Err(e) if e.error_len().is_none() => return None, // the rest follows
                    Err(_) => self.utf8.clear(),
                }
            }
            _ => return None,
        }
        self.draw(width);
        None
    }

    fn delete(&mut self) {
        if self.pos < self.line.len() {
            self.line.remove(self.pos);
        }
    }

    fn recall(&mut self, step: isize) {
        let to = self.back.saturating_add_signed(step).min(self.history.len());
        if to == self.back {
            return;
        }
        if self.back == 0 {
            self.draft = self.line.clone();
        }
        self.line = match to {
            0 => std::mem::take(&mut self.draft),
            n => self.history[self.history.len() - n].chars().collect(),
        };
        self.back = to;
        self.pos = self.line.len();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(e: &mut Editor, s: &str) -> Vec<Event> {
        s.bytes().filter_map(|b| e.key(b, 80)).collect()
    }

    #[test]
    fn editing() {
        let line = |s: &str| {
            let mut e = Editor::default();
            match typed(&mut e, &format!("first\rsecond\r{s}\r")).pop() {
                Some(Event::Line(l)) => l,
                other => panic!("{other:?}"),
            }
        };
        assert_eq!(line("shoq\x7fw"), "show");
        assert_eq!(line("ac\x1b[Db\x1b[C\x1b[Cd"), "abcd");
        assert_eq!(line("bc\x01a\x05d"), "abcd");
        assert_eq!(line("xabc\x1b[H\x1b[3~\x1bOFd"), "abcd");
        assert_eq!(line("attach rk0 x\x17y"), "attach rk0 y");
        assert_eq!(line("junk\x15ok"), "ok");
        assert_eq!(line("okjunk\x02\x02\x02\x02\x0b"), "ok");
        assert_eq!(line("junk\x03ok"), "ok");
        assert_eq!(line("\x1b[A"), "second");
        assert_eq!(line("\x1b[A\x1b[A\x1b[A"), "first");
        assert_eq!(line("new\x1b[A\x1b[B"), "new");
        assert_eq!(line("Käse\x7f\x7f\x7fuh"), "Kuh");
        assert_eq!(typed(&mut Editor::default(), "\x04"), [Event::End]);
    }

    #[test]
    fn long_lines_scroll() {
        let mut e = Editor::default();
        for b in "0123456789".repeat(5).bytes() {
            e.key(b, 30);
        }
        e.out.clear();
        e.draw(30);
        let shown = e.out.trim_start_matches('\r').split('\x1b').next().unwrap();
        assert!(shown.len() < 30 && shown.ends_with("89"), "{shown}");
    }
}
