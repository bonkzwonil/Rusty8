// Geometry of tapes, without any drawing.

// ---- paper tape: 1 inch wide, 10 rows per inch. Holes across the tape, from the edge of
// channel 8 to the edge of channel 1, the small sprocket hole between channels 4 and 3.
export const TRACKS = [8, 7, 6, 5, 4, 0, 3, 2, 1]; // 0 = sprocket

/**
 * The holes to draw for the rows first <= i < first + count.
 * Returns { row, track, sprocket } with `row` counted from `first`. Rows outside the tape have none.
 */
export function holes(bytes, first, count) {
  const list = [];
  for (let row = 0; row < count; row++) {
    const b = bytes[first + row];
    if (b === undefined) continue;
    TRACKS.forEach((ch, track) => {
      if (ch === 0) list.push({ row, track, sprocket: true });
      else if (b >> (ch - 1) & 1) list.push({ row, track, sprocket: false });
    });
  }
  return list;
}

// ---- DECtape reels, in inches: 260 feet of 1.5 mil tape on a hub of 2.3 inches
const LENGTH = 260 * 12, THICK = 0.0015, HUB = 1.15;
export const FLANGE = 1.95;
const LEADER = 12 * 5; // the turns wound by hand onto the empty reel

// The position of a drive counts lines from the very start of the tape: an end zone, a short
// gap, the blocks, a gap and the other end zone (see crates/core/src/io/tc08.rs).
export const BLOCKS = 1474;
const BLOCK_LINES = 576, FIRST_BLOCK = 8192 * 6 + 1200;
/** Block number at a position, or null in the end zones. */
export function blockAt(pos) {
  const b = Math.floor((pos - FIRST_BLOCK) / BLOCK_LINES);
  return b >= 0 && b < BLOCKS ? b : null;
}

/** Radius of the tape pack after winding `inches` of tape. */
export function packRadius(inches) { return Math.sqrt(HUB * HUB + inches * THICK / Math.PI); }
/** Turns of the reel needed to wind `inches`. */
export function turns(inches) { return (packRadius(inches) - HUB) / THICK; }

/**
 * Both reels with the tape at `fraction` (0 = start, 1 = end): radius in inches and angle in
 * degrees. The left reel holds the tape at the start. Both turn the same way.
 */
export function reels(fraction) {
  const x = Math.min(1, Math.max(0, fraction)) * LENGTH;
  const left = LENGTH - x + LEADER, right = x + LEADER;
  return {
    left: { radius: packRadius(left), angle: -360 * (turns(LENGTH + LEADER) - turns(left)) },
    right: { radius: packRadius(right), angle: -360 * (turns(right) - turns(LEADER)) },
  };
}

/** Where a line from point (px, py) below the circle touches it, on the lower side. */
export function tangent(cx, cy, r, px, py) {
  const dx = px - cx, dy = py - cy, d = Math.hypot(dx, dy);
  const side = dx > 0 ? 1 : -1;
  const a = Math.atan2(dy, dx) + side * Math.acos(Math.min(1, r / d));
  return [cx + r * Math.cos(a), cy + r * Math.sin(a)];
}
