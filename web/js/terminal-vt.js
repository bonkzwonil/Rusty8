// A glass terminal, 80 x 24: the VT52 and the part of the VT100 that software for small DEC
// machines uses.
//
// It starts as a VT52. The first "ESC [" sequence or "ESC <" makes it a VT100, "ESC [ ? 2 l"
// goes back. The difference matters only for ESC D and ESC H and for the cursor keys.
// Not covered: VT52 hold screen mode (ESC [ on its own), 132 columns, double-size lines.

export const COLS = 80, ROWS = 24;
export const BOLD = 1, UNDERLINE = 2, BLINK = 4, REVERSE = 8;
const ATTR = { 1: BOLD, 4: UNDERLINE, 5: BLINK, 7: REVERSE };

// VT100 special graphics, codes 0137 to 0176
const GRAPHICS = ' \u25c6\u2592\u2409\u240c\u240d\u240a\u00b0\u00b1\u2424\u240b\u2518\u2510\u250c\u2514\u253c\u23ba\u23bb\u2500\u23bc\u23bd\u251c\u2524\u2534\u252c\u2502\u2264\u2265\u03c0\u2260\u00a3\u00b7';

export class Vt {
  /** `reply(codes)` gets the answers to status requests. */
  constructor(reply = () => {}) {
    this.reply = reply;
    this.bell = 0;
    this.reset();
  }

  reset() {
    this.chars = Array.from({ length: ROWS }, () => Array(COLS).fill(' '));
    this.attrs = Array.from({ length: ROWS }, () => new Uint8Array(COLS));
    this.changed = new Set(Array(ROWS).keys());
    this.x = 0; this.y = 0;
    this.wrapNext = false;
    this.attr = 0;
    this.ansi = false;
    this.autowrap = true; this.origin = false; this.newline = false; this.insert = false;
    this.appCursor = false; this.appKeypad = false; this.cursorOn = true;
    this.top = 0; this.bottom = ROWS - 1;
    this.sets = [false, false]; // G0, G1: graphics?
    this.shift = 0;
    this.tabs = new Set(Array.from({ length: COLS / 8 }, (_, i) => i * 8));
    this.saved = null;
    this.state = 'text';
    this.params = '';
  }

  /** What the cursor keys send now (see terminal-input.js). */
  get arrows() { return !this.ansi ? 'vt52' : this.appCursor ? 'app' : 'ansi'; }

  text(y) { return this.chars[y].join('').trimEnd(); }

  write(byte) {
    const c = byte & 0o177;
    if (c === 0o177 || c === 0) return;
    if (c < 0o40) return this._control(c);
    const ch = String.fromCharCode(c);
    switch (this.state) {
      case 'text': return this._put(ch);
      case 'esc': this.state = 'text'; return this._escape(ch);
      case 'row': this.params = c - 0o40; this.state = 'col'; return;
      case 'col':
        this.state = 'text';
        // a row outside the screen leaves the cursor's row alone, as on the VT52
        return this._move(Math.min(c - 0o40, COLS - 1), this.params < ROWS ? this.params : this.y);
      case 'charset0': case 'charset1':
        this.sets[+this.state.at(-1)] = ch === '0'; this.state = 'text'; return;
      case 'skip': this.state = 'text'; return;
      case 'csi':
        if (c < 0o100) { this.params += ch; return; }
        this.state = 'text';
        return this._csi(ch);
    }
  }

  // Control characters work even in the middle of an escape sequence
  _control(c) {
    switch (c) {
      case 0o7: this.bell++; break;
      case 0o10: this._move(Math.max(0, this.x - 1), this.y); break;
      case 0o11: {
        let x = this.x + 1;
        while (x < COLS - 1 && !this.tabs.has(x)) x++;
        this._move(Math.min(x, COLS - 1), this.y);
        break;
      }
      case 0o12: case 0o13: case 0o14:
        if (this.newline) this.x = 0;
        this._lineFeed();
        break;
      case 0o15: this._move(0, this.y); break;
      case 0o16: this.shift = 1; break;
      case 0o17: this.shift = 0; break;
      case 0o30: case 0o32: this.state = 'text'; break;
      case 0o33: this.state = 'esc'; this.params = ''; break;
    }
  }

  _put(ch) {
    if (this.wrapNext) { this.x = 0; this._lineFeed(); }
    if (this.sets[this.shift] && ch >= '_') ch = GRAPHICS[ch.charCodeAt(0) - 0o137];
    const row = this.chars[this.y], at = this.attrs[this.y];
    if (this.insert) { row.splice(this.x, 0, ' '); row.pop(); at.copyWithin(this.x + 1, this.x); }
    row[this.x] = ch;
    at[this.x] = this.attr;
    this.changed.add(this.y);
    if (this.x < COLS - 1) this.x++;
    else this.wrapNext = this.autowrap;
  }

  _move(x, y) {
    this.changed.add(this.y);
    this.x = x; this.y = y;
    this.wrapNext = false;
    this.changed.add(y);
  }

  _lineFeed() {
    if (this.y === this.bottom) { this._scroll(this.top, this.bottom, 1); this._move(this.x, this.y); }
    else this._move(this.x, Math.min(this.y + 1, ROWS - 1));
  }
  _reverseLineFeed() {
    if (this.y === this.top) { this._scroll(this.top, this.bottom, -1); this._move(this.x, this.y); }
    else this._move(this.x, Math.max(this.y - 1, 0));
  }

  /** Move the rows top..bottom up by n (down if negative). */
  _scroll(top, bottom, n) {
    const height = bottom - top + 1;
    for (let i = Math.min(Math.abs(n), height); i > 0; i--) {
      const [from, to] = n > 0 ? [top, bottom] : [bottom, top];
      this.chars.splice(from, 1); this.chars.splice(to, 0, Array(COLS).fill(' '));
      this.attrs.splice(from, 1); this.attrs.splice(to, 0, new Uint8Array(COLS));
    }
    for (let y = top; y <= bottom; y++) this.changed.add(y);
  }

  _erase(y, from, to) {
    this.chars[y].fill(' ', from, to);
    this.attrs[y].fill(0, from, to);
    this.changed.add(y);
  }
  _eraseScreen(mode) {
    for (let y = 0; y < ROWS; y++) {
      if (y === this.y && mode !== 2) this._eraseLine(mode);
      else if (mode === 2 || (mode === 0 ? y > this.y : y < this.y)) this._erase(y, 0, COLS);
    }
  }
  _eraseLine(mode) {
    this._erase(this.y, mode === 0 ? this.x : 0, mode === 1 ? this.x + 1 : COLS);
  }

  _save() {
    this.saved = { x: this.x, y: this.y, attr: this.attr, sets: [...this.sets], shift: this.shift, origin: this.origin };
  }
  _restore() {
    const { x = 0, y = 0, ...rest } = this.saved ?? { attr: 0 };
    Object.assign(this, rest);
    this._move(x, y);
  }

  _escape(ch) {
    switch (ch) {
      case '[': this.ansi = true; this.state = 'csi'; return;
      case 'A': return this._move(this.x, Math.max(0, this.y - 1));
      case 'B': return this._move(this.x, Math.min(ROWS - 1, this.y + 1));
      case 'C': return this._move(Math.min(COLS - 1, this.x + 1), this.y);
      case 'D': return this.ansi ? this._lineFeed() : this._move(Math.max(0, this.x - 1), this.y);
      case 'E': this.x = 0; return this._lineFeed();
      case 'F': this.sets[0] = true; return;
      case 'G': this.sets[0] = false; return;
      case 'H': if (this.ansi) this.tabs.add(this.x); else this._move(0, 0); return;
      case 'I': case 'M': return this._reverseLineFeed();
      case 'J': return this._eraseScreen(0);
      case 'K': return this._eraseLine(0);
      case 'Y': this.state = 'row'; return;
      case 'Z': return this.reply(this.ansi ? '\x1b[?1;0c' : '\x1b/K');
      case '<': this.ansi = true; return;
      case '=': this.appKeypad = true; return;
      case '>': this.appKeypad = false; return;
      case '7': return this._save();
      case '8': return this._restore();
      case 'c': return this.reset();
      case '(': this.state = 'charset0'; return;
      case ')': this.state = 'charset1'; return;
      case '#': this.state = 'skip'; return;
    }
  }

  _csi(ch) {
    const priv = this.params.startsWith('?');
    const p = this.params.replace(/^[?>]/, '').split(';').map(s => parseInt(s, 10) || 0);
    const n = Math.max(1, p[0]);
    const upper = this.y >= this.top ? this.top : 0;
    const lower = this.y <= this.bottom ? this.bottom : ROWS - 1;
    const inside = this.y >= this.top && this.y <= this.bottom;
    switch (ch) {
      case 'A': return this._move(this.x, Math.max(upper, this.y - n));
      case 'B': return this._move(this.x, Math.min(lower, this.y + n));
      case 'C': return this._move(Math.min(COLS - 1, this.x + n), this.y);
      case 'D': return this._move(Math.max(0, this.x - n), this.y);
      case 'H': case 'f': {
        const [y0, y1] = this.origin ? [this.top, this.bottom] : [0, ROWS - 1];
        return this._move(Math.min(COLS, Math.max(1, p[1] ?? 1)) - 1, Math.min(y1, y0 + n - 1));
      }
      case 'J': if (p[0] <= 2) this._eraseScreen(p[0]); return;
      case 'K': if (p[0] <= 2) this._eraseLine(p[0]); return;
      case 'L': if (inside) this._scroll(this.y, this.bottom, -n); return;
      case 'M': if (inside) this._scroll(this.y, this.bottom, n); return;
      case 'P': {
        const row = this.chars[this.y], k = Math.min(n, COLS - this.x);
        row.splice(this.x, k); row.push(...Array(k).fill(' '));
        this.attrs[this.y].copyWithin(this.x, this.x + k); this.attrs[this.y].fill(0, COLS - k);
        this.changed.add(this.y);
        return;
      }
      case 'm':
        for (const v of p) {
          if (v === 0) this.attr = 0;
          else if (v in ATTR) this.attr |= ATTR[v];
          else if (v === 22) this.attr &= ~BOLD;
          else if (v - 20 in ATTR) this.attr &= ~ATTR[v - 20];
        }
        return;
      case 'r': {
        const top = n - 1, bottom = Math.min(p[1] || ROWS, ROWS) - 1;
        if (top < bottom) {
          this.top = top; this.bottom = bottom;
          this._move(0, this.origin ? top : 0);
        }
        return;
      }
      case 'g':
        if (p[0] === 0) this.tabs.delete(this.x);
        else if (p[0] === 3) this.tabs.clear();
        return;
      case 'n':
        if (p[0] === 5) this.reply('\x1b[0n');
        else if (p[0] === 6) this.reply(`\x1b[${this.y + 1 - (this.origin ? this.top : 0)};${this.x + 1}R`);
        return;
      case 'c': return this.reply('\x1b[?1;0c');
      case 'h': case 'l':
        for (const v of p) this._mode(priv, v, ch === 'h');
        return;
    }
  }

  _mode(priv, v, on) {
    if (!priv) {
      if (v === 4) this.insert = on;
      else if (v === 20) this.newline = on;
      return;
    }
    switch (v) {
      case 1: this.appCursor = on; break;
      case 2: if (!on) this.ansi = false; break;
      case 6: this.origin = on; this._move(0, on ? this.top : 0); break;
      case 7: this.autowrap = on; this.wrapNext = false; break;
      case 25: this.cursorOn = on; this.changed.add(this.y); break;
    }
  }

  takeChanged() {
    const c = [...this.changed];
    this.changed.clear();
    return c;
  }
}
