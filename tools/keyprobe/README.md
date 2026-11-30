# Key probe

Measures what a terminal actually sends to a program for a list of keys, under
each keyboard protocol a program can ask for. banto forwards keys to the sessions
it hosts, so what each terminal emits for Shift+Enter, Ctrl+Enter, Option+Backspace
and the rest decides what banto can tell apart; this finds out instead of
assuming. Run it once per terminal, and again when a terminal is added or a
version changes.

Requirements: Python 3.9 or later, standard library only. `keyprobe.py` runs on
any Unix terminal. `keydrive.py`, which types real key presses at a terminal
unattended, is macOS only (System Events). Nothing here touches banto, any
agent's home, or the network.

## The two scripts

- **`keyprobe.py`** runs inside the terminal under test. For each key it asks
  for a press, records the bytes that arrive (or "none"), and prints a table.
  The phases are `baseline` (no protocol requested), `kitty` (kitty keyboard
  protocol), `mok1` and `mok2` (xterm modifyOtherKeys levels 1 and 2). Ctrl+C
  and Esc are ordinary keys to it: the tty is in raw mode and everything is
  restored on the way out.
- **`keydrive.py`** opens a window of Terminal.app, iTerm2 or Ghostty running
  `keyprobe.py --auto`, and presses each key through System Events as the probe
  asks for it, so the terminal's own key encoder produces the bytes.

## Commands

```sh
# By hand, in the terminal under test (any OS). Press each key it names; `s` skips, `q` quits.
python3 tools/keyprobe/keyprobe.py                          # phases baseline,mok1
python3 tools/keyprobe/keyprobe.py --phases baseline,kitty,mok1,mok2
python3 tools/keyprobe/keyprobe.py --phases baseline,mok1 --keys kana   # the IME key, see below

# Unattended on macOS, from a terminal OTHER than the one measured
python3 tools/keyprobe/keydrive.py --check                  # permissions only; sends no key
python3 tools/keyprobe/keydrive.py --dry-run --app all      # the plan and the key codes; sends nothing
python3 tools/keyprobe/keydrive.py --app iterm2             # or: terminal, ghostty, all
python3 tools/keyprobe/keydrive.py --app terminal --keys shift-enter,ctrl-b   # a few keys, first

# Tests (fast, synthetic, no System Events)
python3 -m unittest discover -s tools/keyprobe/tests
```

The driver counts down 5 seconds and then takes the keyboard for about 2 to 4
minutes per app: do not type or click until it says it has finished. Ctrl+C in
the driver's terminal stops it.

## Results

Results go **outside the repository**: by default `keyprobe-results/` under the
system temporary directory (the path is in `--help`), or `--outdir`. The driver
refuses an `--outdir` inside the repository, because a results file carries
terminal names and environment values. Per run:

- `<app>-<time>.json` and `<app>-<time>.json.table.txt`: the same table, as data
  and as text. Per key: the bytes (hex), `none`, or `skipped` with a reason, a note
  when the driver had to close a menu, and a log of each attempt.
- `.sync`, `.abort`, `.skip`, `.settled`, `.launch.sh`, `.launch.log`: the
  handshake and the launcher's log. `.abort` holds the reason a run stopped.

Copy the table into whatever document records the terminal's behaviour; the
`--keys` ids are listed by `keyprobe.py --help`.

## Permissions (macOS)

macOS gives them to the app the driver is run from, not to the apps measured.
`keydrive.py --check` tests them without sending a key.

1. System Settings > Privacy & Security > **Accessibility**: that app ON.
2. Privacy & Security > **Automation**: under that app, allow **System Events**,
   and the terminal it opens a window in (Terminal, iTerm2). The first run shows
   these as pop-ups.
3. For Ghostty, the same app also needs Automation permission for **Ghostty**
   (the driver uses Ghostty's own AppleScript dictionary, Ghostty 1.4 or later).

The driver cannot grant any of them and does not try.

## Run it from another terminal

Run the driver from a terminal other than the one it measures: Terminal.app or
iTerm2 to measure Ghostty, and any of the others for the rest. It makes a window
and types at it; a driver running inside the very terminal it measures puts your
own sessions one stray key away from the measuring window. For Ghostty this
matters most, since the measuring window lives in the same process as your own
windows. `keydrive.py` prints a warning when it sees `TERM_PROGRAM=ghostty`.

## The safety guard

Synthetic keys go to whatever window has the focus, so every key is sent by one
`osascript` call that first checks, and sends nothing if any check fails:

- the frontmost process has the target app's bundle id;
- the **focused window's title contains a one-off token** (`keydrive-xxxxxxxx`)
  that only the measuring window carries; the title is set by the launch command
  and by `keyprobe.py` itself with an OSC sequence;
- for Ghostty, also that it is the only process with that bundle id (System
  Events answers questions about same-named processes from the first one, so
  windows of two Ghostty processes cannot be told apart), and that its unix id
  is the process `keyprobe.py` runs under.

A failed check aborts the run on the spot and writes the reason to `.abort` and
the console. Beyond that, the driver sends a key only after `keyprobe.py` has
written `ready` for it (lockstep), and after any key that produced nothing it
sends a guarded Esc, because Ctrl+Enter opens a context menu in Terminal.app that
swallows the keys after it.

## Layout and input source

- `--layout auto|ansi|jis` (default `auto`): the physical keyboard, read from
  `ioreg` (`KeyboardLanguage`; Japanese is `jis`, anything else `ansi`).
  Key codes are physical keys, so the layout decides which keys exist: on `jis`
  `Ctrl+=` and the shifted symbols `` ` ``, `2`, `6` and `-` are skipped
  (`not-on-layout-jis`), and on `ansi`, which has no yen key, Option+\ stands in
  for Option+¥.
- `--ime-toggle cmd-space|kana-eisu|none` (default `cmd-space`): how the kana key
  switches the input source on and back. `cmd-space` is the macOS shortcut,
  `kana-eisu` the JIS かな/英数 keys, `none` skips the kana key.

The kana key types か through the IME and commits it. The driver reads the
selected input source (`defaults export com.apple.HIToolbox -`, read-only) and
switches only when it starts in a Roman source. If the switch changes nothing the
key is recorded as skipped (`ime-switch-failed`), and the input source is put back
and compared with the start at the end of every run, with a loud warning if it
differs. `--ime-toggle none` leaves the input source alone altogether.

## The kana key by hand

The driver switches the input source itself, but when `--ime-toggle` cannot
switch yours, a person does it: `python3 tools/keyprobe/keyprobe.py --phases baseline,mok1 --keys kana`
in the terminal under test. For each phase, switch the IME on, type か, press
Enter, then switch it off and press Enter again.

## Adding a terminal

The launch paths, per app (all in `keydrive.py`):

| App | Opens the window | Title token | Raised by | Notes |
|---|---|---|---|---|
| Terminal.app | AppleScript `do script "exec '<launcher>'"` | `set custom title` | `activate` | Option as Meta is a profile setting; note it |
| iTerm2 (AppleScript name `iTerm`) | `create window with default profile command <launcher>` | session `name` | `activate` | `command` is run with execvp, no shell and no PATH, so it is given the launcher script path alone |
| Ghostty | `new window with configuration` through its AppleScript dictionary | OSC 0 from `keyprobe.py` | `activate window`, after the title appears | Process picked by unix id; the guard needs it to be the only one |

Every terminal is given one command: the **launcher script** (`<out>.launch.sh`),
which runs `keyprobe.py`, logs to `<out>.launch.log`, and, if the probe fails,
keeps the window open with the error for 60 seconds. To add a terminal:

1. Add an entry to `APPS` (label, bundle id, install path, `activate`). Add `exe`
   only for an app whose windows could belong to several processes.
2. Add a branch in `RealBackend.launch` that opens one window running the
   launcher and gives it the token as its title. If the app can run several
   processes with one bundle id, copy Ghostty's route: a window in the running
   process, not a second instance (`open -n`): System Events resolves the second
   process by name, to the first one.
3. If a plain `activate` does not raise the right window, handle it in
   `RealBackend.activate`.
4. Run `--check`, then `--dry-run --app <new>`, then a first real run with
   `--keys shift-enter,ctrl-b`, watching that nothing is typed outside the new
   window. Add a case to `tests/test_keydrive.py` against `FakeBackend`.
