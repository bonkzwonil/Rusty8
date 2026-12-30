// From browser keys and text to the characters a terminal sends.
//
// opts: { upper: letters become upper case, mark: bit 8 always set,
//         arrows: null | 'vt52' | 'ansi' | 'app' (what the cursor keys send) }

const ESC = 0o33, CR = 0o15, LF = 0o12, TAB = 0o11, RUBOUT = 0o177;
export const CODE = { esc: ESC, cr: CR, lf: LF, tab: TAB, rubout: RUBOUT, altMode: 0o175 };

const REPLACE = {
  '\u2018': "'", '\u2019': "'", '\u201c': '"', '\u201d': '"', '\u2013': '-', '\u2014': '-', '\u2212': '-',
  '\u2026': '...', '\u00a0': ' ', '\u2190': '_', '\u2191': '^',
};

/** Raw character codes to the bytes on the line. */
export function encode(codes, opts) {
  return Uint8Array.from(codes, c => (c & 0o177) | (opts.mark ? 0o200 : 0));
}

/** Typed or pasted text to 7-bit codes. Characters a terminal does not have are dropped. */
export function textToCodes(text, opts) {
  const codes = [];
  for (const ch of text.replace(/\r\n?|\n/g, '\r')) {
    for (const c of REPLACE[ch] ?? ch) {
      const up = opts.upper && c >= 'a' && c <= 'z' ? c.toUpperCase() : c;
      const n = up.codePointAt(0);
      if (n < 0o200) codes.push(n);
    }
  }
  return codes;
}

/** Ctrl with a printable key, or null. */
export function ctrlCode(key) {
  if (key.length !== 1) return null;
  if (key === ' ' || key === '2') return 0;
  if (key === '?') return RUBOUT;
  if (key === '6') return 0o36;
  if (key === '-' || key === '/') return 0o37;
  const n = key.toUpperCase().charCodeAt(0);
  return n >= 0o100 && n <= 0o137 ? n & 0o37 : null;
}

const ARROW = { ArrowUp: 'A', ArrowDown: 'B', ArrowRight: 'C', ArrowLeft: 'D' };
const PLAIN = { Enter: CR, Backspace: RUBOUT, Delete: RUBOUT, Escape: ESC, Tab: TAB };

/**
 * A keydown event to codes, or null if the browser should handle the key
 * (printable characters arrive as text input, which also works on phones).
 */
export function keyToCodes(e, opts) {
  if (e.isComposing || e.metaKey) return null;
  // AltGr shows up as Ctrl+Alt on some systems and makes ordinary characters
  if (e.altKey) return null;
  if (e.ctrlKey) {
    if (e.key === 'Enter') return [LF];
    if (e.shiftKey && /^[cvi]$/i.test(e.key)) return null; // copy, paste, developer tools
    if (/^v$/i.test(e.key)) return null; // paste
    const c = ctrlCode(e.key);
    return c === null ? null : [c];
  }
  if (e.key === 'Tab' && e.shiftKey) return null; // the way out for keyboard users
  if (e.key in PLAIN) return [PLAIN[e.key]];
  if (e.key in ARROW && opts.arrows) {
    const prefix = { vt52: '', ansi: '[', app: 'O' }[opts.arrows];
    return [ESC, ...(prefix + ARROW[e.key])].map(c => typeof c === 'string' ? c.charCodeAt(0) : c);
  }
  return null;
}

/**
 * Phone keyboards rewrite the text field instead of sending keys. Compare the field before
 * and after: what vanished becomes rubouts, what is new becomes text.
 */
export function diffInput(before, after) {
  let n = 0;
  while (n < before.length && n < after.length && before[n] === after[n]) n++;
  return { rubouts: before.length - n, text: after.slice(n) };
}
