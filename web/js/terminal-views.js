// Drawing for terminal-paper.js and terminal-vt.js. Both views keep their DOM and
// touch only the rows that changed.
import { BOLD, UNDERLINE, BLINK, REVERSE } from './terminal-vt.js';

const div = (cls, parent) => {
  const d = document.createElement('div');
  d.className = cls;
  parent?.append(d);
  return d;
};

/** On a narrow screen, scroll sideways so that `mark` (print head or cursor) stays visible. */
function followSideways(scroll, mark) {
  if (scroll.scrollWidth <= scroll.clientWidth) return;
  const s = scroll.getBoundingClientRect(), m = mark.getBoundingClientRect(), margin = 24;
  if (m.right > s.right - margin) scroll.scrollLeft += m.right - s.right + s.width / 3;
  else if (m.left < s.left + margin) scroll.scrollLeft += m.left - s.left - s.width * 2 / 3;
}

export class PaperView {
  constructor(paper) {
    this.paper = paper;
    this.el = div('tty');
    this.el.innerHTML = `
      <div class="tty-scroll"><div class="tty-feed">
        <div class="tty-paper"></div>
        <div class="tty-rail" aria-hidden="true"><div class="tty-head"></div></div>
      </div></div>`;
    this.scroll = this.el.querySelector('.tty-scroll');
    this.sheet = this.el.querySelector('.tty-paper');
    this.head = this.el.querySelector('.tty-head');
    this.rows = new Map();
    this.epoch = -1; this.col = -1;
    // Stay at the printing line unless the reader scrolled up
    this.follow = true;
    this.scroll.addEventListener('scroll', () => {
      const s = this.scroll;
      this.follow = s.scrollHeight - s.scrollTop - s.clientHeight < 24;
    });
  }

  render() {
    const p = this.paper;
    if (p.epoch !== this.epoch) {
      this.epoch = p.epoch;
      this.sheet.textContent = '';
      this.rows.clear();
    }
    const changed = p.takeChanged();
    for (const n of changed) this._row(n);
    while (this.rows.size > p.rows.length) {
      const n = this.rows.keys().next().value;
      this.rows.get(n).remove();
      this.rows.delete(n);
    }
    if (p.col !== this.col) {
      this.col = p.col;
      this.head.style.transform = `translateX(${p.col}ch)`;
      if (this.narrow && this.follow) followSideways(this.scroll, this.head);
    }
    if (changed.length) this.toEnd();
  }

  _row(n) {
    let el = this.rows.get(n);
    if (!el) {
      el = div('tty-row', this.sheet);
      this.rows.set(n, el);
    }
    const [base = '', ...over] = this.paper.row(n);
    el.textContent = base;
    for (const s of over) {
      const o = document.createElement('span');
      o.textContent = s;
      o.setAttribute('aria-hidden', 'true');
      el.append(o);
    }
  }

  toEnd() { if (this.follow) this.scroll.scrollTop = this.scroll.scrollHeight; }
  resized() { this.narrow = this.scroll.scrollWidth > this.scroll.clientWidth; this.toEnd(); }
}

const CLASS = [[BOLD, 'b'], [UNDERLINE, 'u'], [BLINK, 'k'], [REVERSE, 'r']];

export class GlassView {
  constructor(vt) {
    this.vt = vt;
    this.el = div('vt');
    const scroll = this.scroll = div('vt-scroll', this.el);
    this.screen = div('vt-screen', scroll);
    this.rows = vt.chars.map(() => div('vt-row', this.screen));
    this.cursor = div('vt-cursor', this.screen);
  }

  render() {
    const t = this.vt;
    const changed = t.takeChanged();
    if (!changed.length) return;
    for (const y of changed) this._row(y);
    this.cursor.style.transform = `translate(${t.x}ch, calc(${t.y} * var(--row)))`;
    this.cursor.hidden = !t.cursorOn;
    if (this.narrow) followSideways(this.scroll, this.cursor);
  }

  _row(y) {
    const { chars, attrs } = this.vt, el = this.rows[y];
    const at = attrs[y];
    let end = chars[y].length;
    while (end > 0 && chars[y][end - 1] === ' ' && !at[end - 1]) end--;
    el.textContent = '';
    for (let x = 0; x < end;) {
      const a = at[x], from = x;
      while (x < end && at[x] === a) x++;
      const s = chars[y].slice(from, x).join('');
      if (!a) { el.append(s); continue; }
      const span = document.createElement('span');
      span.className = CLASS.filter(([bit]) => a & bit).map(([, c]) => c).join(' ');
      span.textContent = s;
      el.append(span);
    }
  }

  toEnd() {}
  resized() { this.narrow = this.scroll.scrollWidth > this.scroll.clientWidth; }
}
