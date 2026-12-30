//! Physics of an incandescent lamp, the same as `web/js/panel-logic.js`.
//!
//! A filament heats faster than it cools. The factors are those known from lamp
//! simulations of the PiDP-8/I kind, 0.2775 up and 0.0975 down per step at 100 Hz, turned
//! into rates per time, so that the frame rate does not matter.

use std::time::Duration;

const UP: f64 = 0.2775;
const DOWN: f64 = 0.0975;
const STEP_MS: f64 = 10.0;

/// Heat (0..1) after `dt` at the given duty cycle. `calm` drifts slowly instead.
pub fn heat(heat: f32, duty: f32, dt: Duration, calm: bool) -> f32 {
    let (heat, duty) = (heat as f64, duty as f64);
    let rate = match (calm, duty > heat) {
        (true, _) => 1.0 / 800.0,
        (_, true) => -(1.0 - UP).ln() / STEP_MS,
        (_, false) => -(1.0 - DOWN).ln() / STEP_MS,
    };
    let h = duty + (heat - duty) * (-dt.as_secs_f64() * 1000.0 * rate).exp();
    (if (h - duty).abs() < 0.002 { duty } else { h }) as f32
}

/// Heat to screen brightness. Light grows faster than heat (about h^1.7) and the screen
/// has gamma 2.2; a barely warm filament gives no visible light.
pub fn brightness(heat: f32) -> f32 {
    if heat <= 0.004 { 0.0 } else { heat.powf(1.7 / 2.2) }
}

pub type Rgb = [f32; 3];

pub fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t)
}

/// Light of a filament: deep red-brown when barely warm, then orange, then a warm yellow.
pub fn colour(t: f32) -> Rgb {
    const EMBER: Rgb = [150.0, 34.0, 6.0];
    const ORANGE: Rgb = [255.0, 128.0, 28.0];
    const WARM: Rgb = [255.0, 190.0, 92.0];
    if t < 0.5 { mix(EMBER, ORANGE, t * 2.0) } else { mix(ORANGE, WARM, t * 2.0 - 1.0) }
}

/// Colour of the lens over the filament, `glass` when dark.
pub fn lens(glass: Rgb, t: f32) -> Rgb {
    let core = mix(colour(t), [255.0, 246.0, 214.0], t.powf(1.5));
    mix(glass, core, if t > 0.0 { (0.12 + 1.15 * t).min(1.0) } else { 0.0 })
}
