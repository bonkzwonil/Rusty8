# Front panel in the terminal

`crates/panel` (rusty8-panel) draws the PDP-8/I panel in ANSI text: lamps with sampled
duty cycles and glowing filaments, switches and keys. It is a pure library: duty cycles and
input bytes in, output bytes and events out. It knows no terminal, socket, console or clock.

    ./mk sh cargo run --release -p rusty8-panel --example demo -- [settings]

shows it on the local terminal with a small blinking program; `q` ends it.

## Use
See the example at the top of `src/lib.rs`. In short, for every frame:
`sync` (switches set elsewhere), `update` (duty cycles of `Lamps::take`, time since the last
one), `draw` (appends the changes to a buffer).

- `size()` tells how many lines are in use. The console goes below, in a scroll region.
- `draw` saves and restores cursor and attributes (`ESC 7`, `ESC 8`) and writes only to its
  own cells. The output must not be put into the middle of another escape sequence.
- After the screen was cleared: `redraw`. New window size: `resize`.
- Slow connection: call `draw` only when the last output is gone. The next one contains
  everything that has changed since.
- `Lamps::take` empties the counters. With several viewers take once for all panels.

## Settings
`Options::detect` chooses by `TERM`, `COLORTERM`, `NO_COLOR` and the locale; an unknown
terminal gets plain ASCII. `Options::set` takes words:

| words | |
|---|---|
| `true` `256` `16` `mono` | colours; `mono` sends no colour sequence at all, brightness is `. : o O @` |
| `circle` `block` `ascii` | round lamps, squares of half blocks, letters |
| `auto` `full` `compact` | size; what does not fit is replaced by the next smaller one |
| `glow` `noglow` | light on the cells beside a lamp (true colour only) |
| `calm` `nocalm` | lamps drift instead of flicker |
| `sync` `nosync` | each frame appears at once (mode 2026; other terminals ignore it) |
| `fps=N` | frames per second, 1-100, normally 30 |

Sizes: full 80 x 17, compact 80 x 8, registers and switches alone 48 x 8. Below that there is
one line of text.

## Keys
| | |
|---|---|
| `0`-`7` | octal digit from the right into SR, or into DF or IF if the cursor is there |
| left, right | cursor on the switch row |
| space, Enter | move the switch or press the key under the cursor; up and down set it |
| `s` `l` `d` `e` `c` `h` | START, LOAD ADD, DEP, EXAM, CONT, STOP |
| `t` `i` | SING STEP, SING INST: CONT does one memory cycle or one instruction |
| `q` Esc Ctrl-C Ctrl-E | leave |

With `MOUSE_ON` (xterm, SGR reports) switches and keys can be clicked. `split_mouse` takes
the reports out of the input while the console has the keyboard. After about 50 ms without
input call `input_idle` or `split_idle`, so that a single Esc is recognized.

## Lamps
`filament` has the model of `web/js/panel-logic.js`: heating 0.2775 and cooling 0.0975 per
10 ms as exponentials in time, light by h^1.7, screen gamma 2.2. Brightness is shown in
24 steps (true colour), 11 (256 colours) or 4. A lamp takes a new step only when its light is
clearly past the old one, so a steady lamp sends nothing.

## Cost
Blinking program of the demo (nearly all lamps move), 30 frames per second:

| | full | compact |
|---|---|---|
| true colour, glow | 37 kB/s | 35 kB/s |
| true colour, no glow | 20 kB/s | |
| 256 colours | 12 kB/s | 9 kB/s |
| 16 colours, mono | 1-2 kB/s | 2 kB/s |

Steady lamps and a halted machine: nothing. Processor time is below 0.1 ms a frame. With a
modem-like link use `256,noglow,fps=10`.

`--example snapshot -- FILE.html` writes pictures of all modes and prints these numbers.
