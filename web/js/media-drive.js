// One drive: what is mounted, whether it was changed, and everything a person can do with it.
import { KIND } from './machine.js';
import { ask } from './media-dom.js';
import { store } from './media-store.js';

export const TYPES = {
  [KIND.reader]: { label: () => 'Paper tape reader', medium: 'paper tape', ext: 'pt' },
  [KIND.punch]: { label: () => 'Paper tape punch', medium: 'paper tape', ext: 'pt' },
  [KIND.dectape]: { label: u => `DECtape ${u}`, medium: 'DECtape', ext: 'tu56', boots: u => u === 0 },
  [KIND.rk05]: { label: u => `RK05 disk ${u}`, medium: 'RK05 cartridge', ext: 'rk05', boots: () => true },
  [KIND.rx01]: { label: u => `RX01 floppy ${u}`, medium: 'RX01 floppy', ext: 'rx01', boots: () => true },
  [KIND.rf08]: { label: () => 'RF08 disk', medium: 'RF08 disk', ext: 'rf08', boots: () => true },
};

export function same(a, b) {
  if (!a || !b || a.length !== b.length) return false;
  for (let i = 0; i < a.length; i++) if (a[i] !== b[i]) return false;
  return true;
}

export class Drive {
  /** `onchange` is called after every operation. */
  constructor(machine, kind, unit, onchange) {
    Object.assign(this, { machine, kind, unit, onchange });
    this.type = TYPES[kind];
    this.own = false;
    this.saves = 0;
    this._forget();
    machine.addEventListener('media', e => {
      if (e.detail.kind === kind && e.detail.unit === unit && !this.own) this._foreign();
    });
  }

  get key() { return `${this.kind}:${this.unit}`; }
  get label() { return this.type.label(this.unit); }
  get status() { return this.machine.status(this.kind, this.unit); }
  get boots() { return !!this.type.boots?.(this.unit); }
  isChanged(s = this.status) { return s.loaded && (this.sticky || s.dirty); }

  /** What to call the medium, also if something else than this page part mounted it. */
  title() { return this.name || `Mounted ${this.type.medium}`; }
  /** Changes when the display and the buttons have to be made anew. */
  signature(s) { return `${s.loaded}${s.writeLocked}${this.isChanged(s)}${this.name}`; }

  _forget() {
    this.name = '';
    this.message = '';
    this.original = null;    // as first mounted, for "Discard changes"
    this.sticky = false;     // changed before the last attach
    this.saved = null;       // contents of the record in the store
    this.savedAt = 0;
    this.downloaded = null;
  }

  /** Mounted or unmounted by somebody else. */
  async _foreign() {
    this._forget();
    if (this.status.loaded) this.original = await this.machine.image(this.kind, this.unit);
    this.onchange(this);
  }

  /** The `media` event of our own actions is no news. */
  async _mine(action) {
    this.own = true;
    try { await action(); } finally { this.own = false; }
  }
  _attach(bytes, writeLock) { return this._mine(() => this.machine.attach(this.kind, this.unit, bytes, writeLock)); }
  _detach() { return this._mine(() => this.machine.detach(this.kind, this.unit)); }
  /** Run an operation; its error becomes the drive's message. Resolves to true if it worked. */
  async attempt(action) {
    this.message = '';
    try {
      return await action() !== false;
    } catch (e) {
      this.message = e.message ?? String(e);
      return false;
    } finally { this.onchange(this); }
  }

  async mount(name, bytes, writeLock = false) {
    try { await this._attach(bytes, writeLock); } catch (e) {
      throw new Error(`${name || 'The blank medium'} was not mounted. ${e.message ?? e}.`.replace(/\.\.$/, '.'));
    }
    await this.unsave();
    this._forget();
    this.name = name || `Blank ${this.type.medium}`;
    this.original = bytes;
  }

  /** Put back what the store kept. */
  async restore(r) {
    await this._attach(r.bytes, r.writeLock);
    this._forget();
    Object.assign(this, { name: r.name, original: r.original, saved: r.bytes, savedAt: r.savedAt, sticky: true });
    this.onchange(this);
  }

  async mountFile(file) {
    if (!await this.mayLose()) return false;
    await this.mount(file.name, new Uint8Array(await file.arrayBuffer()));
  }
  async mountBlank() {
    if (!await this.mayLose()) return false;
    await this.mount('', new Uint8Array());
  }

  async unmount() {
    if (!await this.mayLose()) return false;
    await this._detach();
    await this.unsave();
    this._forget();
  }

  /** Changes that were not downloaded would be lost: ask first. */
  async mayLose() {
    if (!this.isChanged()) return true;
    const now = await this.machine.image(this.kind, this.unit);
    if (same(now, this.downloaded) || same(now, this.original)) return true;
    const answer = await ask(
      `${this.title()} in ${this.label} was changed. The changes are lost when it is taken out.`,
      [['keep', 'Keep it mounted', 'is-main'], ['download', 'Download, then take out'], ['lose', 'Lose the changes']]);
    if (answer === 'download') await this.download();
    return answer === 'download' || answer === 'lose';
  }

  /** Working now. With the processor halted, time and with it every drive stands still. */
  isBusy(s = this.status) { return (s.active || s.motion !== 0) && this.machine.regs().running; }

  still() {
    const s = this.status;
    if (this.isBusy(s)) throw new Error('The drive is busy. Try again when it has stopped.');
    return s;
  }

  async setLock(on) {
    const s = this.still(), sticky = this.isChanged(s);
    await this._attach(await this.machine.image(this.kind, this.unit), on);
    this.sticky = sticky;
    this.saved = null; // the record has the lock, too
  }

  async download() {
    const bytes = await this.machine.image(this.kind, this.unit);
    if (!bytes) throw new Error('Nothing is mounted.');
    const base = this.title().split('/').pop().replace(/\s+/g, '-');
    const a = document.createElement('a');
    a.href = URL.createObjectURL(new Blob([bytes], { type: 'application/octet-stream' }));
    a.download = /\.\w+$/.test(base) ? base : `${base.toLowerCase()}.${this.type.ext}`;
    a.click();
    setTimeout(() => URL.revokeObjectURL(a.href), 60000);
    this.downloaded = bytes;
  }

  async boot() { await this.machine.boot(this.kind, this.unit); }

  /** Back to the contents as they were mounted. */
  async discard() {
    if (!this.original) throw new Error('The original contents are not known.');
    const { name, original } = this, lock = this.status.writeLocked;
    await this.mount(name, original, lock);
  }

  // ---- keeping changes over a reload
  async save(force = false) {
    const s = this.status;
    if (!this.isChanged(s)) return;
    // Let the program finish what it is writing, but do not wait for ever
    if (!force && this.isBusy(s) && Date.now() - this.savedAt < 15000) return;
    const turn = this.saves;
    const bytes = await this.machine.image(this.kind, this.unit);
    if (!bytes || same(bytes, this.saved)) return;
    const { key, kind, unit, name, original } = this, savedAt = Date.now();
    await store.put({ key, kind, unit, name, writeLock: s.writeLocked, bytes, original, savedAt });
    if (turn !== this.saves) return store.remove(key); // unmounted meanwhile
    this.saved = bytes;
    this.savedAt = savedAt;
    this.onchange(this);
  }
  async unsave() {
    this.saves++;
    await store.remove(this.key).catch(() => {});
    this.saved = null;
  }

  /** Swap the media of two drives of the same kind. */
  async swap(other) {
    this.still(); other.still();
    const take = async d => {
      const s = d.status;
      const { name, original, downloaded } = d;
      return s.loaded && {
        bytes: await d.machine.image(d.kind, d.unit), lock: s.writeLocked,
        state: { name, original, downloaded, sticky: d.isChanged(s) },
      };
    };
    const a = await take(this), b = await take(other);
    for (const [d, m] of [[this, a], [other, b]]) {
      await d.unsave();
      if (m) await d._detach();
    }
    for (const [d, m] of [[this, b], [other, a]]) {
      if (m) await d._attach(m.bytes, m.lock);
      d._forget();
      if (m) Object.assign(d, m.state);
      d.onchange(d);
    }
  }
}
