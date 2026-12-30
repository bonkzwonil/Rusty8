// A TU56 DECtape transport. The angle and the size of both reels follow from the tape position.
import { el, setText, setClass, calm, Lamp } from './media-dom.js';
import { Controls, acceptDrops } from './media-controls.js';
import { reels, tangent, blockAt, BLOCKS, FLANGE } from './media-tape.js';

const SCALE = 100 / FLANGE;              // the flange is 100 units wide
const LEFT = 112, RIGHT = 388, Y = 110;  // reel centres
const GUIDE = { left: 216, right: 284, y: 204 };
const HUB = 1.15 * SCALE;

// The label makes the reel look different at every angle, the windows show the tape
const wedge = (a0, a1, r0, r1) => {
  const p = (a, r) => `${(r * Math.cos(a)).toFixed(1)} ${(r * Math.sin(a)).toFixed(1)}`;
  return `M${p(a0, r0)}L${p(a0, r1)}A${r1} ${r1} 0 0 1 ${p(a1, r1)}L${p(a1, r0)}A${r0} ${r0} 0 0 0 ${p(a0, r0)}Z`;
};
const spokes = [0, 1, 2].map(i => wedge(i * 2.0944 + 0.25, i * 2.0944 + 1.05, 20, 46)).join('');
const reel = side => `
  <g class="tu-reel tu-${side}" transform="translate(${side === 'left' ? LEFT : RIGHT} ${Y})">
    <circle class="tu-pack" r="80"/><circle class="tu-pack-shine" r="70"/>
    <circle class="tu-flange" r="100"/>
    <g class="tu-spin">
      <circle class="tu-hub" r="${HUB.toFixed(1)}"/>
      <path class="tu-label" d="${wedge(-2.3, -0.85, 22, 55)}"/>
      <path class="tu-holes" d="${spokes}"/>
      <path class="tu-mark" d="M62 0H96"/>
    </g>
    <circle class="tu-blur" r="38"/>
    <path class="tu-sheen" d="${wedge(-2.2, -1.75, 30, 98)}${wedge(0.94, 1.39, 30, 98)}"/>
    <circle class="tu-cap" r="17"/><path class="tu-cap-slot" d="M-9 0H9M0 -9V9"/>
  </g>`;
const spindle = (side, x) => `
  <g class="tu-spindle tu-spindle-${side}" transform="translate(${x} ${Y})">
    <circle r="34"/><path d="M0 -30V30M-26 -15L26 15M-26 15L26 -15"/></g>`;

const DRAWING = `
  <svg class="tu-face" viewBox="0 0 500 236" aria-hidden="true">
    ${spindle('left', LEFT)}${spindle('right', RIGHT)}
    <path class="tu-path"/>
    <path class="tu-block" d="M206 236V214Q206 196 224 196H276Q294 196 294 214V236Z"/>
    <rect class="tu-gap" x="232" y="190" width="36" height="24" rx="3"/>
    ${reel('left')}${reel('right')}
  </svg>`;

export class Transport {
  /** `pickUnit(transport, unit)` is called when the unit switch is turned. */
  constructor(drive, pickUnit) {
    this.select = new Lamp('Select');
    this.enabled = new Lamp('Write enabled');
    this.unit = el('select.tu-unit', { onchange: () => pickUnit(this, +this.unit.value) },
      ...Array.from({ length: 8 }, (_, u) => el('option', { value: u }, String(u))));
    this.lock = el('button.tu-lock', {
      type: 'button', role: 'switch', onclick: () => this.drive.attempt(() => this.drive.setLock(!this.drive.status.writeLocked)),
    }, el('span', {}, 'Write enabled'), el('i'), el('span', {}, 'Write lock'));
    this.direction = el('span.tu-direction');
    this.name = el('strong.md-name');
    this.place = el('span.md-place');
    this.controls = new Controls({ blank: 'New blank tape' });
    this.el = el('div.tu-transport');
    this.el.innerHTML = DRAWING;
    this.el.append(
      el('div.tu-panel', {},
        el('label.tu-unit-label', {}, 'Unit ', this.unit),
        this.lock,
        el('div.tu-lamps', {}, this.select.el, this.enabled.el)),
      el('div.tu-info', {}, el('div.md-line', {}, this.name, this.direction, this.place), this.controls.el));
    const $ = s => this.el.querySelector(s);
    this.parts = Object.fromEntries(['left', 'right'].map(side => [side, {
      pack: $(`.tu-${side} .tu-pack`), shine: $(`.tu-${side} .tu-pack-shine`), spin: $(`.tu-${side} .tu-spin`), r: 0, angle: 0,
    }]));
    this.path = $('.tu-path');
    acceptDrops(this.el, () => this.drive);
    this.use(drive);
  }

  use(drive) {
    this.drive = drive;
    this.unit.value = drive.unit;
    this.pos = null;
    this.update();
  }

  /** After mounting, unmounting and other operations. */
  update() {
    const d = this.drive, s = d.status;
    this.shown = d.signature(s);
    setClass(this.el, 'is-loaded', s.loaded);
    setText(this.name, s.loaded ? d.title() : 'No tape');
    this.lock.setAttribute('aria-checked', s.writeLocked);
    this.lock.setAttribute('aria-label', `Write lock of ${d.label}`);
    this.lock.disabled = !s.loaded;
    this.controls.update(d);
    this.pos = null;
    this.frame(performance.now());
  }

  frame(now) {
    const d = this.drive, s = d.status;
    if (d.signature(s) !== this.shown) return this.update();
    this.select.set(s.loaded && s.active, now);
    this.enabled.set(s.loaded && !s.writeLocked, now);
    setText(this.direction, s.motion > 0 ? 'forward' : s.motion < 0 ? 'reverse' : '');
    if (!s.loaded) { setText(this.place, ''); return; }
    if (s.pos === this.pos) { setClass(this.el, 'is-fast', false); return; }
    if (calm.matches && this.pos !== null && now - this.drawn < 500) return;
    this.drawn = now;
    this.pos = s.pos;
    const f = s.len ? s.pos / s.len : 0;
    const block = blockAt(s.pos);
    setText(this.place, block === null ? 'End zone' : `Block ${block} of ${BLOCKS}`);
    this.turn(reels(f));
  }

  turn(r) {
    let resized = false, step = 0;
    for (const side of ['left', 'right']) {
      const p = this.parts[side], radius = r[side].radius * SCALE;
      if (Math.abs(radius - p.r) > 0.15) {
        p.r = radius;
        p.pack.setAttribute('r', radius.toFixed(1));
        p.shine.setAttribute('r', ((radius + HUB) / 2).toFixed(1));
        resized = true;
      }
      if (!calm.matches) {
        step = Math.max(step, Math.abs(r[side].angle - p.angle));
        p.angle = r[side].angle;
        p.spin.setAttribute('transform', `rotate(${(p.angle % 360).toFixed(1)})`);
      }
    }
    setClass(this.el, 'is-fast', step > 25);
    if (resized) {
      const [ax, ay] = tangent(LEFT, Y, this.parts.left.r, GUIDE.left, GUIDE.y);
      const [bx, by] = tangent(RIGHT, Y, this.parts.right.r, GUIDE.right, GUIDE.y);
      this.path.setAttribute('d', `M${ax.toFixed(1)} ${ay.toFixed(1)}L${GUIDE.left} ${GUIDE.y - 4}Q222 197 232 197H268Q278 197 ${GUIDE.right} ${GUIDE.y - 4}L${bx.toFixed(1)} ${by.toFixed(1)}`);
    }
  }
}
