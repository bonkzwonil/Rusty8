// A quiet click for the rocker switches, made from a short burst of noise.
let ctx = null, noise = null;

export function click(on) {
  try {
    ctx ??= new AudioContext();
    if (ctx.state === 'suspended') ctx.resume();
    if (!noise) {
      noise = ctx.createBuffer(1, ctx.sampleRate * 0.03, ctx.sampleRate);
      const d = noise.getChannelData(0);
      for (let i = 0; i < d.length; i++) d[i] = (Math.random() * 2 - 1) * Math.exp(-i / (ctx.sampleRate * 0.003));
    }
    const src = ctx.createBufferSource(), band = ctx.createBiquadFilter(), gain = ctx.createGain();
    src.buffer = noise;
    band.type = 'bandpass'; band.frequency.value = on ? 2600 : 1900; band.Q.value = 1.2;
    gain.gain.value = 0.18;
    src.connect(band).connect(gain).connect(ctx.destination);
    src.start();
  } catch { /* no sound is no reason to stop the switch */ }
}
