//! What the terminal can show and what the user wants to see.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Depth {
    True,
    C256,
    C16,
    /// No colour sequences at all; lamps are the characters `. : o O @`
    Mono,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Glyphs {
    /// Round lamps
    Circle,
    /// Square lamps of half blocks, for fonts without circles
    Block,
    Ascii,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Size {
    /// The largest that fits the area
    Auto,
    /// 80 x 17
    Full,
    /// 80 x 8, or 48 x 8 with registers and switches only
    Compact,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Options {
    pub depth: Depth,
    pub glyphs: Glyphs,
    pub size: Size,
    /// Soft light on the cells beside a lamp (true colour only)
    pub glow: bool,
    /// Lamps drift instead of flicker
    pub calm: bool,
    /// Wrap each frame in "synchronized output" (mode 2026), so that it appears at once
    pub sync: bool,
    /// Frames per second, for the caller's timer (`Panel::interval`)
    pub fps: u32,
    pub title: String,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            depth: Depth::True,
            glyphs: Glyphs::Circle,
            size: Size::Auto,
            glow: true,
            calm: false,
            sync: true,
            fps: 30,
            title: "PDP-8/I".into(),
        }
    }
}

impl Options {
    /// Choose by environment values. For the local terminal pass
    /// `|name| std::env::var(name).ok()`; for telnet whatever is known of the other side.
    pub fn detect(get: impl Fn(&str) -> Option<String>) -> Self {
        let var = |n| get(n).unwrap_or_default().to_lowercase();
        let (term, color) = (var("TERM"), var("COLORTERM"));
        let depth = if !var("NO_COLOR").is_empty() || term.is_empty() || term == "dumb" || term.starts_with("vt") {
            Depth::Mono
        } else if color == "truecolor" || color == "24bit" || term.ends_with("-direct") {
            Depth::True
        } else if term.contains("256") {
            Depth::C256
        } else {
            Depth::C16
        };
        let locale = ["LC_ALL", "LC_CTYPE", "LANG"].iter().map(|n| var(n)).find(|v| !v.is_empty()).unwrap_or_default();
        let glyphs = match locale.contains("utf-8") || locale.contains("utf8") {
            false => Glyphs::Ascii,
            true if term == "linux" => Glyphs::Block,
            true => Glyphs::Circle,
        };
        let sync = matches!(depth, Depth::True | Depth::C256);
        Options { depth, glyphs, sync, ..Self::default() }
    }

    /// Change settings by words with commas or spaces between them:
    /// `true 256 16 mono, circle block ascii, auto full compact, glow noglow, calm nocalm,
    /// sync nosync, fps=N`.
    pub fn set(&mut self, words: &str) -> Result<(), String> {
        for w in words.split([',', ' ']).filter(|w| !w.is_empty()) {
            match w {
                "true" => self.depth = Depth::True,
                "256" => self.depth = Depth::C256,
                "16" => self.depth = Depth::C16,
                "mono" => self.depth = Depth::Mono,
                "circle" => self.glyphs = Glyphs::Circle,
                "block" => self.glyphs = Glyphs::Block,
                "ascii" => self.glyphs = Glyphs::Ascii,
                "auto" => self.size = Size::Auto,
                "full" => self.size = Size::Full,
                "compact" => self.size = Size::Compact,
                "glow" | "noglow" => self.glow = w == "glow",
                "calm" | "nocalm" => self.calm = w == "calm",
                "sync" | "nosync" => self.sync = w == "sync",
                _ => match w.strip_prefix("fps=").and_then(|n| n.parse().ok()) {
                    Some(n @ 1..=100) => self.fps = n,
                    _ => return Err(format!("unknown panel setting: {w}")),
                },
            }
        }
        Ok(())
    }
}
