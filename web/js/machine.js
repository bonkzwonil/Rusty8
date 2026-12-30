// The PDP-8 as a JavaScript object. Wraps the C ABI of rusty8.wasm and owns the run loop.
//
// Events (EventTarget, data in event.detail):
//   frame   { lamps: Float32Array(96), regs, dt }   once per animation frame
//   output  { line, bytes: Uint8Array }             characters printed
//   media   { kind, unit }                          something was mounted or unmounted
//   run     { running }                             RUN changed

export const KIND = { reader: 0, punch: 1, dectape: 2, rk05: 3, rx01: 4, rf08: 5 };
export const KEY = { start: 0, loadAdd: 1, dep: 2, exam: 3, cont: 4, stop: 5, singInst: 6, singStep: 7 };
export const LINES = 5;

const REGS = ['running', 'pc', 'ac', 'link', 'mq', 'sc', 'ir', 'ma', 'mb', 'df', 'if', 'ion', 'seconds', 'icountLo', 'icountHi', 'eae'];

export class Machine extends EventTarget {
  static async create(url = 'rusty8.wasm', { modelE = true } = {}) {
    const r = await fetch(url);
    if (!r.ok) throw new Error(`${url}: ${r.status}`);
    const { instance } = await WebAssembly.instantiate(await r.arrayBuffer(), {});
    return new Machine(instance.exports, modelE);
  }

  constructor(x, modelE) {
    super();
    this.x = x;
    this.h = x.rusty8_new(modelE ? 1 : 0);
    this.modelE = modelE;
    /** Emulated time per real time; Infinity = as fast as possible */
    this.speed = 1;
    this.sr = 0; this.dfSwitches = 0; this.ifSwitches = 0;
    this._last = 0; this._wasRunning = false; this._loop = null;
  }

  // ---- memory helpers; views must be made anew after every call that may allocate
  _put(bytes) {
    const p = this.x.rusty8_alloc(bytes.length);
    new Uint8Array(this.x.memory.buffer, p, bytes.length).set(bytes);
    return p;
  }
  _out(len) {
    return new Uint8Array(this.x.memory.buffer, this.x.rusty8_out(this.h), len).slice();
  }

  // ---- run loop
  start() { this._loop ??= requestAnimationFrame(t => this._frame(t)); }

  _frame(t) {
    const dt = Math.min(50, Math.max(0, t - (this._last || t)));  // a hidden tab does not catch up
    this._last = t;
    this.advance(dt);
    this._loop = requestAnimationFrame(t => this._frame(t));
  }

  /** Emulate `dt` ms of real time and send the events. Tests can call it directly. */
  advance(dt) {
    if (this.speed === Infinity) {
      const end = performance.now() + 10;
      do this.x.rusty8_run(this.h, 5000, 0); while (performance.now() < end && this.regs().running);
      this.x.rusty8_run(this.h, 300, 1);
    } else {
      this.x.rusty8_run(this.h, dt * 1000 * this.speed, this.speed <= 4 ? 1 : 0);
      if (this.speed > 4) this.x.rusty8_run(this.h, 300, 1);
    }
    for (let line = 0; line < LINES; line++) {
      const n = this.x.rusty8_take_output(this.h, line);
      if (n) this._emit('output', { line, bytes: this._out(n) });
    }
    const regs = this.regs();
    const lamps = new Float32Array(this.x.memory.buffer, this.x.rusty8_lamps(this.h), 96).slice();
    if (regs.running !== this._wasRunning) {
      this._wasRunning = regs.running;
      this._emit('run', { running: regs.running });
    }
    this._emit('frame', { lamps, regs, dt });
  }

  _emit(name, detail) { this.dispatchEvent(new CustomEvent(name, { detail })); }

  // ---- processor and panel
  regs() {
    const v = new Uint32Array(this.x.memory.buffer, this.x.rusty8_regs(this.h), 16);
    const r = Object.fromEntries(REGS.map((k, i) => [k, v[i]]));
    r.running = !!r.running;
    r.icount = r.icountHi * 2 ** 32 + r.icountLo;
    return r;
  }
  setSwitches({ sr = this.sr, df = this.dfSwitches, if: ifl = this.ifSwitches }) {
    this.sr = sr; this.dfSwitches = df; this.ifSwitches = ifl;
    this.x.rusty8_switches(this.h, sr, df, ifl);
  }
  /** 8/E or 8/I; may change at any time, everything else stays. */
  setModel(modelE) { this.modelE = modelE; this.x.rusty8_model(this.h, modelE ? 1 : 0); }
  key(k) { this.x.rusty8_key(this.h, k); }
  reset(start = 0o200) { this.x.rusty8_reset(this.h, start); }
  peek(a) { return this.x.rusty8_peek(this.h, a); }
  poke(a, v) { this.x.rusty8_poke(this.h, a, v); }

  // ---- terminals
  type(line, bytes) { if (bytes.length) this.x.rusty8_type(this.h, line, this._put(bytes), bytes.length); }
  charTime(line, microseconds) { this.x.rusty8_char_time(this.h, line, microseconds); }

  // ---- media; `bytes` empty = blank medium
  attach(kind, unit, bytes, writeLock = false) {
    if (this.x.rusty8_attach(this.h, kind, unit, this._put(bytes), bytes.length, writeLock ? 1 : 0)) {
      throw new Error('This image does not fit the drive');
    }
    this._emit('media', { kind, unit });
  }
  detach(kind, unit) { this.x.rusty8_detach(this.h, kind, unit); this._emit('media', { kind, unit }); }
  image(kind, unit) {
    const n = this.x.rusty8_image(this.h, kind, unit);
    return n < 0 ? null : this._out(n);
  }
  status(kind, unit) {
    const v = new Int32Array(this.x.memory.buffer, this.x.rusty8_status(this.h, kind, unit), 7);
    return { loaded: !!v[0], writeLocked: !!v[1], dirty: !!v[2], active: !!v[3], motion: v[4], pos: v[5], len: v[6] };
  }
  boot(kind, unit) { if (this.x.rusty8_boot(this.h, kind, unit)) throw new Error('This device cannot boot'); }
  loadBin(bytes) {
    const start = this.x.rusty8_load_bin(this.h, this._put(bytes), bytes.length);
    if (start < 0) throw new Error('Not a BIN or RIM tape');
    return start;
  }
}
