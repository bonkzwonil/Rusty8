// The paper of a Teletype: every character stays where it was struck. CR without LF
// prints over the same line, and at the right margin the carriage stops.

export const PAPER_COLS = 72;

export class Paper {
  constructor(maxRows = 5000) {
    this.maxRows = maxRows;
    this.bell = 0;
    this.clear();
  }

  clear() {
    /** Each row is a list of layers (strings); layer 1 is what was struck over layer 0, and so on */
    this.rows = [[]];
    this.col = 0;
    /** Rows torn off or dropped at the top so far, so row numbers stay unique */
    this.first = 0;
    this.changed = new Set([0]);
    this.epoch = (this.epoch ?? 0) + 1;
  }

  get last() { return this.first + this.rows.length - 1; }
  row(n) { return this.rows[n - this.first]; }

  write(byte) {
    const c = byte & 0o177;
    if (c === 0o15) this.col = 0;
    else if (c === 0o12) {
      this.rows.push([]);
      this.changed.add(this.last);
      if (this.rows.length > this.maxRows) { this.rows.shift(); this.first++; }
    } else if (c === 7) this.bell++;
    else if (c >= 0o40 && c < 0o177) this._strike(c);
  }

  _strike(c) {
    // the type wheel has no lower case; { | } ~ and ` print as their upper case neighbours
    const ch = String.fromCharCode(c >= 0o140 ? c - 0o40 : c);
    if (ch !== ' ') {
      const layers = this.rows[this.rows.length - 1];
      let k = 0;
      while (k < layers.length && (layers[k][this.col] ?? ' ') !== ' ') k++;
      const s = (layers[k] ?? '').padEnd(this.col);
      layers[k] = s.slice(0, this.col) + ch + s.slice(this.col + 1);
      this.changed.add(this.last);
    }
    if (this.col < PAPER_COLS - 1) this.col++;
  }

  /** Row numbers changed since the last call. */
  takeChanged() {
    const c = [...this.changed].filter(n => n >= this.first);
    this.changed.clear();
    return c;
  }
}
