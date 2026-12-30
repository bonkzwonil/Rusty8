// RK05, RX01 and RF08 in one line each: lamp, name, head position, buttons.
import { el, setText, setClass, Lamp } from './media-dom.js';
import { Controls, acceptDrops } from './media-controls.js';

export class DiskUnit {
  constructor(drive, step) {
    this.drive = drive; this.step = step; // "Cylinder" or "Track"
    this.lamp = new Lamp(drive.label);
    this.name = el('span.md-name');
    this.place = el('span.md-place');
    this.marker = el('i');
    this.lockBox = el('input', { type: 'checkbox', onchange: () => drive.attempt(() => drive.setLock(this.lockBox.checked)) });
    this.lock = el('label.dk-lock', {}, this.lockBox, 'Write lock');
    this.controls = new Controls({ blank: 'New blank' });
    this.el = el('div.dk-unit', {},
      this.lamp.el, this.name,
      el('div.dk-scale', { 'aria-hidden': 'true' }, this.marker), this.place,
      this.lock, this.controls.el);
    acceptDrops(this.el, () => this.drive);
    this.update();
  }

  update() {
    const d = this.drive, s = d.status;
    this.shown = d.signature(s);
    setClass(this.el, 'is-loaded', s.loaded);
    setText(this.name, s.loaded ? d.title() : 'Empty');
    this.lockBox.checked = s.writeLocked;
    this.controls.update(d);
    this.pos = null;
    this.frame(performance.now());
  }

  frame(now) {
    const d = this.drive, s = d.status;
    if (d.signature(s) !== this.shown) return this.update();
    this.lamp.set(s.loaded && s.active, now);
    if (s.pos === this.pos) return;
    this.pos = s.pos;
    setText(this.place, s.loaded ? `${this.step} ${s.pos}` : '');
    const last = Math.max(1, s.len - 1);
    this.marker.style.left = `${Math.min(1, s.pos / last) * 100}%`;
  }
}
