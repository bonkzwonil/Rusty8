// The Teletype has a real bell, the glass terminals beep.
let audio = null;

/** Browsers allow sound only after a click or key press; call this from one. */
export function unlockBell() {
  audio ??= new (window.AudioContext ?? window.webkitAudioContext)();
  if (audio.state === 'suspended') audio.resume();
}

let last = 0;
export function ringBell(kind) {
  if (!audio || audio.state !== 'running' || audio.currentTime - last < 0.08) return;
  const t = last = audio.currentTime;
  const partials = kind === 'teletype'
    ? [[2093, 0.12, 0.9], [5650, 0.05, 0.4], [3390, 0.04, 0.6]]
    : [[780, 0.06, 0.15]];
  for (const [f, level, length] of partials) {
    const o = audio.createOscillator(), g = audio.createGain();
    o.type = kind === 'teletype' ? 'sine' : 'square';
    o.frequency.value = f;
    g.gain.setValueAtTime(level, t);
    if (kind === 'teletype') g.gain.exponentialRampToValueAtTime(0.0001, t + length);
    o.connect(g).connect(audio.destination);
    o.start(t);
    o.stop(t + length);
  }
}
