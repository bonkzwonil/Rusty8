// Paper tape reader and punch: the tape is drawn from its bytes and moves past the head.
import { el, setText, setClass, calm, Lamp } from './media-dom.js';
import { Controls, acceptDrops } from './media-controls.js';
import { KIND } from './machine.js';
import { holes, TRACKS } from './media-tape.js';

const PITCH = 6, WIDTH = PITCH * 10, TOP = 12, HEIGHT = WIDTH + 2 * TOP; // 10 rows per inch, 1 inch wide
const trackY = t => TOP + WIDTH * (t + 0.75) / (TRACKS.length + 0.5);
const LEADER = 5; // plain paper before the first and after the last row

export class PaperUnit {
  /** `head`: where the head stands, as a fraction of the width. */
  constructor(drive, { title, head, empty, controls }) {
    this.drive = drive; this.headAt = head; this.empty = empty;
    this.bytes = null; this.fetching = false; this.width = 0;
    this.lamp = new Lamp(drive.kind === KIND.reader ? 'Reading' : 'Punching');
    this.name = el('strong.md-name');
    this.place = el('span.md-place');
    this.canvas = el('canvas.pt-tape', { 'aria-hidden': 'true' });
    this.controls = new Controls(controls);
    this.el = el('div.pt-unit', {},
      el('div.md-head', {}, el('h3', {}, title), this.lamp.el),
      this.canvas,
      el('div.md-line', {}, this.name, this.place),
      this.controls.el);
    acceptDrops(this.el, () => this.drive);
    new ResizeObserver(() => this.resize()).observe(this.canvas);
    this.update();
  }

  resize() {
    const w = this.canvas.clientWidth, dpr = devicePixelRatio || 1;
    if (!w) return;
    this.width = w;
    this.canvas.width = Math.round(w * dpr);
    this.canvas.height = Math.round(HEIGHT * dpr);
    this.canvas.style.height = HEIGHT + 'px';
    this.draw();
  }

  update() {
    const s = this.drive.status;
    this.shown = this.drive.signature(s);
    setText(this.name, s.loaded ? this.drive.title() : this.empty);
    this.controls.update(this.drive);
    this.bytes = null;
    this.pos = -1;
    this.frame(performance.now());
    if (!s.loaded) this.draw();
  }

  frame(now) {
    const d = this.drive, s = d.status;
    if (d.signature(s) !== this.shown) return this.update();
    this.lamp.set(s.active, now);
    if (!s.loaded) { setText(this.place, ''); return; }
    // The punch makes its tape longer, so its bytes have to be fetched again
    if (!this.fetching && (!this.bytes || this.bytes.length !== s.len) && now - (this.fetched ?? -1e9) > 30) {
      this.fetch(now);
    }
    if (s.pos === this.pos || (calm.matches && now - this.drawn < 500)) return;
    this.pos = s.pos;
    this.drawn = now;
    setText(this.place, s.pos === s.len ? `${s.len} characters` : `${s.pos} of ${s.len} characters`);
    this.draw();
  }

  async fetch(now) {
    this.fetching = true;
    this.fetched = now;
    try { this.bytes = await this.drive.machine.image(this.drive.kind, this.drive.unit); } catch { /* next time */ }
    this.fetching = false;
    this.draw();
  }

  draw() {
    const w = this.width;
    if (!w) return;
    const g = this.canvas.getContext('2d'), k = this.canvas.width / w;
    g.setTransform(k, 0, 0, k, 0, 0);
    g.clearRect(0, 0, w, HEIGHT);
    const head = Math.round(w * this.headAt);
    if (this.drive.status.loaded) {
      const pos = Math.max(0, this.pos), len = this.bytes?.length ?? 0;
      const x = i => head + (i - pos) * PITCH;                 // left edge of row i
      const x0 = Math.max(-20, x(-LEADER)), x1 = Math.min(w + 20, x(len + LEADER));
      g.fillStyle = '#e3d6a4';
      g.beginPath();                                          // torn at a slant
      g.moveTo(x0 + 12, TOP); g.lineTo(x1, TOP); g.lineTo(x1 - 12, TOP + WIDTH); g.lineTo(x0, TOP + WIDTH);
      g.fill();
      g.fillStyle = 'rgb(255 255 255 / .22)';
      g.fillRect(Math.max(0, x0 + 12), TOP, Math.max(0, Math.min(w, x1) - Math.max(0, x0 + 12)), 1.5);
      if (this.bytes) {
        const first = pos + Math.floor(-head / PITCH), count = Math.ceil(w / PITCH) + 1;
        g.fillStyle = '#14100c';
        g.beginPath();
        for (const h of holes(this.bytes, first, count)) {
          const cx = x(first + h.row) + PITCH / 2, cy = trackY(h.track), r = h.sprocket ? 1.2 : 2.3;
          g.moveTo(cx + r, cy);
          g.arc(cx, cy, r, 0, 7);
        }
        g.fill();
      }
    }
    // the head: two rails and the line that is read or punched
    g.fillStyle = '#4a4238';
    g.fillRect(head - 9, 0, 9 * 2 + PITCH, 8);
    g.fillRect(head - 9, HEIGHT - 8, 9 * 2 + PITCH, 8);
    g.fillStyle = this.drive.status.active ? 'rgb(255 178 62 / .55)' : 'rgb(255 178 62 / .22)';
    g.fillRect(head, 8, PITCH, HEIGHT - 16);
    setClass(this.canvas, 'is-empty', !this.drive.status.loaded);
  }
}
