#!/usr/bin/env python3
"""Run keyprobe.py unattended in a terminal app, typing real key events at it.

    python3 keydrive.py --check                 # permissions only, sends no key
    python3 keydrive.py --dry-run --app all     # shows what would run, sends nothing
    python3 keydrive.py --app iterm2            # or terminal, ghostty, or all

The keys go through macOS System Events (`key code N using {...}`), so the terminal's
own key encoder produces the bytes. Nothing is typed into a session through an app's
scripting interface ("write text" and the like would skip the encoder).

Synthetic keys land in whatever window is frontmost, so the driver is built around
not typing into the wrong one:
  * it opens its own window, titled with a one-off token, and sends nothing until
    keyprobe.py has written `hello <token>` to the handshake file;
  * ONE osascript call carries each key (and, for the kana sequence, each step of it),
    and that call first checks that the frontmost process is the target app's bundle
    id and that its front window's title contains the token. If either is false the key
    is not sent, the run is aborted at once and the abort file stops keyprobe.py;
  * it sends a key only after keyprobe.py has written `ready ...` for it, so the pace
    is keyprobe.py's own (lockstep), and it stops when that line does not come;
  * it prints a 5-second countdown first. Do not touch the keyboard or mouse until it
    says it has finished.

The kana key needs the IME on. The driver switches the input source with the key
chosen by --ime-toggle (default cmd-space; or
kana-eisu, the JIS かな/英数 keys; or none to skip the key). It reads the selected input
source (`defaults export com.apple.HIToolbox -`, read-only) before and after each switch,
and restores it before the run ends. If the switch changes nothing, the kana key is
recorded as skipped ("ime-switch-failed") and nothing else is typed. At the end of every
run it checks the input source once more and says so loudly if it is not what it was.

Needs (the driver cannot grant these itself): macOS Accessibility and Automation
permission for the app you run this driver FROM (see --help and README.md).
Results: <app>-<time>.json and .table.txt in --outdir, by default keyprobe-results/ under
the system temp directory: never inside the repository, which the driver refuses.
"""

import argparse
import json
import os
import plistlib
import random
import re
import shlex
import subprocess
import sys
import tempfile
import time

HERE = os.path.dirname(os.path.abspath(__file__))
KEYPROBE = os.path.join(HERE, "keyprobe.py")
REPO_ROOT = os.path.dirname(os.path.dirname(HERE))  # tools/keyprobe/../..
DEFAULT_OUTDIR = os.path.join(tempfile.gettempdir(), "keyprobe-results")


def inside_repo(path):
    """Results carry terminal names and environment values; they must not land in the repository."""
    path, root = os.path.realpath(path), os.path.realpath(REPO_ROOT)
    return path == root or path.startswith(root + os.sep)

# What each app needs; a new terminal is one entry here plus a branch in
# RealBackend.launch (README.md, "Adding a terminal"). `bundle` is what the safety check
# compares the frontmost process against (System Events' `bundle identifier`);
# `activate` False means RealBackend.activate has its own way to raise the window;
# `exe` (Ghostty) marks apps whose windows must be matched to one process by unix id.
APPS = {
    "terminal": dict(label="Terminal.app", bundle="com.apple.Terminal",
                     path="/System/Applications/Utilities/Terminal.app", activate=True),
    "iterm2": dict(label="iTerm2", bundle="com.googlecode.iterm2",
                   path="/Applications/iTerm.app", activate=True),
    "ghostty": dict(label="Ghostty", bundle="com.mitchellh.ghostty",
                    path="/Applications/Ghostty.app", activate=False,
                    exe="Ghostty.app/Contents/MacOS/ghostty"),
}

# macOS key codes (physical keys; the layout decides what character they give).
RETURN, TAB, ESC, DELETE, LEFT = 36, 48, 53, 51, 123
DIGIT_1, DIGIT_2, DIGIT_9, DIGIT_0 = 18, 19, 25, 29
KEYPAD_ENTER = 76
KEY_A, KEY_B, KEY_C, KEY_I, KEY_K, KEY_M = 0, 11, 8, 34, 40, 46
KANA, EISU = 104, 102
COMMA, PERIOD, SEMICOLON = 43, 47, 41
LAYOUTS = {
    # JIS: `[` is where ANSI has `]`, and the yen key exists.
    # `=` has no key of its own on JIS (it is Shift+-; code 24 there is `^`), so ctrl-= is
    # skipped on jis. `,` `.` `;` sit on the same physical keys.
    # The shifted symbols (` ~, 2 @, 6 ^, - _) are other characters on JIS, so those keys
    # are skipped there; `\ |` is the yen key (Shift gives |).
    "jis": dict(lbracket=30, minus=27, slash=44, yen=93, yen_label=None, equal=None,
                backslash=93, grave=None, two=None, six=None, shift_minus=None),
    # ANSI/US: no yen key; Option+\ is the nearest thing that is a key with a character
    # of its own under Option (it types « unless the terminal treats Option as Meta).
    "ansi": dict(lbracket=33, minus=27, slash=44, yen=42, equal=24,
                 backslash=42, grave=50, two=19, six=22, shift_minus=27,
                 yen_label="Option+\\ (a US keyboard has no yen key; types \u00ab unless Option is Meta)"),
}
SPACE = 49
IME_KEYS = {  # (switch on, switch back), each a list of (key code, modifiers)
    "cmd-space": ([(SPACE, ("command",))], [(SPACE, ("command",))]),
    "kana-eisu": ([(KANA, ())], [(EISU, ())]),
}
STEP_GAP = 0.3  # seconds between the steps of one key's sequence
IME_WAIT_S = 2.0          # how long a switch of the input source may take to show
IME_RESTORE_WAIT_S = 2.5  # the same, for putting it back


def detect_layout():
    """jis or ansi from the keyboard's own language (ioreg, read-only); ansi when unknown."""
    try:
        out = subprocess.run(["ioreg", "-c", "AppleHIDKeyboardEventDriverV2", "-r", "-w0"],
                             capture_output=True, text=True, timeout=10).stdout
    except (OSError, subprocess.SubprocessError):
        return "ansi", "ioreg failed"
    langs = sorted(set(re.findall(r'"KeyboardLanguage" = "([^"]*)"', out)))
    if any("japan" in l.lower() or l.upper() == "JIS" for l in langs):
        return "jis", "KeyboardLanguage=" + ",".join(langs)
    return "ansi", ("KeyboardLanguage=" + ",".join(langs)) if langs else "no KeyboardLanguage found"


def input_source():
    """The selected input source as text, or None when it cannot be read."""
    try:
        p = subprocess.run(["defaults", "export", "com.apple.HIToolbox", "-"], capture_output=True, timeout=10)
        d = plistlib.loads(p.stdout)
    except (OSError, subprocess.SubprocessError, plistlib.InvalidFileException, ValueError):
        return None
    srcs = d.get("AppleSelectedInputSources") or []
    return " + ".join(sorted("%s/%s" % (x.get("Bundle ID", ""), x.get("Input Mode", x.get("KeyboardLayout Name", "?")))
                             for x in srcs)) or None


def key_steps(key_id, layout):
    """The key as a list of (key code, modifiers), or None when this layout lacks it."""
    L = LAYOUTS[layout]
    table = {
        "shift-enter": [(RETURN, ("shift",))],
        "enter": [(RETURN, ())],
        "ctrl-enter": [(RETURN, ("control",))],
        "ctrl-b": [(KEY_B, ("control",))],
        "ctrl-c": [(KEY_C, ("control",))],
        "ctrl-[": [(L["lbracket"], ("control",))],
        "ctrl-i": [(KEY_I, ("control",))],
        "ctrl-m": [(KEY_M, ("control",))],
        "ctrl-/": [(L["slash"], ("control",))],
        "ctrl--": [(L["minus"], ("control",))],
        "ctrl-,": [(COMMA, ("control",))],
        "ctrl-.": [(PERIOD, ("control",))],
        "ctrl-;": [(SEMICOLON, ("control",))],
        "ctrl-=": [(L["equal"], ("control",))] if L["equal"] is not None else None,
        "ctrl-shift-/": [(L["slash"], ("control", "shift"))],
        "ctrl-shift-\\": [(L["backslash"], ("control", "shift"))],
        "ctrl-shift-`": [(L["grave"], ("control", "shift"))] if L["grave"] is not None else None,
        "ctrl-1": [(DIGIT_1, ("control",))],
        "ctrl-9": [(DIGIT_9, ("control",))],
        "ctrl-0": [(DIGIT_0, ("control",))],
        "ctrl-shift-2": [(L["two"], ("control", "shift"))] if L["two"] is not None else None,
        "ctrl-shift-6": [(L["six"], ("control", "shift"))] if L["six"] is not None else None,
        "ctrl-shift--": [(L["shift_minus"], ("control", "shift"))] if L["shift_minus"] is not None else None,
        "tab": [(TAB, ())],
        "shift-tab": [(TAB, ("shift",))],
        "ctrl-tab": [(TAB, ("control",))],
        "esc": [(ESC, ())],
        "opt-backspace": [(DELETE, ("option",))],
        "opt-enter": [(RETURN, ("option",))],
        "opt-left": [(LEFT, ("option",))],
        "opt-yen": [(L["yen"], ("option",))] if L["yen"] is not None else None,
        "shift-a": [(KEY_A, ("shift",))],
        "ctrl-2": [(DIGIT_2, ("control",))],
        "ctrl-backspace": [(DELETE, ("control",))],
        "keypad-enter": [(KEYPAD_ENTER, ())],
        # hankaku, henkan, muhenkan and kana-key are keys a Mac keyboard does not
        # have, or, for the Mac's own かな, one that would switch the IME.
        # The typing part of the kana key; the IME switches around it are kana_flow's.
        "kana": [(KEY_K, ()), (KEY_A, ()), (RETURN, ())],
        "shift-enter-final": [(RETURN, ("shift",))],
    }
    return table.get(key_id)


# The check before every key. The window that must carry the token is the one that
# receives the keys, i.e. the process's AXFocusedWindow: with Google Japanese Input in
# Japanese mode Terminal.app's `window 1` was an untitled window that is not the one
# typed into (an IME panel, inferred), so a `window 1` check refuses every key.
# If the focused window cannot be read, the first AXStandardWindow is used, then window
# 1. The refusal lists every window with its subrole, so a mismatch can be diagnosed.
GUARD = """on guard(expBundle, tok, expPid, expUnique)
  tell application "System Events"
    -- Processes are read as parallel lists and picked by position. A specifier that System
    -- Events hands back (`first application process whose ...`) is kept by NAME, so with two
    -- processes called ghostty every later question ("windows of it") is answered by the
    -- first one, whatever unix id was asked for (measured with `open -n -a Ghostty`).
    set pids to unix id of every application process
    set fronts to frontmost of every application process
    set bundles to bundle identifier of every application process
    set fi to 0
    set sameCount to 0
    repeat with i from 1 to count of pids
      if (item i of fronts) is true then set fi to i
      if (item i of bundles) is expBundle then set sameCount to sameCount + 1
    end repeat
    if fi is 0 then error "refused: no process is frontmost"
    if expUnique is 1 and sameCount is not 1 then error "refused: " & sameCount & " processes share the bundle " & expBundle & "; their windows cannot be told apart through System Events"
    set ti to fi
    if expPid is not 0 then
      set ti to 0
      repeat with i from 1 to count of pids
        if (item i of pids) is expPid then set ti to i
      end repeat
      if ti is 0 then error "refused: no process has unix id " & expPid
      if ti is not fi then error "refused: process " & expPid & " is not frontmost; the frontmost is pid " & (item fi of pids) & " (" & (item fi of bundles) & ")"
    end if
    set fp to a reference to application process ti
    set gotPid to unix id of fp
    if expPid is not 0 and gotPid is not expPid then error "refused: asked for unix id " & expPid & " but System Events answered for " & gotPid
    set bid to bundle identifier of fp
    set pname to name of fp
    set wl to ""
    set focTitle to missing value
    set stdTitle to missing value
    set firstTitle to missing value
    try
      set fw to value of attribute "AXFocusedWindow" of fp
      set focTitle to (name of fw) as text
    end try
    try
      repeat with w in (windows of fp)
        set sr to ""
        set tt to ""
        try
          set sr to (subrole of w) as text
        end try
        try
          set tt to (name of w) as text
        end try
        if firstTitle is missing value then set firstTitle to tt
        if stdTitle is missing value and sr is "AXStandardWindow" then set stdTitle to tt
        set wl to wl & "[" & sr & ":" & quote & tt & quote & "]"
      end repeat
    end try
    set how to "focused window"
    set t to focTitle
    if t is missing value then
      set how to "first standard window"
      set t to stdTitle
    end if
    if t is missing value then
      set how to "window 1"
      set t to firstTitle
    end if
    if t is missing value then set t to ""
    set seen to " (process " & pname & " unix id " & gotPid & ", " & how & " " & quote & t & quote & ", windows " & wl & ")"
    if bid is not expBundle then error "refused: frontmost bundle is " & bid & seen & ", expected " & expBundle
    if (unix id of fp) is not gotPid then error "refused: the process list changed while the window was read" & seen
    if t does not contain tok then error "refused: the " & how & " of " & pname & " is titled " & quote & t & quote & ", which lacks the token " & tok & seen
  end tell
end guard
"""


def send_script(steps):
    """AppleScript for one key: every step is preceded by the frontmost check. The third
    argument is a process id (0 = whichever process is frontmost): with one, the check
    is made on that process, which must also be frontmost. The fourth, 1, additionally
    requires that no other process shares the bundle id (Ghostty).
    No steps gives the check alone, which is how the driver probes without typing."""
    body = []
    for n, (code, mods) in enumerate(steps):
        using = " using {%s}" % ", ".join(m + " down" for m in mods) if mods else ""
        if n:
            body.append("  delay %s" % STEP_GAP)
        body.append("  my guard(expBundle, tok, expPid, expUnique)")
        body.append('  tell application "System Events" to key code %d%s' % (code, using))
    if not steps:
        body.append("  my guard(expBundle, tok, expPid, expUnique)")
    return (GUARD + "\non run argv\n  set expBundle to item 1 of argv\n  set tok to item 2 of argv\n"
            "  set expPid to (item 3 of argv) as integer\n  set expUnique to (item 4 of argv) as integer\n"
            + "\n".join(body) + '\n  return "ok"\nend run\n')


def system_key_script(steps):
    """A key sent with no window check. Only for the input-source switch back, which the
    system handles itself before any app sees it, after a switch was seen to work."""
    body = []
    for n, (code, mods) in enumerate(steps):
        using = " using {%s}" % ", ".join(m + " down" for m in mods) if mods else ""
        body.append('  tell application "System Events" to key code %d%s' % (code, using))
    return "on run argv\n" + "\n".join(body) + '\n  return "ok"\nend run\n'


# Read-only: looks for an open menu in the frontmost process. Best effort and unverified
# on a real machine, so it only adds a note; the Esc after a silent key does not depend on it.
MENU_PROBE = """on run argv
  tell application "System Events"
    set fp to first application process whose frontmost is true
    set found to ""
    set probed to 0
    try
      set n to count of menus of fp
      set probed to probed + 1
      if n > 0 then set found to "menu of the process"
    end try
    if found is "" then
      try
        repeat with w in (windows of fp)
          set n to count of menus of w
          if n > 0 then
            set found to "menu in a window"
            exit repeat
          end if
        end repeat
        set probed to probed + 1
      end try
    end if
    if found is "" then
      try
        repeat with mi in (menu bar items of menu bar 1 of fp)
          if (selected of mi) is true then
            set found to "menu bar item " & (name of mi)
            exit repeat
          end if
        end repeat
        set probed to probed + 1
      end try
    end if
    if found is not "" then return "open: " & found
    if probed is 0 then return "unknown"
    return "none seen"
  end tell
end run
"""

PROBE = """tell application "System Events"
  set fp to first application process whose frontmost is true
  return (bundle identifier of fp) & " | " & (name of window 1 of fp)
end tell
"""


def osascript(script, *args, timeout=20):
    p = subprocess.run(["osascript", "-e", script, *args], capture_output=True, text=True, timeout=timeout)
    return p.returncode, p.stdout.strip(), p.stderr.strip()


GHOSTTY_NOTE = """\
Measuring Ghostty: run this driver from Terminal.app or iTerm2, not from a Ghostty window.
The driver asks the RUNNING Ghostty (through its AppleScript dictionary, Ghostty 1.4 or later)
for one new window whose command is the measuring script, with the one-off token as its
title, and raises it. Before every key it checks that Ghostty is the frontmost process, that
it is the only process with its bundle id (System Events cannot tell two apart), that its
unix id is the one keyprobe.py runs under, and that its focused window's title has the token.
Your own Ghostty windows stay open and untouched; a failed check sends nothing.
The terminal you run the driver from needs Automation permission for Ghostty as well
(a prompt appears on first use). The new window closes by itself when the run ends."""

PERMISSION_HELP = """\
System Events refused. Allow the app you run this driver FROM (the terminal where you
typed `python3 keydrive.py`, not the apps being measured):
  1. System Settings > Privacy & Security > Accessibility: switch that app ON
     (add it with + if it is not listed), then quit and reopen that app.
  2. System Settings > Privacy & Security > Automation: under that app, allow
     "System Events" (and "Terminal"/"iTerm2" when asked: they are used to open the
     window). The first run shows these as pop-ups; click Allow.
Then run `python3 keydrive.py --check` again."""


def write_launcher(out, argv):
    """The one command every terminal is given: a script that runs keyprobe.py with its
    stderr in <out>.launch.log (stdout stays the terminal; keyprobe.py needs a tty there)
    and, if it fails, keeps the window open with the error until a key or 60 s. The first
    log line proves the script ran at all. iTerm2's `command` took a bare command line and
    its window closed at once with nothing left to read; a script path has no quoting, no
    `exec` builtin and no PATH to get wrong."""
    path = out + ".launch.sh"
    log = shlex.quote(out + ".launch.log")
    body = f"""#!/bin/bash
LOG={log}
{{
  echo "launcher started $(date) pid $$ tty $(tty 2>&1) bash $BASH_VERSION"
  echo "pwd=$(pwd) PATH=$PATH"
  echo "LANG=$LANG LC_ALL=$LC_ALL TERM=$TERM TERM_PROGRAM=$TERM_PROGRAM"
}} >> "$LOG" 2>&1
cd {shlex.quote(os.path.dirname(out))} 2>> "$LOG"
{shlex.join(argv)} 2>> "$LOG"
rc=$?
echo "keyprobe.py exit status $rc" >> "$LOG"
if [ $rc -ne 0 ]; then
  printf '\n\nkeyprobe.py failed with exit status %s. Log (%s):\n\n' "$rc" "$LOG"
  tail -n 30 "$LOG"
  printf '\nThis window closes after 60 s or a key press.\n'
  read -r -s -n 1 -t 60
fi
exit $rc
"""
    with open(path, "w") as f:
        f.write(body)
    os.chmod(path, 0o755)
    return path


def launch_log_tail(out, lines=12):
    try:
        text = open(out + ".launch.log", errors="replace").read().strip().splitlines()
    except FileNotFoundError:
        return "no launch log: the launcher script never ran (the terminal did not execute the command)"
    return "launch log tail: " + " | ".join(text[-lines:])


class Refused(Exception):
    """A key was not sent, or something that must hold did not; the run stops."""


class RealBackend:
    """The macOS side. Tests substitute a fake with the same methods."""

    input_source = staticmethod(input_source)
    target_pid = 0  # the measuring terminal's own process (Ghostty), checked by the guard
    activate_error = ""

    def check(self):
        code, out, err = osascript(PROBE)
        return (code == 0), (out if code == 0 else err)

    def launch(self, app, token, argv, args):
        """`argv` is the launcher script alone. Terminal types a line into a shell, so there
        it is quoted; iTerm2 and Ghostty get the bare path (the caller has checked it has
        nothing a command-line parser could split)."""
        launcher = argv[0]
        if app == "terminal":
            script = ('on run argv\n tell application "Terminal"\n  activate\n'
                      '  set t to do script (item 1 of argv)\n'
                      '  set custom title of t to (item 2 of argv)\n end tell\nend run\n')
            code, out, err = osascript(script, "exec " + shlex.quote(launcher), token)
        elif app == "iterm2":
            profile = ('profile (item 3 of argv)' if args.iterm_profile else "default profile")
            script = ('on run argv\n tell application "iTerm"\n  activate\n'
                      '  set w to (create window with %s command (item 1 of argv))\n'
                      '  tell current session of w to set name to (item 2 of argv)\n end tell\nend run\n' % profile)
            code, out, err = osascript(script, launcher, token, *([args.iterm_profile] if args.iterm_profile else []))
        elif app == "ghostty":
            # A window in the RUNNING Ghostty, made through its own scripting dictionary
            # (Ghostty 1.4: Ghostty.sdef). Not `open -n`: that starts a second process, and
            # System Events cannot tell two processes of one app apart (see GUARD), so no
            # window check could be trusted. The command runs under the user's own Ghostty
            # config, which is also what should be measured.
            # The application is named literally: with `application id (item 1 of argv)` the
            # script is compiled without Ghostty's terms and `new window` does not parse.
            script = ('on run argv\n tell application id "%s"\n'
                      '  set cfg to new surface configuration from {command:(item 1 of argv), wait after command:false}\n'
                      '  set w to new window with configuration cfg\n end tell\n return "ok"\nend run\n'
                      % APPS["ghostty"]["bundle"])
            code, out, err = osascript(script, launcher)
        else:
            raise ValueError(app)
        return code == 0, err

    def activate(self, app, token):
        """Bring the measuring window to the front. With a known process (Ghostty, where
        several instances share one bundle id) that process is made frontmost and the
        window whose title has the token is raised; otherwise the app is activated."""
        if app == "ghostty":
            # Waits for keyprobe.py's title (an OSC sequence, so it arrives after the handshake),
            # then has Ghostty itself raise that window. The guard still has the last word.
            script = ('on run argv\n set tok to item 1 of argv\n set found to missing value\n'
                      ' tell application id "%s"\n  repeat 24 times\n'
                      '   repeat with w in (windows)\n    set t to ""\n    try\n     set t to (name of w) as text\n    end try\n'
                      '    if t contains tok then\n     set found to w\n     exit repeat\n    end if\n   end repeat\n'
                      '   if found is not missing value then exit repeat\n   delay 0.25\n  end repeat\n'
                      '  if found is missing value then\n   set names to ""\n   repeat with w in (windows)\n'
                      '    set names to names & "[" & (name of w) & "]"\n   end repeat\n'
                      '   error "no Ghostty window is titled with the token; Ghostty reports windows " & names\n  end if\n'
                      '  activate window found\n end tell\n return "ok"\nend run\n') % APPS[app]["bundle"]
            code, out, err = osascript(script, token, timeout=40)
            self.activate_error = err
            return code == 0
        if not APPS[app]["activate"]:
            return True
        code, out, err = osascript('on run argv\n tell application id (item 1 of argv) to activate\nend run\n',
                                   APPS[app]["bundle"])
        return code == 0

    def send(self, app, token, key_id, steps):
        """Guarded: "ok", or "failed: <why>" with the observed bundle and title."""
        code, out, err = osascript(send_script(steps), APPS[app]["bundle"], token, str(self.target_pid),
                                   "1" if "exe" in APPS[app] else "0", timeout=30)
        return out if code == 0 and out == "ok" else ("failed: " + (err or out))

    def menu_state(self):
        code, out, err = osascript(MENU_PROBE, timeout=20)
        return out if code == 0 else "unknown"

    def send_system(self, steps):
        code, out, err = osascript(system_key_script(steps), timeout=30)
        return out if code == 0 and out == "ok" else ("failed: " + (err or out))


def process_table():
    """{pid: (ppid, command)} from ps."""
    out = subprocess.run(["ps", "-axo", "pid=,ppid=,command="], capture_output=True, text=True, timeout=10).stdout
    table = {}
    for line in out.splitlines():
        parts = line.split(None, 2)
        if len(parts) == 3 and parts[0].isdigit() and parts[1].isdigit():
            table[int(parts[0])] = (int(parts[1]), parts[2])
    return table


def find_instance_pid(pid, marker, table=None):
    """The ancestor of `pid` whose command contains `marker` (the terminal app's main
    executable): the process that owns the window keyprobe.py runs in; the guard then
    requires System Events to report that same unix id."""
    table = process_table() if table is None else table
    for _ in range(16):
        if pid not in table:
            return None
        ppid, command = table[pid]
        if marker in command:
            return pid
        pid = ppid
    return None


def read_sync(path, seen):
    """Complete lines of the handshake file beyond the first `seen`."""
    try:
        text = open(path).read()
    except FileNotFoundError:
        return []
    lines = text.split("\n")[:-1]  # the last element is a partial line or empty
    return lines[seen:]


def wait_line(path, seen, accept, timeout):
    """Wait for a handshake line `accept` likes; return (line, new `seen`) or (None, seen)."""
    end = time.monotonic() + timeout
    while time.monotonic() < end:
        new = read_sync(path, seen)
        for i, line in enumerate(new):
            if accept(line):
                return line, seen + i + 1
        if new:
            seen += len(new)
        time.sleep(0.1)
    return None, seen


def write_atomic(path, text):
    with open(path + ".tmp", "w") as f:
        f.write(text)
    os.replace(path + ".tmp", path)


def poll_source(backend, want, timeout, sleep):
    """Read the input source until want(value) holds; returns the last value read."""
    end = time.monotonic() + timeout
    while True:
        v = backend.input_source()
        if want(v) or time.monotonic() >= end:
            return v
        sleep(0.15)


def settle_after_none(app, token, backend, say, key_id):
    """A key that sent nothing may have opened a menu (Ctrl+Enter does in Terminal.app)
    that would swallow the next key. Look for one (a note only), then press Esc, guarded:
    keyprobe.py is not reading now and flushes before it asks for the next key, so the
    Esc cannot be taken for that key. Returns the note for the results table, or ""."""
    menu = backend.menu_state()
    r = backend.send(app, token, "esc-after-" + key_id, [(ESC, ())])
    if r != "ok":
        raise Refused("after %s sent nothing: %s" % (key_id, r))
    if menu.startswith("open"):
        say("  %s opened a menu (%s); closed with Esc" % (key_id, menu))
        return "opened a menu (%s), closed with Esc" % menu[len("open: "):]
    return ""


def kana_flow(app, token, backend, args, say, sleep, ime):
    """The kana key. Returns None when it was typed, else the reason it was skipped.
    The input source is back to what it was before this returns, or Refused is raised
    after trying; it is never left in the other mode without saying so."""
    if args.ime_toggle == "none":
        return "ime-toggle-disabled"
    on_steps, off_steps = IME_KEYS[args.ime_toggle]
    before = backend.input_source()
    ime["before"] = before
    if before is None:
        return "ime-state-unreadable"
    if re.search(r"japanese|hiragana|katakana|kana", before.rsplit("/", 1)[-1], re.I):
        # Switching from Japanese mode would land in Roman mode and type k, a, Return there.
        return "ime-not-roman-at-start"
    r = backend.send(app, token, "ime-on", on_steps)
    if r != "ok":
        raise Refused(r)
    sleep(0.5)
    after = poll_source(backend, lambda v: v != before, IME_WAIT_S, sleep)
    ime["after_switch"] = after
    if after == before:
        # A switch can show up late; look once more before calling it failed.
        sleep(1.0)
        after = backend.input_source()
        ime["after_switch_late"] = after
    if after == before or after is None:
        r = backend.send(app, token, "probe", [])  # did the toggle open something instead (Spotlight)?
        if r != "ok":
            raise Refused("the %s key did not change the input source and %s" % (args.ime_toggle, r))
        return "ime-switch-failed"
    try:
        for steps in key_steps("kana", args.layout):
            sleep(STEP_GAP)
            r = backend.send(app, token, "kana", [steps])
            if r != "ok":
                raise Refused(r)
    finally:
        r = backend.send_system(off_steps)
        restored = poll_source(backend, lambda v: v == before, IME_RESTORE_WAIT_S, sleep)
        if restored != before:
            r = backend.send_system(off_steps)  # the one retry
            restored = poll_source(backend, lambda v: v == before, IME_RESTORE_WAIT_S, sleep)
        ime["after_restore"] = restored
        if restored != before:
            say("WARNING: the input source is %s, it was %s. Switch it back yourself (%s)."
                % (restored, before, args.ime_toggle))
    if restored != before:
        raise Refused("could not put the input source back (now %s, was %s)" % (restored, before))
    return None


def run_app(app, backend, args, outdir, say=print, sleep=time.sleep):
    """Run one app. Returns (ok, message)."""
    info = APPS[app]
    token = "keydrive-%08x" % random.getrandbits(32)
    stamp = time.strftime("%Y%m%d-%H%M%S")
    out = os.path.join(outdir, "%s-%s.json" % (app, stamp))
    sync = out + ".sync"
    abort = out + ".abort"
    skip = out + ".skip"
    settled = out + ".settled"
    argv = [sys.executable, KEYPROBE, "--auto", "--out", out, "--sync", sync, "--title", token,
            "--phases", args.phases, "--keys", args.keys, "--kitty-flags", str(args.kitty_flags), "--key-timeout", str(args.key_timeout),
            "--retries", str(args.retries), "--settle-timeout", str(args.settle_timeout)]
    if LAYOUTS[args.layout]["yen_label"]:
        argv += ["--yen-label", LAYOUTS[args.layout]["yen_label"]]
    os.makedirs(outdir, exist_ok=True)
    key_log = []
    ime = {"toggle": args.ime_toggle, "at_start": backend.input_source()}
    state = {"sent": 0}

    def stop(reason):
        """Stop the run: the abort file carries the reason for keyprobe and for the log."""
        write_atomic(abort, reason + "\n")
        say("ABORT: " + reason)
        return False, "ABORTED: " + reason

    def finish(result):
        end = backend.input_source()
        ime["at_end"] = end
        if ime["at_start"] is not None and end != ime["at_start"]:
            say("WARNING: the input source is %s but it was %s when the run began. Switch it back "
                "yourself (%s)." % (end, ime["at_start"], args.ime_toggle))
            result = (False, result[1] + " | input source NOT restored")
        if os.path.exists(abort) and not os.path.exists(out):
            # keyprobe.py notices the abort file at its next key and then writes the results.
            wait_line(sync, 0, lambda l: l in ("done", "aborted"), args.key_timeout * 3 + 5)
        if os.path.exists(out):
            try:
                doc = json.load(open(out))
                doc["driver"] = dict(app=app, bundle=info["bundle"], layout=args.layout, phases=args.phases,
                                     iterm_profile=args.iterm_profile,
                                     keys_sent=state["sent"], time=stamp, ime=ime, key_log=key_log,
                                     instance_pid=getattr(backend, "target_pid", 0) or None,
                                     key_delay=args.key_delay, retries=args.retries, abort_reason=result[1] if not result[0] else None)
                with open(out, "w") as f:
                    json.dump(doc, f, ensure_ascii=False, indent=2)
                    f.write("\n")
            except (ValueError, OSError):
                pass
        return result

    launcher = write_launcher(out, argv)
    if re.search(r"[^A-Za-z0-9_./@%+=:,-]", launcher):
        return finish((False, "the output path %s has characters a terminal's command line may split; "
                              "use --outdir with a plain path" % launcher))
    ok, err = backend.launch(app, token, [launcher], args)
    if not ok:
        return finish((False, "could not open a %s window: %s" % (info["label"], err)))
    say("%s: window opened (title token %s); waiting for keyprobe.py..." % (info["label"], token))
    line, seen = wait_line(sync, 0, lambda l: l.startswith("hello " + token), 25)
    if line is None:
        return finish(stop("no handshake from keyprobe.py within 25 s; nothing was sent. " + launch_log_tail(out)))
    sleep(0.8)
    if "exe" in info:
        # Find the process keyprobe.py runs under and make every check, and the raise,
        # about that one; the guard also refuses when other processes share the bundle id.
        pid = find_instance_pid(int(line.split()[2]), info["exe"], table=getattr(backend, "process_table", process_table)())
        if pid is None:
            return finish(stop("could not find the %s process that owns the measuring window; nothing was sent"
                               % info["label"]))
        backend.target_pid = pid
        say("%s: measuring window belongs to process %d" % (info["label"], pid))
    if not backend.activate(app, token):
        return finish(stop("could not bring the %s window to the front; nothing was sent. %s"
                           % (info["label"], getattr(backend, "activate_error", ""))))
    sleep(0.5)
    if "exe" in info:
        # Nothing is typed until the guard alone (no key) has passed: the raise is asynchronous.
        why = ""
        for _ in range(8):
            why = backend.send(app, token, "probe", [])
            if why == "ok":
                break
            sleep(0.4)
        if why != "ok":
            return finish(stop("the %s window with the token never became the focused one; nothing was sent. %s"
                               % (info["label"], why)))
    try:
        while True:
            line, seen = wait_line(sync, seen, lambda l: l.split(" ", 1)[0] in ("ready", "none", "done", "aborted"),
                                   args.key_timeout * 3 + 15)
            t_seen = time.time()
            if line is None:
                return finish(stop("keyprobe.py stopped answering after %d keys" % state["sent"]))
            parts = line.split()
            if parts[0] in ("done", "aborted"):
                break
            phase, index, key_id = parts[1], parts[2], parts[3]
            if parts[0] == "none":
                note = settle_after_none(app, token, backend, say, key_id)
                key_log.append({"phase": phase, "id": key_id, "none": True, "settle_note": note})
                write_atomic(settled, note)
                continue
            kv = dict(p.split("=", 1) for p in parts[4:] if "=" in p)
            entry = {"phase": phase, "id": key_id, "attempt": int(kv.get("attempt", 1)),
                     "t_ready": float(kv["t"]) if "t" in kv else None, "t_seen": round(t_seen, 3)}
            key_log.append(entry)
            if key_id == "kana":
                reason = kana_flow(app, token, backend, args, say, sleep, ime)
                entry["kana"] = reason or "typed"
                if reason:
                    write_atomic(skip, "%s %s %s" % (phase, index, reason))
                    say("  kana skipped: " + reason)
                else:
                    state["sent"] += 1
                    say("  sent kana (%s %s)" % (phase, index))
                continue
            steps = key_steps(key_id, args.layout)
            if steps is None:
                write_atomic(skip, "%s %s not-on-layout-%s" % (phase, index, args.layout))
                say("  %s %s: no such key on layout %s, not sent" % (phase, key_id, args.layout))
                continue
            sleep(args.key_delay)
            entry["t_send_start"] = round(time.time(), 3)
            result = backend.send(app, token, key_id, steps)
            entry["t_send_end"] = round(time.time(), 3)
            entry["osascript_s"] = round(entry["t_send_end"] - entry["t_send_start"], 3)
            entry["result"] = result
            if result != "ok":
                return finish(stop("before %s %s: %s. No further key was sent." % (phase, key_id, result)))
            state["sent"] += 1
            say("  sent %-18s (%s %s, attempt %d, %.2fs)" % (key_id, phase, index, entry["attempt"], entry["osascript_s"]))
    except Refused as e:
        return finish(stop(str(e)))
    if not os.path.exists(out):
        return finish((False, "keyprobe.py finished but wrote no results file"))
    result = finish((True, "results: %s (+ .table.txt)" % out))
    doc = json.load(open(out))
    say(open(out + ".table.txt").read())
    return (doc["complete"] and result[0]), result[1]


def key_table(layout, ime_toggle, keys="all"):
    """The dry-run table: key id, the codes, for this layout."""
    sys.path.insert(0, HERE)
    import keyprobe
    chosen = keyprobe.parse_keys(keys)
    rows = []
    # With a selection keyprobe.py skips the closing Shift+Enter check as well.
    every = keyprobe.KEYS + [(keyprobe.FINAL_ID, keyprobe.FINAL_KEY, 0, 1)]
    for key_id, label, _, _ in (every if chosen is None else chosen):
        if key_id == "opt-yen" and LAYOUTS[layout]["yen_label"]:
            label = LAYOUTS[layout]["yen_label"]
        steps = key_steps(key_id, layout)
        if key_id == "kana":
            if ime_toggle == "none":
                desc = "SKIPPED (--ime-toggle none)"
            else:
                on, off = IME_KEYS[ime_toggle]
                desc = ("switch in %s, type %s, switch back %s; skipped as ime-switch-failed if the input source "
                        "does not change" % (fmt_steps(on), fmt_steps(steps, " then "), fmt_steps(off)))
        elif steps is None:
            desc = "NOT ON THIS LAYOUT (skipped)"
        else:
            desc = fmt_steps(steps, " then ")
        rows.append((key_id, label, desc))
    return rows


def fmt_steps(steps, sep=" "):
    return sep.join("code %d%s" % (c, (" + " + "+".join(m)) if m else "") for c, m in steps)


def main():
    ap = argparse.ArgumentParser(description="Drive keyprobe.py in a terminal app with real key events.",
                                 epilog=GHOSTTY_NOTE + "\n\n" + PERMISSION_HELP, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--app", default="", help="terminal, iterm2, ghostty, or all (the installed ones in turn)")
    ap.add_argument("--layout", choices=sorted(LAYOUTS) + ["auto"], default="auto",
                    help="physical keyboard; auto reads it from ioreg (US/other: ansi, Japanese: jis)")
    ap.add_argument("--ime-toggle", choices=["cmd-space", "kana-eisu", "none"], default="cmd-space",
                    help="how the kana key switches the input source on and back (default cmd-space)")
    ap.add_argument("--phases", default="baseline,mok1", help="passed to keyprobe.py (default baseline,mok1)")
    ap.add_argument("--keys", default="all",
                    help="`all` or comma separated key ids, passed to keyprobe.py (see its --help); "
                         "re-measure one key after a change, or probe a new terminal on a few")
    ap.add_argument("--kitty-flags", type=int, default=1)
    ap.add_argument("--key-timeout", type=float, default=3.0, help="seconds keyprobe.py waits per key")
    ap.add_argument("--retries", type=int, default=0,
                    help="how often keyprobe.py asks again for a key that sent nothing (default 0: a key that opens "
                         "a menu must not be pressed twice)")
    ap.add_argument("--settle-timeout", type=float, default=6.0, help="how long keyprobe.py waits for the cleanup after a silent key")
    ap.add_argument("--key-delay", type=float, default=0.2, help="seconds between seeing `ready` and sending the key")
    ap.add_argument("--outdir", default=DEFAULT_OUTDIR,
                    help="where results go (default: keyprobe-results/ under the system temp directory); a directory inside the repository is refused")
    ap.add_argument("--countdown", type=int, default=5)
    ap.add_argument("--iterm-profile", default="", help="open the iTerm2 window with this profile (not created here)")
    ap.add_argument("--check", action="store_true", help="only test the System Events permissions; sends no key")
    ap.add_argument("--dry-run", action="store_true", help="print the plan; open nothing, send nothing")
    args = ap.parse_args()

    if inside_repo(args.outdir):
        ap.error("--outdir %s is inside the repository; results must stay outside it" % args.outdir)
    detected = None
    if args.layout == "auto":
        args.layout, why = detect_layout()
        detected = "layout %s (auto: %s)" % (args.layout, why)
    backend = RealBackend()
    if args.check or (not args.dry_run and args.app):
        ok, text = backend.check()
        if not ok:
            print("permission check failed: %s\n\n%s" % (text, PERMISSION_HELP))
            return 2
        print("System Events answered (frontmost: %s). No key was sent." % text)
        if args.check:
            # The guard's own view of the frontmost window: the right bundle (the app this runs
            # from) with an impossible token, so the refusal comes from the window check.
            bundle = text.split(" | ", 1)[0]
            code, out, err = osascript(send_script([]), bundle, "no-such-token", "0", "0")
            print("guard self-test: the frontmost bundle matches, the token cannot, so a refusal from the "
                  "WINDOW check is the expected result and shows which window it used:\n  %s" % (err or out))
            print("menu probe: %s" % backend.menu_state())
            return 0
    if not args.app:
        ap.error("--app is required (terminal, iterm2, ghostty or all)")
    names = [k for k in APPS if os.path.exists(APPS[k]["path"])] if args.app == "all" else [args.app]
    for n in names:
        if n not in APPS:
            ap.error("unknown app %r; choose from %s or all" % (n, ", ".join(APPS)))
        if not os.path.exists(APPS[n]["path"]):
            print("%s is not installed at %s" % (APPS[n]["label"], APPS[n]["path"]))
            return 2
    print("%s; input source now: %s; kana switch: %s" % (detected or "layout %s" % args.layout, input_source(), args.ime_toggle))
    if "ghostty" in names:
        print("\n" + GHOSTTY_NOTE + "\n")
        if os.environ.get("TERM_PROGRAM") == "ghostty":
            print("WARNING: this driver is running inside Ghostty (TERM_PROGRAM=ghostty).\n")
    if args.dry_run:
        print("would run, in order: %s (phases %s, retries %d)" % (", ".join(APPS[n]["label"] for n in names), args.phases, args.retries))
        for key_id, label, desc in key_table(args.layout, args.ime_toggle, args.keys):
            print("  %-18s %-60s %s" % (key_id, label[:60], desc))
        print("\nthe AppleScript for Shift+Enter:\n" + send_script(key_steps("shift-enter", args.layout)))
        return 0

    print("Starting in %d s. Do NOT touch the keyboard or mouse until it says it has finished"
          " (about 2-3 minutes per app). Ctrl+C here aborts." % args.countdown)
    try:
        for n in range(args.countdown, 0, -1):
            print("  %d..." % n, flush=True)
            time.sleep(1)
        status = 0
        for i, n in enumerate(names):
            if i:
                time.sleep(3)
            ok, msg = run_app(n, backend, args, args.outdir)
            print("%s: %s -- %s" % (APPS[n]["label"], "complete" if ok else "NOT complete", msg))
            status = status or (0 if ok else 1)
            if not ok and msg.startswith("ABORTED"):
                return 3
        print("finished; you can use the keyboard again.")
        return status
    except KeyboardInterrupt:
        print("\ninterrupted: no more keys will be sent (any keyprobe window ends by itself on its timeouts).")
        return 130


if __name__ == "__main__":
    sys.exit(main())
