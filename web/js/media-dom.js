/** el('button.big', { type: 'button', onclick }, 'Text', child) */
export function el(spec, props = {}, ...children) {
  const [tag, ...classes] = spec.split('.');
  const e = document.createElement(tag || 'div');
  if (classes.length) e.className = classes.join(' ');
  for (const [k, v] of Object.entries(props)) {
    if (k in e && !k.includes('-')) e[k] = v;
    else if (v !== null && v !== undefined) e.setAttribute(k, v);
  }
  e.append(...children.filter(c => c !== null && c !== undefined));
  return e;
}

export const button = (text, onclick, cls = '') =>
  el('button.md-btn' + (cls && '.' + cls), { type: 'button', onclick }, text);

/** Write to the page only what differs. */
export function setText(e, s) { if (e._text !== s) { e._text = s; e.textContent = s; } }
export function setClass(e, cls, on) {
  const k = '_is_' + cls;
  if (e[k] !== on) { e[k] = on; e.classList.toggle(cls, on); }
}

/** Ask a question; resolves to the `value` of the chosen answer, '' if dismissed. */
export function ask(text, answers) {
  return new Promise(resolve => {
    const d = el('dialog.md-dialog', {},
      el('p', {}, text),
      el('div.md-actions', {}, ...answers.map(([value, label, cls]) => button(label, () => d.close(value), cls))));
    d.addEventListener('close', () => { d.remove(); resolve(d.returnValue); });
    document.body.append(d);
    d.showModal();
  });
}

export const calm = matchMedia('(prefers-reduced-motion: reduce)');

/** Lamps stay lit long enough to be seen, as a filament would. */
export class Lamp {
  constructor(label) {
    this.el = el('span.md-lamp', {}, el('i'), label);
    this.until = 0;
  }
  set(on, now) {
    if (on) this.until = now + 90;
    setClass(this.el, 'is-on', on || now < this.until);
  }
}
