import test from 'node:test';
import assert from 'node:assert/strict';
import { holes, TRACKS, reels, packRadius, tangent, blockAt, FLANGE } from '../js/media-tape.js';

test('holes of paper tape', () => {
  // 0301 = "A" with mark parity: channels 8, 7 and 1
  const h = holes(Uint8Array.of(0o301), 0, 1);
  assert.deepEqual(h.filter(x => !x.sprocket).map(x => TRACKS[x.track]), [8, 7, 1]);
  assert.deepEqual(h.filter(x => x.sprocket).map(x => x.track), [5]);
});

test('rows before and after the tape have no holes', () => {
  const tape = Uint8Array.of(0, 0o377);
  const h = holes(tape, -2, 6);
  assert.deepEqual([...new Set(h.map(x => x.row))], [2, 3]);
  assert.equal(h.filter(x => x.row === 2).length, 1);  // blank tape: sprocket only
  assert.equal(h.filter(x => x.row === 3).length, 9);
});

test('reels', () => {
  const a = reels(0), m = reels(0.5), b = reels(1);
  assert.ok(a.left.radius > a.right.radius && a.left.radius < FLANGE);
  assert.ok(Math.abs(m.left.radius - m.right.radius) < 1e-9);
  assert.ok(Math.abs(a.left.radius - b.right.radius) < 1e-9);
  assert.equal(Math.abs(a.left.angle), 0);
  assert.ok(m.left.angle < 0 && m.right.angle < 0);
  // the length wound equals the mean radius times the angle
  const turned = -b.right.angle / 360 * 2 * Math.PI * (a.right.radius + b.right.radius) / 2;
  assert.ok(Math.abs(turned - 3120) < 1, String(turned));
  assert.ok(packRadius(0) === 1.15);
  assert.deepEqual(reels(-1), a);
});

test('tangent point lies on the circle at a right angle', () => {
  for (const px of [200, -200]) {
    const [x, y] = tangent(0, 0, 50, px, 80);
    assert.ok(Math.abs(Math.hypot(x, y) - 50) < 1e-9);
    assert.ok(Math.abs(x * (px - x) + y * (80 - y)) < 1e-6);
    assert.ok(y > 0);
  }
});

test('block numbers', () => {
  const first = 8192 * 6 + 1200;
  assert.equal(blockAt(first - 1), null);
  assert.equal(blockAt(first), 0);
  assert.equal(blockAt(first + 576 * 1473), 1473);
  assert.equal(blockAt(first + 576 * 1474), null);
});
