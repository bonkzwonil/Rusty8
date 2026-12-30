# Rusty/8 – a PDP-8 in Rust

A PDP-8 with blinkenlights: in the browser, and in the terminal with an operator console and
telnet. The name follows the *Straight-8*, the first PDP-8 of 1965; in file names it is
`rusty8`. No dependencies: no crates, no npm packages.

**[Try it in the browser: bonkzwonil.github.io/Rusty8](https://bonkzwonil.github.io/Rusty8/)** –
choose *Boot* at "OS/8 V3D system DECtape", click the terminal and type `DIR`.

![Rusty/8 in the browser: front panel, Teletype and DECtape with OS/8 running](docs/img/web.png)

## What it emulates

- **Processor**: PDP-8/I or PDP-8/E, 32K words, memory extension with user mode (KM8-E),
  arithmetic element (EAE, modes A and B)
- **Media**: DECtape (TC08 with TU56 drives), RK05 disks, RX01 floppies, RF08 fixed-head disk,
  paper tape reader and punch. Images are in SIMH format.
- **Terminals**: console and four more lines (KL8-E); real time clock (DK8-E)
- **Front panel**: every lamp and switch of the 8/I. The emulator measures how long each lamp
  is lit, and a filament model makes it warm up and fade like a real bulb. SING INST goes
  instruction by instruction, SING STEP memory cycle by memory cycle.

It runs OS/8, TSS/8 with several users, FOCAL, BASIC and FORTRAN IV, at the speed of the
original or as fast as your computer can.

## Installing

The page needs nothing. The terminal program for Linux (PC and Raspberry Pi, also as `.deb`) and
macOS is under [Releases](https://github.com/bonkzwonil/Rusty8/releases), with a short
introduction. There is no version for Windows on purpose.

## Building

With [Guix](https://guix.gnu.org) nothing has to be installed; `./mk` enters
`guix shell -m manifest.scm` by itself. Without Guix you need Rust from
[rustup](https://rustup.rs) with the target `wasm32-unknown-unknown`, and `wabt`.

    ./mk wasm           # build web/rusty8.wasm
    ./mk fetch          # download PDP-8 software from public archives
    ./mk run --help     # build and run the terminal program
    ./mk test

## In the browser

    ./mk serve          # http://127.0.0.1:8088

The whole machine runs in the page as WebAssembly. The server only delivers files, so it
works from any static host: `./mk site DIR` collects what belongs there. Choose **Boot** at one of the systems under *Software*, click the
terminal and type `DIR`. Shift+Tab or a click elsewhere leaves the terminal.

- Tapes and disks: mount a file by button or drag and drop, download the changed image. Changes
  are also kept in the browser.
- The reels turn with the tape, and paper tape shows its real holes:

![Paper tape reader and punch copying a tape](docs/img/papertape.png)

## In the terminal

`rusty8` below stands for the built program; `./mk run` builds and starts it.

    rusty8 --rk0 os8.rk05 --boot rk0        # OS/8 from a disk
    rusty8 --load focal.bin                 # a paper tape, started at once
    rusty8 --panel --dt0 web/media/os8/al-4711c-ba-os8-v3d-1.1978.tu56 --boot dt0 --discard

![OS/8 in the terminal with the front panel above it](docs/img/terminal.png)

This terminal is the PDP-8 console. **Ctrl-E** stops the machine and gives the command prompt;
there, `continue` goes on and `exit` ends the program. Changed images are written back to
their files then; `--discard` prevents that.

### The front panel

**F2** gives the panel the keyboard, F2 again or `q` takes it away. The mouse works too.

| Key | |
|---|---|
| `0`-`7` | octal digit into the switch register |
| arrows, space | move along the switches, flip one |
| `s` `l` `d` `e` `c` `h` | START, LOAD ADD, DEP, EXAM, CONT, STOP |
| `t` `i` | SING STEP, SING INST |

It uses true colour, 256 or 16 colours or plain ASCII, whatever the terminal can do.
To count in the accumulator, type: `h` `0200` `l` `7001` `d` `5200` `d` `0200` `l` `s`

### Operator console and telnet

    rusty8 --telnet 2330 --rk0 os8.rk05 --boot rk0
    telnet 127.0.0.1 2330                   # the PDP-8 console, lines 1-4 on 2331-2334

Now the terminal is the operator console all the time, in the manner of SIMH:

![Operator console: examine, attach, stop, step](docs/img/operator.png)

`help` lists the commands. `--panel-telnet 2340` serves the front panel to a second window.
Without a terminal the program runs as a service, and `rusty8 ctl COMMAND` controls it. There
is no password, therefore it listens only on this computer unless you give an address.

## How it is tested

- instruction by instruction against [SIMH](http://simh.trailing-edge.com) and a second,
  independent PDP-8 core
- 25 of DEC's own diagnostic programs (MAINDEC)
- whole systems: OS/8 from DECtape, disk and floppy, two users on TSS/8, FOCAL, and a database
  written in OS/8 FORTRAN IV

Tests whose files are missing are skipped with a message.

## Known gaps

- The extra cycles of input/output and EAE instructions are one step with SING STEP.
- DEC's diagnostics for the RK8-E and RF08 disks report errors, as they do in SIMH.
- No VC8-E display, so no Spacewar yet.

## PDP-8 software

None is in this repository. `./mk fetch` downloads it from public archives, checks it by SHA-256
([list](tools/media-sources.txt)) and writes start files for the terminal program to
`web/media/start/`, to be used like `rusty8 --panel web/media/start/chess.pdp8`.

The published page contains OS/8 on DECtape, floppy and disk, with FORTRAN IV and MACREL; TSS/8;
FOCAL, 8K BASIC, EduSystem 10 BASIC and a DECtape diagnostic. They are DEC's work, for **non-commercial use only** ([terms](web/media/README.md)), and
not covered by the licence of the emulator. To games, chess, MULTOS-8 and a field service disk
the page has links; download a file there and open it with **Open file**.

## Thanks

To [SIMH](http://simh.trailing-edge.com) by Bob Supnik and others, reference for how the devices
behave; to the [PiDP-8/I](https://tangentsoft.com/pidp8i/) project by Oscar Vermeulen, Warren
Young and others for the preserved software and, from Ian Schofield's lamp simulation, the two
factors of the filament model; and to the archives of [bitsavers](http://www.bitsavers.org) and
[David Gesswein](https://www.pdp8online.com). Their code is not part of Rusty/8.

## More

[Architecture](docs/ARCHITECTURE.md) · [Operator console](docs/OPERATOR.md) ·
[Front panel library](docs/PANEL.md)

## Licence

[BSD 2-Clause](LICENSE). Rusty/8 (C)2026-2027 Mathias Menzel-Nielsen
