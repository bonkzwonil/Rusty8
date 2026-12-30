// Drawing of the PDP-8/I front panel as SVG, after the colour photo on the Small Computer
// Handbook of 1967/68. Three arrangements: `wide` as on the machine, with the switches
// exactly below their lamps; `compact`, the same without the part left of the lamps; and
// `narrow` with the lamps and switches stacked for phones.

const NS = 'http://www.w3.org/2000/svg';
export function el(name, attrs = {}, parent, text) {
  const e = document.createElementNS(NS, name);
  for (const k in attrs) e.setAttribute(k, attrs[k]);
  if (text !== undefined) e.textContent = text;
  parent?.append(e);
  return e;
}

const PITCH = 36;
const REGISTERS = ['PROGRAM COUNTER', 'MEMORY ADDRESS', 'MEMORY BUFFER', 'ACCUMULATOR', 'MULTIPLIER QUOTIENT'];
const INSTRUCTIONS = ['AND', 'TAD', 'ISZ', 'DCA', 'JMS', 'JMP', 'IOT', 'OPR'];
const STATES = ['FETCH', 'EXECUTE', 'DEFER', 'WORD COUNT', 'CURRENT ADDRESS', 'BREAK'];
const STATUS = ['ION', 'PAUSE', 'RUN'];
// place in the lamp array of the machine: row * 12 + column, see crates/core/src/panel.rs
const at = (row, col) => row * 12 + col;

const range = (n, f) => Array.from({ length: n }, (_, i) => f(i));
const bits = (reg, n) => range(n, i => reg + i);
const FIELDS = [['df', 'DATA FIELD', 3], ['if', 'INST FIELD', 3]];
const KEYCAPS = [
  ['start', 'START'], ['loadAdd', 'LOAD ADD'], ['dep', 'DEP'], ['exam', 'EXAM'], ['cont', 'CONT'], ['stop', 'STOP'],
  ['singStep', 'SING STEP'], ['singInst', 'SING INST'],
];
const keyColour = id => id === 'start' || id.startsWith('sing') ? 'rust' : 'cream';

const SPOKEN = {
  start: 'Start', loadAdd: 'Load address', dep: 'Deposit', exam: 'Examine', cont: 'Continue', stop: 'Stop',
  singStep: 'Single step', singInst: 'Single instruction',
  sr: 'Switch register', df: 'Data field', if: 'Instruction field',
};
const TIPS = {
  start: 'Clear AC, link and devices, then run from the program counter',
  loadAdd: 'Copy the switch register and the field switches to the program counter',
  dep: 'Store the switch register in memory and go to the next address',
  exam: 'Show the memory word in MEMORY BUFFER and go to the next address',
  cont: 'Run on from the program counter',
  stop: 'Halt after the present instruction',
  singStep: 'Halt after every memory cycle; CONT then shows FETCH, DEFER and EXECUTE one by one',
  singInst: 'Halt after every instruction; CONT then runs one at a time',
};

/** Draws everything into a new <svg>. `form` is wide, compact or narrow. Returns { svg, w, h, lamps: [{index, x, y, band}], bands, rockers: Map } */
export function drawPanel(form) {
  const narrow = form === 'narrow', compact = form === 'compact';
  const left = compact ? 212 : 0;  // cut off there
  const [w, h] = narrow ? [460, 884] : [1216 - left, 590];
  const svg = el('svg', { viewBox: `${left} 0 ${w} ${h}`, class: `panel-art ${form}` });
  const defs = el('defs', {}, svg);
  const shade = el('linearGradient', { id: 'rocker-shade', x1: 0, x2: 0, y1: 0, y2: 1 }, defs);
  for (const [offset, color, opacity] of [[0, '#fff', .2], [.3, '#fff', .03], [.6, '#000', .04], [1, '#000', .3]]) {
    el('stop', { offset, 'stop-color': color, 'stop-opacity': opacity }, shade);
  }
  const lens = el('radialGradient', { id: 'lens', cy: .4 }, defs);
  el('stop', { offset: 0, 'stop-color': '#3b2a1e' }, lens);
  el('stop', { offset: 1, 'stop-color': '#1c1510' }, lens);

  const art = el('g', { 'aria-hidden': true }, svg);
  const lamps = [], bands = [], rockers = new Map();
  const text = (x, y, s, cls = 'label', parent = art) => el('text', { x, y, class: cls }, parent, s);
  const lamp = (index, x, y, band) => {
    lamps.push({ index, x: x - left, y, band });
    el('circle', { cx: x, cy: y, r: 7.5, class: 'lens' }, art);
  };
  const band = (x, y, bw, bh) => bands.push({ x: x - left, y, w: bw, h: bh }) - 1;
  const recess = (x, y, rw, rh) => el('rect', { x, y, width: rw, height: rh, rx: 7, class: 'glass' }, art);

  /** Lamps of a register below a labelled line; small ticks part the octal digits. */
  const row = (slotX, y, label, indices, b) => {
    const x2 = slotX + indices.length * PITCH;
    text((slotX + x2) / 2, y, label);
    el('path', { d: `M${slotX + 4} ${y + 6}H${x2 - 4}`, class: 'line' }, art);
    if (indices.length === 12) {
      for (let i = 3; i < 12; i += 3) el('path', { d: `M${slotX + i * PITCH} ${y + 6}v5`, class: 'line' }, art);
    }
    indices.forEach((n, i) => lamp(n, slotX + (i + .5) * PITCH, y + 23, b));
  };
  const column = (x, y, pitch, names, first, b) => names.forEach((name, i) => {
    lamp(typeof first === 'function' ? first(i) : first + i, x, y + i * pitch, b);
    // the large type of `compact` needs two lines for the longest name
    const lines = compact && name.length > 11 ? name.split(' ') : [name];
    lines.forEach((s, k) => text(x + 14, y + i * pitch + 4.5 + (k - (lines.length - 1) / 2) * 13, s, 'label left'));
  });

  const rocker = (parent, id, x, y, rw, rh, colour) => {
    const key = id in TIPS, latching = !key || id.startsWith('sing');
    const reg = id.slice(0, 2), n = Number(id.slice(2)), last = reg === 'sr' ? 11 : 2;
    const g = el('g', {
      class: `rocker ${colour}`, 'data-id': id, transform: `translate(${x} ${y})`, tabindex: -1,
      role: latching ? 'switch' : 'button',
      'aria-label': key ? SPOKEN[id] : `${SPOKEN[reg]}, bit ${n}, octal value ${(1 << (last - n)).toString(8)}`,
    }, parent);
    if (latching) g.setAttribute('aria-checked', 'false');
    if (key) el('title', {}, g, TIPS[id]);
    el('rect', { width: rw, height: rh, class: 'well' }, g);
    const p = el('g', { class: 'paddle' }, g), top = 7, ph = rh - 14;
    // the edge that comes forward: below when the paddle is up, above when it is down
    el('rect', { x: 1.5, y: top + 6, width: rw - 3, height: ph, rx: 3, class: 'edge below' }, p);
    el('rect', { x: 1.5, y: top - 5, width: rw - 3, height: ph, rx: 3, class: 'edge above' }, p);
    el('rect', { x: 1.5, y: top, width: rw - 3, height: ph, rx: 3.5, class: 'face' }, p);
    el('rect', { x: 1.5, y: top, width: rw - 3, height: ph, rx: 3.5, fill: 'url(#rocker-shade)' }, p);
    el('rect', { x: rw * .2, y: top + 4, width: rw * .6, height: 2, rx: 1, class: 'shine' }, p);
    el('rect', { x: 1, y: 1, width: rw - 2, height: rh - 2, rx: 5, class: 'focus' }, g);
    rockers.set(id, g);
  };
  const group = name => el('g', { role: 'group', 'aria-label': name }, svg);
  const stripe = (x, y, sw, colour) => el('rect', { x: x + 2, y, width: sw - 4, height: 4, class: colour }, art);

  el('rect', { x: left, width: w, height: h, rx: 12, class: 'cabinet' }, art);

  if (!narrow) {
    const X = 244, slot = n => X + n * PITCH, R = 26;
    recess(left + 14, 14, w - 28, 436);
    recess(left + 14, 464, w - 28, 112);
    header(art, left + 32, 32, w - 64, 34);
    if (!compact) crib(art, 32, 96, 188, 326);

    let b = band(X, 98, 18 * PITCH, 2 * R);
    FIELDS.forEach(([, label], f) => row(slot(f * 3), 101, label, range(3, i => at(7, f * 3 + i)), b));
    REGISTERS.forEach((label, r) => {
      const y = 101 + r * 62;
      if (r) b = band(X, y - 3, 18 * PITCH, 2 * R);
      row(slot(6), y, label, range(12, i => at(r, i)), b);
      if (r === 3) row(slot(5), y, 'LINK', [at(7, 6)], b);
      if (r === 4) row(slot(0), y, 'STEP COUNTER', range(5, i => at(6, 5 + i)), b);
    });

    const bx = slot(18) + 6;
    el('rect', { x: bx, y: 96, width: 8 * PITCH - 6, height: 296, class: 'frame' }, art);
    b = band(bx + 1, 90, 8 * PITCH - 8, 306);
    column(bx + 20, 118, 35.5, INSTRUCTIONS, at(5, 0), b);
    column(bx + 90, 118, 35.5, STATES, i => i < 4 ? at(5, 8 + i) : at(6, i - 4), b);
    column(bx + (compact ? 212 : 222), 118, 35.5, STATUS, at(6, 2), b);

    const fields = group('Field switches'), sr = group('Switch register'), keys = group('Keys');
    const place = (parent, id, n, colour) => rocker(parent, id, slot(n) + .5, 472, PITCH - 1, 96, colour);
    FIELDS.forEach(([reg, label, n], f) => {
      text(slot(f * 3 + 1.5), 424, label);
      bits(reg, n).forEach((id, i) => place(fields, id, f * 3 + i, f ? 'cream' : 'rust'));
    });
    text(slot(12), 424, 'SWITCH REGISTER');
    bits('sr', 12).forEach((id, i) => place(sr, id, 6 + i, Math.floor(i / 3) % 2 ? 'cream' : 'rust'));
    for (let i = 0; i < 6; i++) stripe(slot(i * 3), 432, 3 * PITCH, i % 2 ? 'cream' : 'rust');
    KEYCAPS.forEach(([id, label], i) => {
      const words = label.split(' ');
      words.forEach((s, k) => text(slot(18.5 + i), 424 - (words.length - 1 - k) * 11, s, 'label small'));
      stripe(slot(18 + i), 432, PITCH, keyColour(id));
      place(keys, id, 18 + i, keyColour(id));
    });
    if (!compact) {
      lock(art, 74, 512, 'POWER');
      lock(art, 160, 512, 'PANEL LOCK');
    }
  } else {
    const X = 14, slot = n => X + n * PITCH;
    recess(6, 6, w - 12, 556);
    header(art, 14, 14, w - 28, 26);
    let b = band(X, 58, 12 * PITCH, 50);
    row(slot(0), 62, 'DATA FIELD', range(3, i => at(7, i)), b);
    row(slot(3), 62, 'INST FIELD', range(3, i => at(7, 3 + i)), b);
    row(slot(6), 62, 'LINK', [at(7, 6)], b);
    row(slot(7), 62, 'STEP COUNTER', range(5, i => at(6, 5 + i)), b);
    REGISTERS.forEach((label, r) => {
      const y = 114 + r * 52;
      row(slot(0), y, label, range(12, i => at(r, i)), band(X, y - 4, 12 * PITCH, 50));
    });
    el('rect', { x: X, y: 374, width: 432, height: 176, class: 'frame' }, art);
    b = band(X + 1, 368, 430, 186);
    column(X + 22, 392, 28, INSTRUCTIONS.slice(0, 4), at(5, 0), b);
    column(X + 96, 392, 28, INSTRUCTIONS.slice(4), at(5, 4), b);
    column(X + 172, 392, 28, STATES, i => i < 4 ? at(5, 8 + i) : at(6, i - 4), b);
    column(X + 340, 392, 28, STATUS, at(6, 2), b);

    const sr = group('Switch register'), fields = group('Field switches'), keys = group('Keys');
    const bar = (y, bh) => recess(6, y, w - 12, bh);
    bar(570, 104); bar(680, 96); bar(782, 96);
    text(slot(6), 584, 'SWITCH REGISTER');
    bits('sr', 12).forEach((id, i) => rocker(sr, id, slot(i) + .5, 596, PITCH - 1, 74, Math.floor(i / 3) % 2 ? 'cream' : 'rust'));
    for (let i = 0; i < 4; i++) stripe(slot(i * 3), 589, 3 * PITCH, i % 2 ? 'cream' : 'rust');
    KEYCAPS.slice(0, 6).forEach(([id, label], i) => {
      text(X + 72 * (i + .5), 695, label);
      rocker(keys, id, X + 72 * i + 1, 701, 70, 70, keyColour(id));
    });
    FIELDS.forEach(([reg, label, n], f) => {
      text(slot(f * 3 + 1.5), 797, label);
      bits(reg, n).forEach((id, i) => rocker(fields, id, slot(f * 3 + i) + .5, 803, PITCH - 1, 70, f ? 'cream' : 'rust'));
    });
    KEYCAPS.slice(6).forEach(([id, label], i) => {
      text(X + 288 + 72 * (i + .5), 797, label);
      rocker(keys, id, X + 289 + 72 * i, 803, 70, 70, keyColour(id));
    });
  }
  return { svg, w, h, lamps, bands, rockers };
}

/** Coloured bar with the name of the machine in drawn letters (no font has to be loaded). */
function header(p, x, y, w, h) {
  el('rect', { x, y, width: w, height: h, class: 'bar' }, p);
  el('rect', { x, y: y + h, width: w, height: 3, class: 'cream' }, p);
  el('rect', { x, y: y + h + 3, width: w, height: 6, class: 'ochre' }, p);
  const letters = [
    [0, 'M0 20V0H16Q20 0 20 4V7Q20 11 16 11H0M10 11L20 20'],     // R
    [28, 'M0 6V16Q0 20 4 20H12Q16 20 16 16V6'],                 // u
    [51, 'M16 6H4Q0 6 0 9.5T4 13H12Q16 13 16 16.5T12 20H0'],    // s
    [73, 'M4 0V16Q4 20 8 20H13M0 6H13'],                        // t
    [92, 'M0 6V16Q0 20 4 20H12Q16 20 16 16M16 6V22Q16 26 12 26H3'], // y
    [115, 'M0 22L9 -2'],
    [131, 'M4 0H16Q20 0 20 4V6Q20 10 16 10H4Q0 10 0 6V4Q0 0 4 0ZM4 10H16Q20 10 20 14V16Q20 20 16 20H4Q0 20 0 16V14Q0 10 4 10Z'],
  ];
  const k = h / 34;
  const g = el('g', { class: 'lettering', transform: `translate(${x + 16 * k} ${y + 5 * k}) scale(${k})` }, p);
  for (const [dx, d] of letters) el('path', { d, transform: `translate(${dx} 0)` }, g);
  el('text', { x: x + w - 16 * k, y: y + h / 2 + 5, class: 'subtitle' }, p, 'a PDP-8 in Rust');
}

/** Crib of the instruction codes on the left of the glass. */
function crib(p, x, y, w, h) {
  el('rect', { x, y, width: w, height: h, class: 'frame' }, p);
  const cols = [
    [10, [['Memory'], ['0000', 'AND'], ['1000', 'TAD'], ['2000', 'ISZ'], ['3000', 'DCA'], ['4000', 'JMS'], ['5000', 'JMP'],
      [], ['0400', 'indirect'], ['0200', 'this page'],
      [], ['Interrupt'], ['6001', 'ION'], ['6002', 'IOF'],
      [], ['Terminal'], ['6031', 'KSF'], ['6036', 'KRB'], ['6041', 'TSF'], ['6046', 'TLS']]],
    [100, [['Operate'], ['7200', 'CLA'], ['7100', 'CLL'], ['7040', 'CMA'], ['7020', 'CML'], ['7001', 'IAC'],
      ['7010', 'RAR'], ['7012', 'RTR'], ['7004', 'RAL'], ['7006', 'RTL'],
      [], ['7500', 'SMA'], ['7440', 'SZA'], ['7420', 'SNL'], ['7410', 'SKP'], ['7404', 'OSR'], ['7402', 'HLT'],
      [], ['7421', 'MQL'], ['7501', 'MQA']]],
  ];
  for (const [dx, lines] of cols) lines.forEach(([a, b], i) => {
    const ly = y + 18 + i * 15.7;
    if (b) {
      el('text', { x: x + dx, y: ly, class: 'crib' }, p, a);
      el('text', { x: x + dx + 32, y: ly, class: 'crib' }, p, b);
    } else if (a) el('text', { x: x + dx, y: ly, class: 'crib head' }, p, a);
  });
}

/** Key lock beside the switches; a picture only. */
function lock(p, x, y, label) {
  el('circle', { cx: x, cy: y, r: 17, class: 'lock' }, p);
  el('circle', { cx: x, cy: y, r: 11, class: 'lock-core' }, p);
  el('path', { d: `M${x} ${y - 7}V${y + 7}`, class: 'lock-slot' }, p);
  el('text', { x, y: y + 36, class: 'label' }, p, label);
}
