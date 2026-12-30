# Running the native program

    rusty8 --rk0 os8.rk05 --boot rk0                  # PDP-8 console in this terminal
    rusty8 --telnet 2330 web/media/start/os8_rx.pdp8  # operator console here, users by telnet
    telnet 127.0.0.1 2330                           # the PDP-8 console; lines 1-4: 2331-2334
    rusty8 --panel --panel-telnet 2340                # front panel above, and in a second window

`rusty8 --help` lists the options, `help` and `help set` the commands.

## The terminal
- **Without `--telnet`** it is the PDP-8 console. Ctrl-E stops the machine and gives the
  command prompt, `continue` goes on. `--line1 2331` puts a user on line 1 all the same.
- **With `--telnet`** it is the operator console all the time, while the machine runs.
  Connections, halts (with registers) and failed saves appear above the command line.
- Editing: arrows, Home, End, Ctrl-A E B F K U W L, history with up/down. Ctrl-C drops the
  line. Ctrl-D ends the program only when it is the PDP-8 console.
- **Panel**: F2 gives it the keyboard and takes it away again. A program that addresses the
  whole screen gets in its way; use telnet for that.

## Commands
Any abbreviation works; it means the first command that fits (`s` step, `b` boot, `e`
examine, `d` deposit). Numbers are octal, addresses have the field first. Commands do not
wait for the machine. `step`, `go`, `run`, `continue` and `load` want it stopped.

    e 200-207   e pc ac   e -m 200-210   d 200 7200 1234   d 300-377 0   d sr 1234
    break 10200   nobreak   attach -r dt1 work.tu56   set rk0 locked   set line 1 baud 110

**Start file**: `rusty8 FILE` or `do FILE`. One command per line, `;` or `#` begins a comment line,
file names are relative to the directory of the file. The first error ends it.

## Files
Changed images are written on `save`, `detach`, `exit` and at SIGTERM, SIGINT and SIGHUP;
with `--telnet` also every 60 seconds (`--save-every`). Each is written as a temporary file that
then replaces the old one. A regular save can catch a program in the middle of its writes,
like a real disk at a power failure. A crash of the emulator loses what was not yet saved.
Memory and registers are never kept. Exit status 1 = something could not be saved.
Nothing prevents two processes from using the same image file.

## Telnet
Up to 4 clients share a line. If nobody is connected, the machine goes on, and the next client
gets up to 64 KB of what it missed. `--tty` and `set line N tty` choose how characters pass.
There is no password and no encryption: whoever reaches a port controls that terminal, and
the panel controls the machine. Without an address only this computer can connect.

## Without a terminal
If standard input is `/dev/null`, a program with `--telnet` runs as a service. Messages go to
standard error, and the same commands come through a socket (mode 600):

    rusty8 ctl show                    # --socket PATH if XDG_RUNTIME_DIR is not set
    rusty8 ctl attach dt1 work.tu56    # relative to the directory of the caller
    rusty8 ctl exit

`ctl` can name every file that the machine's user can read or write.

### Guix Shepherd (untested example)

    (define rusty8
      (service '(rusty8)
        #:start (make-forkexec-constructor
                  '("/home/me/bin/rusty8" "--telnet" "2330"
                    "--socket" "/home/me/rusty8/ctl" "/home/me/rusty8/os8.pdp8")
                  #:log-file "/home/me/rusty8/log")
        #:stop (make-kill-destructor)
        #:respawn? #t))
    (register-services (list rusty8))

### Nomad (untested example)

    job "rusty8" {
      group "rusty8" {
        task "rusty8" {
          driver = "raw_exec"
          config {
            command = "/srv/rusty8/rusty8"
            args = ["--telnet", "127.0.0.1:2330", "--socket", "/srv/rusty8/ctl", "/srv/rusty8/os8.pdp8"]
          }
          kill_signal  = "SIGTERM"
          kill_timeout = "30s"    # time to write the images
          resources {
            cpu    = 200
            memory = 64
          }
        }
      }
    }

## Inside
`session.rs` is the machine loop; it knows no terminal and no network. Each frontend is a
module that subscribes to it (trait `Frontend`: output, messages, state, lamp frames) and sends
it requests through a `Handle`:

| module | frontend |
|---|---|
| `local.rs`, `console.rs` | this terminal: PDP-8 console, operator console, panel above |
| `telnet.rs` | one line on a port |
| `panel.rs` | the front panel on a port |
| `ctl.rs` | the Unix socket |

A web page as a further frontend is kept on the branch `parked-web-remote` (HTTP, WebSocket,
`remote.js`). `commands.rs` is the only implementation of the commands; `script.rs` drives the
machine in emulated time without the loop.
