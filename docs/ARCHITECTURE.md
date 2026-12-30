# Architecture

    crates/core   rusty8-core: machine without host I/O, no_std, no dependencies
    crates/cli    rusty8: native program, see OPERATOR.md
    crates/host   options, image files and pacing of the native program
    crates/panel  front panel in ANSI text
    crates/wasm   rusty8-wasm: C ABI for the browser, no wasm-bindgen
    web/          static page, plain ES modules, no build step, no npm
    mk            every command (runs itself inside guix shell)

## Principles
- **No dependencies.** Neither crates nor npm packages.
- **Static dispatch.** Devices are fields of `Io`, reached by a `match` on the device code.
- **Time is emulated time**, in ticks of 100 ns (`Machine::now`). Every memory cycle adds
  1.5 us (8/I) or 1.2 us (8/E). Device delays are given in ticks. Host clocks are
  only known to the frontends, so every run is reproducible.
- **Devices sleep.** A busy device returns the time it wants to be woken from `next()`.
  The CPU loop makes one comparison per instruction (`now >= io.next_event`).
  `Io::refresh` recomputes `irq` and `next_event` after each IOT and tick.
- **Lamps measure lit time.** With `run_until_lamps` each memory cycle adds its length to
  every lit lamp, so brightness is a true duty cycle. The filament (warm-up, afterglow)
  is the frontend's job.
- Media images are in SIMH format, so disks and tapes can be exchanged with SIMH.

## Reference
Behaviour is checked against SIMH (`simh-pdp8`) and the PDP-8 core of the Bonkuter
(`~/bonkuter/fw/mini/src/pdp8.c`). Where the two differ, the DEC manual decides.
No code is copied from SIMH, but its source was read as documentation of the devices. The
bootstrap programs are DEC's own, word for word the same everywhere.

## WebAssembly interface
`crates/wasm/src/lib.rs` is the definition, `web/js/machine.js` its only caller.
The three page parts are `mountX(root, machine)` in `web/js/{panel,terminal,media}.js`, each
with its own CSS file; they know `machine` and its events, and nothing of each other.

## Licensed material
No PDP-8 software is in git. `./mk fetch` downloads it to `web/media/` from the public archives
listed with their hashes in `tools/media-sources.txt`. The published page contains `os8`, `simh-os8`,
`tss8` and `dec` with their own terms (`web/media/README.md`) and links to the rest;
`.github/workflows/pages.yml` fetches them, builds the page and puts it on GitHub Pages.
`tools/media list` writes `bundled.json` (for the published page: missing files as
links), `media.json` (for this copy) and `web/media/start/*.pdp8` for the native program from
`tools/media-catalog.txt`; the test `tape_software` starts every entry of it.

## Releases
Set the version in `Cargo.toml`, commit, then `git tag v1.2.3` and push the tag:
`.github/workflows/release.yml` builds with `tools/package`, boots OS/8 with every program
(`tools/smoke`, the ARM ones in QEMU) and publishes the files on GitHub. Then it starts
`pages.yml`, which publishes the page of the same tag; a push to main only tests.
