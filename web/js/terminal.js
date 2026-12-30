// The terminals: a Teletype on paper and a glass screen, for the console and four KL8-E lines.
// Both looks get every character, so switching between them loses nothing.
import { Paper } from './terminal-paper.js';
import { Vt } from './terminal-vt.js';
import { PaperView, GlassView } from './terminal-views.js';
import { CODE, encode, textToCodes, keyToCodes, ctrlCode, diffInput } from './terminal-input.js';
import { ringBell, unlockBell } from './terminal-bell.js';
import { LINES } from './machine.js';

// Microseconds per character: 11 bits at 110 baud, 10 above
const SPEEDS = { 110: 100000, 300: 33333, 1200: 8333, 9600: 1042 };
const STORE = 'rusty8.terminal';
const DEFAULTS = { look: 'teletype', upper: true, mark: true, sound: true, baud: Array(LINES).fill(9600) };

function loadSettings() {
  try {
    const s = { ...DEFAULTS, ...JSON.parse(localStorage.getItem(STORE)) };
    s.baud = DEFAULTS.baud.map((b, i) => s.baud?.[i] in SPEEDS ? s.baud[i] : b);
    if (s.look !== 'glass') s.look = 'teletype';
    return s;
  } catch { return structuredClone(DEFAULTS); }
}

const name = line => line ? `Line ${line}` : 'Console';
const HINT = { on: matchMedia('(pointer: coarse)').matches ? 'Keys go to the PDP-8.' : 'Keys go to the PDP-8. Shift+Tab leaves.', off: 'Click the terminal to type.' };
// Phones rewrite the field; with something in it they also report Backspace
const FILL = '\u00a0\u00a0';

export function mountTerminal(root, machine) {
  const set = loadSettings();
  const save = () => { try { localStorage.setItem(STORE, JSON.stringify(set)); } catch { /* private window */ } };

  root.classList.add('terminal');
  root.innerHTML = `
    <div class="term-bar">
      <div class="term-tabs" role="tablist" aria-label="Lines"></div>
      <div class="term-look" role="group" aria-label="Kind of terminal">
        <button type="button" data-look="teletype" title="Teletype ASR-33">Teletype</button>
        <button type="button" data-look="glass" title="VT52, understands VT100 sequences too">Screen</button>
      </div>
    </div>
    <div class="term-body" id="term-body" role="tabpanel">
      <textarea class="term-input" aria-label="Terminal keyboard" autocapitalize="off" autocomplete="off"
        autocorrect="off" spellcheck="false" enterkeyhint="enter" rows="1"></textarea>
    </div>
    <div class="term-keys" role="group" aria-label="Terminal keys">
      <button type="button" data-ctrl aria-pressed="false" title="The next key is sent with Ctrl">Ctrl</button>
      <button type="button" data-code="3" title="Ctrl+C, back to the OS/8 monitor">Ctrl+C</button>
      <button type="button" data-code="${CODE.esc}" title="Esc key">Esc</button>
      <button type="button" data-code="${CODE.altMode}" title="Code 175, the ALT MODE key of the Teletype">Alt mode</button>
      <button type="button" data-code="${CODE.rubout}" title="Backspace key">Rubout</button>
      <button type="button" data-code="${CODE.lf}" title="Ctrl+Enter">Line feed</button>
      <span class="term-hint" aria-live="polite">${HINT.off}</span>
    </div>
    <div class="term-options">
      <label>Speed <select data-baud>
        <option value="110">110 baud, 10 characters/s</option>
        <option value="300">300 baud</option>
        <option value="1200">1200 baud</option>
        <option value="9600">9600 baud</option>
      </select></label>
      <label title="Software of the time expects capitals"><input type="checkbox" data-opt="upper"> Type in upper case</label>
      <label title="Sends every character with bit 8 set, as OS/8 and FOCAL expect"><input type="checkbox" data-opt="mark"> Mark parity</label>
      <label><input type="checkbox" data-opt="sound"> Bell</label>
      <button type="button" data-clear></button>
    </div>`;
  const $ = s => root.querySelector(s);
  const body = $('.term-body'), input = $('.term-input'), hint = $('.term-hint');
  const ctrl = $('[data-ctrl]'), baud = $('[data-baud]'), clear = $('[data-clear]');

  const lines = Array.from({ length: LINES }, (_, n) => {
    const l = { n, used: n === 0, unseen: false, bells: 0, views: {} };
    l.paper = new Paper();
    l.vt = new Vt(s => machine.type(n, encode([...s].map(c => c.charCodeAt(0)), set)));
    l.tab = document.createElement('button');
    Object.assign(l.tab, { type: 'button', textContent: name(n), id: `term-tab-${n}` });
    l.tab.setAttribute('role', 'tab');
    l.tab.setAttribute('aria-controls', 'term-body');
    l.tab.addEventListener('click', () => { select(n); focus(); });
    $('.term-tabs').append(l.tab);
    machine.charTime(n, SPEEDS[set.baud[n]]);
    return l;
  });
  let line = lines[0], view = null;

  // ---- what is shown
  function show() {
    view?.el.remove();
    view = line.views[set.look] ??= set.look === 'glass' ? new GlassView(line.vt) : new PaperView(line.paper);
    body.prepend(view.el);
    line.unseen = false;
    view.render();
    view.resized();
    root.dataset.look = set.look;
    body.setAttribute('aria-labelledby', line.tab.id);
    for (const l of lines) markTab(l);
    for (const b of root.querySelectorAll('[data-look]')) b.setAttribute('aria-pressed', b.dataset.look === set.look);
    baud.value = set.baud[line.n];
    clear.textContent = set.look === 'glass' ? 'Clear the screen' : 'Tear off the paper';
  }
  function markTab(l) {
    l.tab.setAttribute('aria-selected', l === line);
    l.tab.tabIndex = l === line ? 0 : -1;
    l.tab.classList.toggle('is-idle', !l.used);
    l.tab.classList.toggle('is-unseen', l.unseen);
    l.tab.title = l.unseen ? 'New output' : l.used ? '' : 'No traffic yet';
  }
  function select(n) { line = lines[n]; show(); }

  machine.addEventListener('output', e => {
    const l = lines[e.detail.line];
    for (const b of e.detail.bytes) { l.paper.write(b); l.vt.write(b); }
    if (!l.used || (l !== line && !l.unseen)) {
      l.used = true;
      l.unseen = l !== line;
      markTab(l);
    }
    if (l.paper.bell !== l.bells) {
      l.bells = l.paper.bell;
      if (l === line) {
        if (set.sound) ringBell(set.look);
        body.classList.remove('is-ringing');
        void body.offsetWidth; // start the animation again
        body.classList.add('is-ringing');
      }
    }
  });
  machine.addEventListener('frame', () => view.render());

  // ---- keyboard
  const options = () => ({ upper: set.upper, mark: set.mark, arrows: set.look === 'glass' ? line.vt.arrows : null });
  function send(codes) {
    if (!codes.length) return;
    machine.type(line.n, encode(codes, set));
    if (view.follow === false) { view.follow = true; view.toEnd(); }
  }
  function latch(on) { ctrl.setAttribute('aria-pressed', on); }
  function sendText(text) {
    if (text && ctrl.getAttribute('aria-pressed') === 'true') {
      latch(false);
      const c = ctrlCode(text[0]);
      if (c !== null) { send([c]); text = text.slice(1); }
    }
    send(textToCodes(text, set));
  }
  function focus() { input.focus({ preventScroll: true }); }

  let before = FILL;
  function refill() { input.value = before = FILL; input.setSelectionRange(FILL.length, FILL.length); }
  refill();

  input.addEventListener('keydown', e => {
    unlockBell();
    const selection = String(getSelection());
    if (e.ctrlKey && !e.shiftKey && e.key.toLowerCase() === 'c' && selection) {
      return navigator.clipboard?.writeText(selection).then(() => getSelection().empty());
    }
    const codes = keyToCodes(e, options());
    if (codes) { e.preventDefault(); send(codes); }
  });
  input.addEventListener('input', e => {
    const { rubouts, text } = diffInput(before, input.value);
    send(Array(rubouts).fill(CODE.rubout));
    sendText(text);
    before = input.value;
    if (!e.isComposing) refill();
  });
  input.addEventListener('compositionend', () => setTimeout(refill));
  input.addEventListener('paste', e => {
    e.preventDefault();
    // The line takes it at its own speed, one character when the program has read the last
    send(textToCodes(e.clipboardData.getData('text/plain'), set));
  });
  input.addEventListener('focus', () => { refill(); hint.textContent = HINT.on; });
  input.addEventListener('blur', () => { latch(false); hint.textContent = HINT.off; });

  body.addEventListener('click', () => { unlockBell(); if (getSelection().isCollapsed) focus(); });

  for (const b of root.querySelectorAll('.term-keys button')) {
    b.addEventListener('pointerdown', e => e.preventDefault()); // keep the focus and the phone's keyboard
    b.addEventListener('click', () => {
      unlockBell();
      if (b === ctrl) latch(ctrl.getAttribute('aria-pressed') !== 'true');
      else send([+b.dataset.code]);
      if (document.activeElement !== input) focus();
    });
  }

  // ---- settings
  $('.term-tabs').addEventListener('keydown', e => {
    const step = { ArrowRight: 1, ArrowLeft: -1 }[e.key];
    if (!step) return;
    e.preventDefault();
    select((line.n + step + LINES) % LINES);
    line.tab.focus();
  });
  for (const b of root.querySelectorAll('.term-look button')) {
    b.addEventListener('click', () => { set.look = b.dataset.look; save(); show(); });
  }
  for (const box of root.querySelectorAll('[data-opt]')) {
    box.checked = set[box.dataset.opt];
    box.addEventListener('change', () => { set[box.dataset.opt] = box.checked; save(); });
  }
  baud.addEventListener('change', () => {
    set.baud[line.n] = +baud.value;
    machine.charTime(line.n, SPEEDS[baud.value]);
    save();
  });
  clear.addEventListener('click', () => {
    if (set.look === 'glass') line.vt.reset(); else line.paper.clear();
    view.render();
  });
  new ResizeObserver(() => view.resized()).observe(body);
  // a phone's keyboard must not cover the line being typed
  window.visualViewport?.addEventListener('resize', () => {
    if (document.activeElement === input) input.scrollIntoView({ block: 'nearest' });
  });

  show();
}
