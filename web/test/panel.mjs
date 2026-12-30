// node web/test/panel.mjs  (needs web/rusty8.wasm, see ./mk wasm)
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { Machine, KEY } from '../js/machine.js';
import { glow, brightness, Switches } from '../js/panel-logic.js';
import { DEMOS, runDemo } from '../js/panel-demos.js';

const wasm = await WebAssembly.compile(await readFile(new URL('../rusty8.wasm', import.meta.url)));
const make = async (modelE = true) => new Machine((await WebAssembly.instantiate(wasm, {})).exports, modelE);
const near = (a, b, eps, what) => assert.ok(Math.abs(a - b) < eps, `${what}: ${a} is not ${b}`);
const tests = {
  'filament: known factors at 100 Hz'() {
    near(glow(0, 1, 10), 0.2775, 1e-9, 'rise');
    near(glow(1, 0, 10), 1 - 0.0975, 1e-9, 'fall');
  },
  'filament: independent of the frame rate'() {
    for (const [from, to] of [[0, 1], [1, 0], [0.2, 0.7]]) {
      const run = (dt, n) => { let h = from; for (let i = 0; i < n; i++) h = glow(h, to, dt); return h; };
      near(run(2, 30), run(20, 3), 1e-9, `${from} to ${to}`);
    }
  },
  'filament: settles, brightness is monotonic'() {
    let h = 0;
    for (let i = 0; i < 100; i++) h = glow(h, 0.5, 16);
    assert.equal(h, 0.5);
    for (let i = 0; i < 200; i++) h = glow(h, 0, 16);
    assert.equal(h, 0);
    assert.equal(brightness(0), 0);
    assert.equal(brightness(1), 1);
    for (let x = 0; x < 1; x += 0.01) assert.ok(brightness(x + 0.01) >= brightness(x));
  },
  async 'switches: leftmost is the highest bit'() {
    const m = await make(), s = new Switches(m);
    s.set('sr0', true); assert.equal(m.sr, 0o4000);
    s.set('sr11', true); assert.equal(m.sr, 0o4001);
    s.set('sr0', false); assert.equal(m.sr, 1);
    s.set('df0', true); s.set('if2', true);
    assert.deepEqual([m.dfSwitches, m.ifSwitches], [4, 1]);
    assert.ok(s.isOn('df0') && !s.isOn('df1') && s.isOn('if2') && s.isOn('sr11'));
    for (const d of [7, 5, 2, 1, 6]) s.digit('sr', d);
    assert.equal(m.sr, 0o5216);
    s.press('loadAdd');
    const r = m.regs();
    assert.deepEqual([r.pc, r.df, r.if], [0o15216, 4, 1]);
  },
  async 'toggle in a program, examine, single steps, run, stop'() {
    const m = await make(), s = new Switches(m);
    const dial = v => { for (let i = 0; i < 12; i++) s.set('sr' + i, (v >> (11 - i) & 1) === 1); };
    dial(0o200); s.press('loadAdd');
    for (const w of [0o7001, 0o5200]) { dial(w); s.press('dep'); }
    dial(0o200); s.press('loadAdd'); s.press('exam');
    assert.equal(m.regs().mb, 0o7001);
    s.press('loadAdd');
    s.set('singInst', true);
    s.press('start');
    assert.deepEqual([m.regs().pc, m.regs().ac, m.regs().running], [0o201, 1, false]);
    s.press('cont'); s.press('cont');
    assert.deepEqual([m.regs().pc, m.regs().ac], [0o201, 2]);
    s.set('singInst', false);
    s.press('cont');
    m.advance(16);
    assert.ok(m.regs().running && m.regs().ac > 100);
    s.set('singStep', true);
    assert.equal(m.regs().running, false);
    m.key(KEY.cont);  // started by another part of the page
    m.advance(1);
    assert.equal(m.regs().running, false);
    s.set('singStep', false); s.press('cont'); m.advance(1); s.press('stop');
    assert.equal(m.regs().running, false);
  },
  async 'SING STEP shows fetch, defer and execute one by one'() {
    const m = await make(), s = new Switches(m);
    m.poke(0o200, 0o1610); m.poke(0o201, 0o7402); m.poke(0o210, 0o300); m.poke(0o300, 5);  // TAD I 210; HLT
    m.setSwitches({ sr: 0o200 });
    s.press('loadAdd'); s.set('singStep', true); s.press('start');
    const seen = [];
    for (let i = 0; i < 3; i++) {
      let lamps;
      m.addEventListener('frame', e => { lamps = e.detail.lamps; }, { once: true });
      m.advance(16);  // drops the time of the cycle itself
      m.addEventListener('frame', e => { lamps = e.detail.lamps; }, { once: true });
      m.advance(16);
      const r = m.regs();
      seen.push([['FETCH', 'EXECUTE', 'DEFER'].filter((_, k) => lamps[5 * 12 + 8 + k] > 0.9).join(), r.ma, r.mb, r.ac]);
      s.press('cont');
    }
    assert.deepEqual(seen, [['FETCH', 0o200, 0o1610, 0], ['DEFER', 0o210, 0o300, 0], ['EXECUTE', 0o300, 5, 5]]);
    assert.equal(m.regs().ma, 0o201);  // the fourth press fetched the HLT
  },
};
for (const modelE of [true, false]) for (const demo of DEMOS) {
  tests[`demo ${demo.id} on the 8/${modelE ? 'E' : 'I'}`] = async () => {
    const m = await make(modelE);
    runDemo(m, demo);
    const seen = new Set(), pcs = new Set();
    for (let i = 0; i < 600; i++) {
      m.advance(10);
      const r = m.regs();
      assert.ok(r.running, `stopped at ${r.pc.toString(8)}`);
      seen.add(`${r.link}${r.ac.toString(8)}`); pcs.add(r.pc);
      if (demo.id === 'mirror') assert.ok([0, 0o5070, 0o2707].includes(r.ac), r.ac.toString(8));
    }
    if (demo.id === 'rotate') for (let b = 0; b < 12; b++) assert.ok(seen.has('0' + (1 << b).toString(8)), `bit ${b}`);
    if (demo.id === 'wander') assert.ok(seen.size > 50 && pcs.size > 50, `${seen.size} ${pcs.size}`);
    if (demo.id === 'blinker') assert.ok(seen.has('05252') && seen.has('12525') || seen.has('15252') && seen.has('02525'));
  };
}
let failed = 0;
for (const [name, test] of Object.entries(tests)) {
  try { await test(); console.log('ok  ', name); } catch (e) { failed++; console.log('FAIL', name, '\n    ', e.message); }
}
process.exit(failed ? 1 : 0);
