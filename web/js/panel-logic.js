// Front panel without a page: filament model and what the switches do to the machine.
import { KEY } from './machine.js';

// ---- lamps

// Heating and cooling per step at 100 Hz, the factors known from lamp simulations
// of the PiDP-8/I kind, turned into rates per millisecond so that the frame rate does not matter.
const perMs = factor => -Math.log(1 - factor) / 10;
export const RISE = perMs(0.2775);
export const FALL = perMs(0.0975);
/** For visitors who asked for less motion: lamps drift instead of flicker. */
export const CALM = 1 / 800;

/** Heat of a filament (0..1) after `dt` ms at the given duty cycle. */
export function glow(heat, duty, dt, rise = RISE, fall = FALL) {
  const h = duty + (heat - duty) * Math.exp(-dt * (duty > heat ? rise : fall));
  return Math.abs(h - duty) < 0.002 ? duty : h;
}

/** Heat to screen brightness. Light grows faster than heat (about h^1.7) and the
 *  screen has gamma 2.2; a barely warm filament gives no visible light. */
export function brightness(heat) {
  return heat <= 0.004 ? 0 : heat ** (1.7 / 2.2);
}

// ---- switches

export const LATCHING = ['singStep', 'singInst'];
export const KEYS = ['start', 'loadAdd', 'dep', 'exam', 'cont', 'stop'];
const FIELD = { sr: { width: 12, prop: 'sr' }, df: { width: 3, prop: 'dfSwitches' }, if: { width: 3, prop: 'ifSwitches' } };

/** Split 'sr0'..'sr11', 'df0'..'df2', 'if0'..'if2' (0 = leftmost) into register and mask. */
function bit(id) {
  const reg = id.slice(0, 2), { width, prop } = FIELD[reg];
  return { reg, prop, mask: 1 << (width - 1 - Number(id.slice(2))) };
}

export class Switches {
  constructor(machine) {
    this.machine = machine;
    this.singStep = false;
    this.singInst = false;
    // The two switches also stop a machine that something else has started
    machine.addEventListener('frame', e => { if (e.detail.regs.running && this.single) machine.key(KEY.stop); });
  }

  get single() { return this.singStep || this.singInst; }

  /** What CONT does: one memory cycle, one instruction, or run. */
  get contKey() { return this.singStep ? KEY.singStep : this.singInst ? KEY.singInst : KEY.cont; }

  isOn(id) {
    if (LATCHING.includes(id)) return this[id];
    const { prop, mask } = bit(id);
    return (this.machine[prop] & mask) !== 0;
  }

  set(id, on) {
    if (LATCHING.includes(id)) {
      this[id] = on;
      if (on) this.machine.key(KEY.stop);
      return;
    }
    const { reg, prop, mask } = bit(id);
    this.machine.setSwitches({ [reg]: on ? this.machine[prop] | mask : this.machine[prop] & ~mask });
  }

  /** An octal digit typed at the keyboard moves in from the right. */
  digit(reg, d) {
    const { width, prop } = FIELD[reg];
    this.machine.setSwitches({ [reg]: (this.machine[prop] << 3 | d) & ((1 << width) - 1) });
  }

  press(key) {
    const m = this.machine;
    if (key === 'start' && this.single) {
      m.key(KEY.start);
      m.key(KEY.stop);
      m.key(this.contKey);
    } else if (key === 'cont') {
      m.key(this.contKey);
    } else {
      m.key(KEY[key]);
    }
  }
}
