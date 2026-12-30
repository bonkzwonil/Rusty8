// The front panel: drawing, lamps, switches and the register values below.
import { drawPanel } from './panel-draw.js';
import { LampGlow } from './panel-lamps.js';
import { Switches, KEYS } from './panel-logic.js';
import { click } from './panel-click.js';

// CSS pixels
const formFor = width => width < 560 ? 'narrow' : width < 1000 ? 'compact' : 'wide';
const oct = (v, n = 4) => v.toString(8).padStart(n, '0');
const VALUES = [
  ['PC', 'Program counter with instruction field', r => oct(r.pc, 5)],
  ['MA', 'Memory address with field', r => oct(r.ma, 5)],
  ['MB', 'Memory buffer', r => oct(r.mb)],
  ['L', 'Link', r => String(r.link)],
  ['AC', 'Accumulator', r => oct(r.ac)],
  ['MQ', 'Multiplier quotient', r => oct(r.mq)],
  ['SC', 'Step counter', r => oct(r.sc, 2)],
  ['DF', 'Data field', r => String(r.df)],
  ['IF', 'Instruction field', r => String(r.if)],
  ['SR', 'Switch register', (r, m) => oct(m.sr)],
];

export function mountPanel(root, machine) {
  root.innerHTML = `
    <div class="panel-frame"><canvas class="panel-light" aria-hidden="true"></canvas></div>
    <div class="panel-below">
      <p class="panel-state" role="status"></p>
      <dl class="panel-values">${VALUES.map(([k, title]) => `<div title="${title}"><dt>${k}</dt><dd></dd></div>`).join('')}</dl>
      <label class="panel-sound"><input type="checkbox"> Switch clicks</label>
    </div>`;
  const frame = root.querySelector('.panel-frame'), canvas = root.querySelector('canvas');
  const state = root.querySelector('.panel-state');
  const cells = [...root.querySelectorAll('.panel-values dd')];
  const list = root.querySelector('.panel-values');
  const sound = root.querySelector('.panel-sound input');
  const switches = new Switches(machine), light = new LampGlow(canvas);
  let art = null, width = 0, shown = '';

  // ---- size
  function layout() {
    const w = frame.clientWidth;
    if (!w || w === width) return;
    width = w;
    const form = formFor(w);
    if (art?.form !== form) {
      releaseAll();
      art?.svg.remove();
      art = { ...drawPanel(form), form };
      frame.prepend(art.svg);
      for (const ids of groups()) art.rockers.get(ids[0]).setAttribute('tabindex', 0);
      shown = '';
      showSwitches();
    }
    light.layout(art, w);
  }

  // ---- switches
  function showSwitches() {
    const now = `${machine.sr} ${machine.dfSwitches} ${machine.ifSwitches} ${switches.singStep} ${switches.singInst}`;
    if (now === shown) return;
    shown = now;
    for (const [id, g] of art.rockers) {
      if (KEYS.includes(id)) continue;
      const on = switches.isOn(id);
      g.classList.toggle('on', on);
      g.setAttribute('aria-checked', on);
    }
  }
  function set(id, on) {
    if (switches.isOn(id) === on) return;
    switches.set(id, on);
    if (sound.checked) click(on);
    showSwitches();
  }
  const held = new Set();
  function press(id) {
    if (held.has(id)) return;
    held.add(id);
    art.rockers.get(id).classList.add('pressed');
    if (sound.checked) click(true);
    switches.press(id);
  }
  function release(id) {
    if (!held.delete(id)) return;
    art.rockers.get(id).classList.remove('pressed');
    if (sound.checked) click(false);
  }
  const drags = new Map(); // pointer id -> { key } or { row, on, x, y }
  function releaseAll() {
    drags.clear();
    for (const id of [...held]) release(id);
  }

  const idOf = target => target?.closest?.('.rocker')?.dataset.id;
  const rowOf = id => /^(sr|df|if)\d/.test(id) ? (id.startsWith('sr') ? 'sr' : 'field') : id;

  frame.addEventListener('pointerdown', e => {
    const id = idOf(e.target);
    if (!id || e.button) return;
    e.preventDefault();
    frame.setPointerCapture?.(e.pointerId);
    focus(id, false);
    if (KEYS.includes(id)) {
      drags.set(e.pointerId, { key: id });
      press(id);
    } else {
      const on = !switches.isOn(id);
      drags.set(e.pointerId, { row: rowOf(id), on, x: e.clientX, y: e.clientY });
      set(id, on);
    }
  });
  frame.addEventListener('pointermove', e => {
    const d = drags.get(e.pointerId);
    if (!d?.row) return;
    // a fast finger skips switches between two events, so walk along the way
    const dx = e.clientX - d.x, dy = e.clientY - d.y, n = Math.ceil(Math.hypot(dx, dy) / 6);
    for (let i = 1; i <= n; i++) {
      const id = idOf(document.elementFromPoint(d.x + dx * i / n, d.y + dy * i / n));
      if (id && rowOf(id) === d.row) set(id, d.on);
    }
    d.x = e.clientX; d.y = e.clientY;
  });
  const drop = e => {
    const d = drags.get(e.pointerId);
    drags.delete(e.pointerId);
    if (d?.key) release(d.key);
  };
  frame.addEventListener('pointerup', drop);
  frame.addEventListener('pointercancel', drop);
  frame.addEventListener('contextmenu', e => { if (idOf(e.target)) e.preventDefault(); });
  // screen readers send a click without a pointer
  frame.addEventListener('click', e => {
    const id = idOf(e.target);
    if (!id || e.detail || e.pointerType) return;
    if (KEYS.includes(id)) { press(id); setTimeout(() => release(id), 120); } else set(id, !switches.isOn(id));
  });

  // ---- keyboard: one tab stop per group, arrows inside
  function groups() {
    const ids = [...art.rockers.keys()];
    return ['sr', 'field'].map(r => ids.filter(id => rowOf(id) === r)).concat([ids.filter(id => rowOf(id) === id)]);
  }
  function focus(id, really = true) {
    for (const g of groups().find(ids => ids.includes(id))) art.rockers.get(g).setAttribute('tabindex', g === id ? 0 : -1);
    if (really) art.rockers.get(id).focus();
  }
  frame.addEventListener('keydown', e => {
    const id = idOf(e.target);
    if (!id || e.ctrlKey || e.metaKey || e.altKey) return;
    const ids = groups().find(g => g.includes(id)), i = ids.indexOf(id), isKey = KEYS.includes(id);
    if (e.key === 'ArrowLeft') focus(ids[Math.max(0, i - 1)]);
    else if (e.key === 'ArrowRight') focus(ids[Math.min(ids.length - 1, i + 1)]);
    else if (e.key === 'Home') focus(ids[0]);
    else if (e.key === 'End') focus(ids[ids.length - 1]);
    else if (e.key === ' ' || e.key === 'Enter') { if (!e.repeat) isKey ? press(id) : set(id, !switches.isOn(id)); }
    else if (e.key === 'ArrowUp' && !isKey) set(id, true);
    else if (e.key === 'ArrowDown' && !isKey) set(id, false);
    else if (/^[0-7]$/.test(e.key) && /^(sr|df|if)\d/.test(id)) {
      switches.digit(id.slice(0, 2), Number(e.key));
      if (sound.checked) click(true);
      showSwitches();
    } else return;
    e.preventDefault();
  });
  frame.addEventListener('keyup', e => { const id = idOf(e.target); if (KEYS.includes(id)) release(id); });
  frame.addEventListener('focusout', e => { const id = idOf(e.target); if (KEYS.includes(id)) release(id); });
  window.addEventListener('blur', releaseAll);
  document.addEventListener('visibilitychange', () => { if (document.hidden) releaseAll(); });

  // ---- values
  let rate = null, last = null, texts = [];
  function showValues(regs) {
    const now = performance.now();
    if (!regs.running) { last = null; rate = null; }
    else if (!last || regs.icount < last.icount) last = { t: now, icount: regs.icount };
    else if (now - last.t > 700) {
      rate = (regs.icount - last.icount) / (now - last.t) * 1000;
      last = { t: now, icount: regs.icount };
    }
    let s = switches.single ? 'Stopped, single instructions' : 'Stopped';
    if (regs.running) {
      s = rate === null ? 'Running' : rate >= 1e6 ? `Running, ${(rate / 1e6).toFixed(1)} million instructions a second`
        : `Running, ${Math.round(rate / 1000)} thousand instructions a second`;
    }
    if (s !== state.textContent) {
      // the changing rate is for the eye only
      state.setAttribute('aria-live', rate === null ? 'polite' : 'off');
      state.textContent = s;
    }
    list.classList.toggle('running', regs.running);
    VALUES.forEach(([k, , f], i) => {
      const v = regs.running && k !== 'SR' ? '\u2013' : f(regs, machine);
      if (v !== texts[i]) cells[i].textContent = texts[i] = v;
    });
  }

  machine.addEventListener('frame', ({ detail }) => {
    light.update(detail.lamps, detail.dt);
    showSwitches();
    showValues(detail.regs);
  });

  const calm = matchMedia('(prefers-reduced-motion: reduce)');
  const setCalm = () => { light.calm = calm.matches; };
  calm.addEventListener('change', setCalm);
  setCalm();
  layout();
  new ResizeObserver(layout).observe(frame);
  return {
    /** Programs started from the page must not trip over a forgotten SING INST. */
    clearSingle() { set('singStep', false); set('singInst', false); },
  };
}
