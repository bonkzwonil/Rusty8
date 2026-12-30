// Lamp light on a canvas over the drawing. Each brightness step is painted once as a small
// picture; a frame only clears and repaints the lamp rows in which a step has changed.
import { glow, brightness, RISE, FALL, CALM } from './panel-logic.js';

const STEPS = 48;
const RADIUS = 25;  // halo, in units of the drawing; rows are at least 2 * RADIUS apart

const mix = (a, b, t) => a.map((v, i) => Math.round(v + (b[i] - v) * t));
const css = (c, alpha) => `rgba(${c[0]},${c[1]},${c[2]},${alpha})`;
/** Colour of a filament: deep red when barely warm, then orange, then a warm yellow. */
function colour(t) {
  const EMBER = [150, 34, 6], ORANGE = [255, 128, 28], WARM = [255, 190, 92];
  return t < 0.5 ? mix(EMBER, ORANGE, t * 2) : mix(ORANGE, WARM, t * 2 - 1);
}

function sprite(t, scale) {
  const c = document.createElement('canvas');
  c.width = c.height = Math.ceil(2 * RADIUS * scale);
  const g = c.getContext('2d'), m = c.width / 2, r = 7 * scale;
  const tint = colour(t), core = mix(tint, [255, 246, 214], t ** 1.5);
  const halo = g.createRadialGradient(m, m, r * 0.7, m, m, m);
  const power = 0.6 * t ** 1.6;
  for (const [o, a] of [[0, 1], [0.18, 0.6], [0.4, 0.24], [0.7, 0.06], [1, 0]]) halo.addColorStop(o, css(tint, a * power));
  g.fillStyle = halo;
  g.fillRect(0, 0, c.width, c.width);
  const lens = g.createRadialGradient(m, m, 0, m, m, r);
  const a = Math.min(1, 0.12 + 1.15 * t);
  lens.addColorStop(0, css(core, a));
  lens.addColorStop(0.45, css(mix(core, tint, 0.4), a));
  lens.addColorStop(1, css(mix(tint, [120, 40, 0], 0.25), a * 0.85));
  g.fillStyle = lens;
  g.beginPath(); g.arc(m, m, r, 0, 7); g.fill();
  return c;
}

export class LampGlow {
  constructor(canvas) {
    this.canvas = canvas;
    this.g = canvas.getContext('2d');
    this.heat = new Float32Array(96);
    this.step = new Uint8Array(96);
    this.calm = false;
    this.lamps = [];
  }

  /** New drawing or new size. `width` in CSS pixels. */
  layout({ w, h, lamps, bands }, width) {
    const ratio = Math.min(2, window.devicePixelRatio || 1);
    const px = Math.max(1, Math.round(width * ratio));
    this.scale = px / w;
    this.canvas.width = px;
    this.canvas.height = Math.round(h * this.scale);
    this.lamps = lamps;
    this.bands = bands.map((b, i) => ({
      x: Math.floor((b.x - 8) * this.scale), y: Math.floor(b.y * this.scale),
      w: Math.ceil((b.w + 16) * this.scale), h: Math.ceil(b.h * this.scale),
      lamps: lamps.filter(l => l.band === i),
    }));
    this.sprites = Array.from({ length: STEPS + 1 }, (_, i) => i && sprite(i / STEPS, this.scale));
    this.bands.forEach(b => this.paint(b));
  }

  /** Advance the filaments by `dt` ms with the given duty cycles and repaint what changed. */
  update(duty, dt) {
    const rise = this.calm ? CALM : RISE, fall = this.calm ? CALM : FALL;
    const dirty = new Set();
    for (const { index, band } of this.lamps) {
      const heat = this.heat[index] = glow(this.heat[index], duty[index], dt, rise, fall);
      const step = Math.round(brightness(heat) * STEPS);
      if (step !== this.step[index]) { this.step[index] = step; dirty.add(band); }
    }
    for (const b of dirty) this.paint(this.bands[b]);
    return dirty.size;
  }

  paint(b) {
    const { g, scale } = this;
    g.save();
    g.beginPath(); g.rect(b.x, b.y, b.w, b.h); g.clip();
    g.clearRect(b.x, b.y, b.w, b.h);
    g.globalCompositeOperation = 'lighter';
    for (const { index, x, y } of b.lamps) {
      const s = this.sprites[this.step[index]];
      if (s) g.drawImage(s, Math.round(x * scale - s.width / 2), Math.round(y * scale - s.width / 2));
    }
    g.restore();
  }
}
