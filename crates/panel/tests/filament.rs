use rusty8_panel::filament::{brightness, colour, heat};
use std::time::Duration;

fn near(a: f32, b: f32) {
    assert!((a - b).abs() < 2e-6, "{a} {b}");
}

/// Values computed with `glow` and `brightness` of web/js/panel-logic.js
#[test]
fn same_as_the_web_page() {
    for (h, duty, ms, want) in [
        (0.0, 1.0, 10, 0.277500),
        (1.0, 0.0, 10, 0.902500),
        (0.0, 1.0, 33, 0.657891),
        (1.0, 0.0, 33, 0.712813),
        (0.3, 0.8, 16, 0.502758),
        (0.8, 0.3, 16, 0.724312),
        (0.5, 0.25, 100, 0.339621),
        (0.9, 0.0, 500, 0.005328),
        (0.2, 0.2, 40, 0.200000),
    ] {
        near(heat(h, duty, Duration::from_millis(ms), false), want);
    }
    for (h, want) in [(0.004, 0.0), (0.01, 0.028480), (0.1, 0.168761), (0.25, 0.342588), (0.5, 0.585310), (0.75, 0.800675), (1.0, 1.0)] {
        near(brightness(h), want);
    }
}

#[test]
fn frame_rate_does_not_matter() {
    for (from, to) in [(0.0, 1.0), (1.0, 0.0), (0.2, 0.7)] {
        let run = |ms, n| (0..n).fold(from, |h, _| heat(h, to, Duration::from_millis(ms), false));
        assert!((run(5, 12) - run(60, 1)).abs() < 1e-5);
    }
}

#[test]
fn colour_runs_from_red_to_yellow() {
    let c: Vec<_> = (0..=20).map(|i| colour(i as f32 / 20.0)).collect();
    assert!(c.windows(2).all(|w| (0..3).all(|i| w[1][i] >= w[0][i])));
    assert!(c[0][0] > 4.0 * c[0][1] && c[20][1] > 180.0);
}
