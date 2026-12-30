import test from 'node:test';
import assert from 'node:assert/strict';
import { Vt, COLS, BOLD, REVERSE } from '../js/terminal-vt.js';
import { Paper, PAPER_COLS } from '../js/terminal-paper.js';
import { encode, textToCodes, keyToCodes, ctrlCode, diffInput } from '../js/terminal-input.js';

const feed = (t, s) => { for (const c of s) t.write(c.charCodeAt(0) | 0o200); return t; };
const vt = s => feed(new Vt(), s);
const key = (key, mods = {}) => ({ key, ...mods });

test('VT52 cursor movement and erasing', () => {
  const t = vt('\x1bY#(ABC\x1bD\x1bDx');
  assert.equal(t.text(3), '        AxC');
  assert.deepEqual([t.x, t.y], [10, 3]);
  feed(t, '\x1bK'); assert.equal(t.text(3), '        Ax');
  feed(t, '\x1bH\x1bJ'); assert.equal(t.text(3), '');
  assert.deepEqual([t.x, t.y], [0, 0]);
  feed(t, 'top\x1bH\x1bI'); assert.equal(t.text(1), 'top');
  assert.equal(t.arrows, 'vt52');
});

test('VT52 row outside the screen keeps the row', () => {
  const t = vt('\n\n\x1bYz!');
  assert.deepEqual([t.x, t.y], [1, 2]);
});

test('identify and status requests', () => {
  const got = [];
  const t = new Vt(s => got.push(s));
  feed(t, '\x1bZ\x1b[6n\x1b[c');
  assert.deepEqual(got, ['\x1b/K', '\x1b[1;1R', '\x1b[?1;0c']);
});

test('ANSI positions, erase and attributes', () => {
  const t = vt('\x1b[2J\x1b[5;10Hhey\x1b[1;7mX\x1b[27mY\x1b[mZ');
  assert.equal(t.text(4), ' '.repeat(9) + 'heyXYZ');
  assert.deepEqual([...t.attrs[4].slice(12, 15)], [BOLD | REVERSE, BOLD, 0]);
  feed(t, '\x1b[5;11H\x1b[1K'); assert.equal(t.text(4), ' '.repeat(11) + 'yXYZ');
  feed(t, '\x1b[H\x1b[4B\x1b[2C!'); assert.equal(t.chars[4][2], '!');
  assert.equal(t.arrows, 'ansi');
  feed(t, '\x1b[?2l'); assert.equal(t.arrows, 'vt52');
});

test('scrolling and scroll region', () => {
  const t = vt(Array.from({ length: 25 }, (_, i) => `L${i}`).join('\r\n'));
  assert.equal(t.text(0), 'L1'); assert.equal(t.text(23), 'L24');
  feed(t, '\x1b[2;4r\x1b[4;1H\n');
  assert.deepEqual([0, 1, 2, 3, 4].map(y => t.text(y)), ['L1', 'L3', 'L4', '', 'L5']);
  feed(t, '\x1b[2;1H\x1bM');
  assert.deepEqual([0, 1, 2, 3, 4].map(y => t.text(y)), ['L1', '', 'L3', 'L4', 'L5']);
  feed(t, '\x1b[2;1H\x1b[M'); assert.equal(t.text(1), 'L3');
});

test('wrap waits for the next character', () => {
  const t = vt('x'.repeat(COLS));
  assert.deepEqual([t.x, t.y], [COLS - 1, 0]);
  feed(t, '\r\nnext'); assert.equal(t.text(1), 'next');
  const u = vt('x'.repeat(COLS) + 'y'); assert.equal(u.text(1), 'y');
  const v = vt('\x1b[?7l' + 'x'.repeat(COLS) + 'y'); assert.equal(v.text(1), ''); assert.equal(v.text(0).at(-1), 'y');
});

test('tabs, graphics, control characters inside a sequence', () => {
  assert.equal(vt('a\tb').text(0), 'a       b');
  assert.equal(vt('\x1b(0qx\x1b(Bq').text(0), '\u2500\u2502q');
  assert.equal(vt('\x1b[1\r0Cx').x, 11);
  assert.equal(vt('\0\x7fA').text(0), 'A');
  assert.equal(vt('\x07').bell, 1);
});

test('Teletype strikes over the line after CR', () => {
  const p = feed(new Paper(), 'HELLO\r__\r  /\n');
  assert.deepEqual(p.row(0), ['HELLO', '__/']);
  assert.equal(p.col, 3);                       // LF does not return the carriage
  feed(p, 'abc'); assert.deepEqual(p.row(1), ['   ABC']);
  assert.equal(p.bell, 0); feed(p, '\x07'); assert.equal(p.bell, 1);
});

test('Teletype margin and paper length', () => {
  const p = feed(new Paper(3), 'A'.repeat(PAPER_COLS) + 'BC');
  assert.equal(p.row(0)[0].length, PAPER_COLS);
  assert.deepEqual(p.row(0).slice(1).map(s => s.trim()), ['B', 'C']);
  feed(p, '\r\n1\r\n2\r\n3');
  assert.equal(p.first, 1); assert.equal(p.last, 3); assert.deepEqual(p.row(3), ['3']);
  assert.deepEqual(p.takeChanged(), [1, 2, 3]); assert.deepEqual(p.takeChanged(), []);
});

test('typed text: case, parity, line ends, foreign characters', () => {
  const up = { upper: true, mark: true }, raw = { upper: false, mark: false };
  assert.deepEqual([...encode(textToCodes('dir\n', up), up)], [0o304, 0o311, 0o322, 0o215]);
  assert.deepEqual([...encode(textToCodes('d\r\ne', raw), raw)], [0o144, 0o15, 0o145]);
  assert.equal(String.fromCharCode(...textToCodes('\u201cé\u201d\u2014x', raw)), '""-x');
});

test('keys', () => {
  const o = { upper: true, mark: true, arrows: 'vt52' };
  assert.deepEqual(keyToCodes(key('Enter'), o), [0o15]);
  assert.deepEqual(keyToCodes(key('Backspace'), o), [0o177]);
  assert.deepEqual(keyToCodes(key('Escape'), o), [0o33]);
  assert.deepEqual(keyToCodes(key('c', { ctrlKey: true }), o), [3]);
  assert.equal(keyToCodes(key('v', { ctrlKey: true }), o), null);
  assert.equal(keyToCodes(key('a'), o), null);
  assert.equal(keyToCodes(key('Tab', { shiftKey: true }), o), null);
  assert.equal(keyToCodes(key('r', { metaKey: true }), o), null);
  assert.deepEqual(keyToCodes(key('ArrowUp'), o), [0o33, 0o101]);
  assert.deepEqual(keyToCodes(key('ArrowUp'), { ...o, arrows: 'ansi' }), [0o33, 0o133, 0o101]);
  assert.equal(keyToCodes(key('ArrowUp'), { ...o, arrows: null }), null);
  assert.equal(ctrlCode('['), 0o33); assert.equal(ctrlCode('F5'), null);
});

test('phone keyboards', () => {
  assert.deepEqual(diffInput('..', '..d'), { rubouts: 0, text: 'd' });
  assert.deepEqual(diffInput('..', '.'), { rubouts: 1, text: '' });
  assert.deepEqual(diffInput('..teh', '..the '), { rubouts: 2, text: 'he ' });
});
