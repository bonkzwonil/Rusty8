Rusty/8 for the terminal: a PDP-8 with operator console, telnet and front panel.
To try it without installing anything: https://bonkzwonil.github.io/Rusty8/

| file | for |
|---|---|
| `linux-x86_64.tar.gz`, `amd64.deb` | PC with Linux |
| `linux-arm64.tar.gz`, `arm64.deb` | Raspberry Pi and others, 64-bit |
| `linux-armv7.tar.gz`, `armhf.deb` | Raspberry Pi 2 and later, 32-bit |
| `macos.tar.gz` | Mac, Intel and Apple processors (may appear a little later) |

The Linux programs are static and need nothing else. The Mac program is not signed: after
unpacking, run `xattr -d com.apple.quarantine rusty8` once.

PDP-8 software is not included. OS/8 on a DECtape (DEC, for non-commercial use only), with the
front panel above it:

    curl -Lo os8.tu56 https://bonkzwonil.github.io/Rusty8/media/os8/al-4711c-ba-os8-v3d-1.1978.tu56
    rusty8 --panel --dt0 os8.tu56 --boot dt0

Type `DIR`. Ctrl-E opens the command prompt, `exit` there ends the program, F2 moves the
keyboard to the front panel.
