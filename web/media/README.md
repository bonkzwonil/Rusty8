# PDP-8 software on the page of Rusty/8

These files are not covered by the licence of Rusty/8. They were written by Digital Equipment
Corporation and are here for **non-commercial use only**.

| Directory | Contents | Terms |
|---|---|---|
| `os8` | OS/8 V3D with extensions, FORTRAN IV and MACREL, on DECtape (1978) | Digital License Agreement, [os8/LICENSE.md](os8/LICENSE.md) |
| `os8/disk2.fortran.rk05` | OS/8 disk with FORTRAN II and IV | the same; from [David Gesswein](https://www.pdp8online.com) |
| `simh-os8` | OS/8 and FORTRAN IV on floppy | the same, `Licenses/`; from [SIMH](http://simh.trailing-edge.com) |
| `tss8` | TSS/8 time sharing: RF08 disk and start tape | provided by DEC without fee, as is, for non-commercial use, according to the [SIMH documentation](http://simh.trailing-edge.com) |
| `dec` | FOCAL-69, FOCAL-71, 8K BASIC, EduSystem 10 BASIC, BIN loader, TC08 diagnostic DECtape | no written licence known; offered to the public by the archives for many years |

All are unchanged. Most come from the [PiDP-8/I software](https://tangentsoft.com/pidp8i/),
which has more about their origin, the others from [bitsavers](http://www.bitsavers.org) and
[David Gesswein](https://www.pdp8online.com). The exact addresses are in
[`tools/media-sources.txt`](https://github.com/bonkzwonil/Rusty8/blob/main/tools/media-sources.txt).

None of it is in the git repository: `./mk fetch` downloads it, and the page is published with
the directories above. To everything else that `./mk fetch` brings, the page only links.
