// Buttons, messages and drag and drop, the same for every kind of drive.
import { el, button, setText } from './media-dom.js';

const picker = el('input', { type: 'file', hidden: true });

function pickFile() {
  return new Promise(resolve => {
    picker.value = '';
    picker.onchange = () => resolve(picker.files[0]);
    picker.oncancel = () => resolve(null);
    picker.click();
  });
}

/** Files dropped on `target` are mounted in the drive that `drive()` returns. */
export function acceptDrops(target, drive) {
  let depth = 0;
  const mark = on => target.classList.toggle('is-drop', on);
  target.addEventListener('dragenter', () => { depth++; mark(true); });
  target.addEventListener('dragleave', () => { if (--depth <= 0) { depth = 0; mark(false); } });
  target.addEventListener('dragover', e => { e.preventDefault(); e.dataTransfer.dropEffect = 'copy'; });
  target.addEventListener('drop', e => {
    e.preventDefault();
    depth = 0; mark(false);
    const file = e.dataTransfer.files[0], d = drive();
    if (file) d.attempt(() => d.mountFile(file));
  });
}

/**
 * The row of buttons and the message of a drive. `extra(drive)` gives more buttons for a
 * mounted medium, `empty` false leaves out "Blank" (nobody needs an empty reader tape).
 */
export class Controls {
  constructor({ blank = 'New blank', extra = () => [] } = {}) {
    this.blank = blank; this.extra = extra;
    this.buttons = el('div.md-buttons');
    this.note = el('p.md-note', { role: 'status' });
    this.el = el('div.md-controls', {}, this.buttons, this.note);
  }

  update(d) {
    const s = d.status, changed = d.isChanged(s);
    const state = [d.key, s.loaded, changed, !!d.original].join();
    if (state !== this.state) {
      this.state = state;
      const focus = this.buttons.contains(document.activeElement) && document.activeElement.textContent;
      const act = (label, fn, cls) => {
        const b = button(label, () => d.attempt(fn), cls);
        b.setAttribute('aria-label', `${label}: ${d.label}`);
        return b;
      };
      this.buttons.replaceChildren(...(s.loaded ? [
        d.boots ? act('Boot', () => d.boot(), 'is-main') : null,
        ...this.extra(d, act),
        act('Download', () => d.download()),
        changed && d.original ? act('Discard changes', () => d.discard()) : null,
        act('Unmount', () => d.unmount()),
      ] : [
        act('Mount a file', async () => { const f = await pickFile(); return f ? d.mountFile(f) : false; }),
        this.blank ? act(this.blank, () => d.mountBlank()) : null,
      ]).filter(Boolean));
      if (focus) ([...this.buttons.children].find(b => b.textContent === focus) ?? this.buttons.firstChild)?.focus();
    }
    setText(this.note, d.message);
  }
}
