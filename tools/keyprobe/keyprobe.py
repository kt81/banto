#!/usr/bin/env python3
"""Measure what a terminal sends for a list of keys under each keyboard protocol.

Run it directly in a terminal tab, outside banto, in each terminal you want to
compare (Ghostty, Terminal.app, iTerm2):

    python3 keyprobe.py                         # phases baseline,mok1
    python3 keyprobe.py --phases baseline,kitty,mok1,mok2
    python3 keyprobe.py --phases mok1 --kitty-flags 5

Phases (--phases, comma separated, run in the order given; default baseline,mok1):
  baseline  no keyboard protocol requested
  kitty     kitty keyboard protocol: push flags N (`CSI > N u`, default 1), pop `CSI < u`
  mok1      xterm modifyOtherKeys level 1: `CSI > 4 ; 1 m`, reset `CSI > 4 ; 0 m`
  mok2      xterm modifyOtherKeys level 2: `CSI > 4 ; 2 m`, reset `CSI > 4 ; 0 m`

Before the phases it asks the terminal: `CSI ? u` (kitty flags), `CSI ? 4 m`
(modifyOtherKeys level), `CSI > 0 q` (name and version), then `CSI c` (primary DA),
which every terminal answers, so a missing kitty reply can be told from no reply.
After the last phase it asks for Shift+Enter once more, with every request reset, to
confirm it is a bare CR again.

Only some keys: `--keys kana` (or a comma separated list of key ids, see --help) asks for
just those, for each phase, and skips the final Shift+Enter check. The kana key needs a
person: `keyprobe.py --phases baseline,mok1 --keys kana` in the terminal under test, switch
the IME on, type か, press Enter, then switch it off and press Enter, once per phase.

Per key: type the key; `s` skips it (use it when the terminal swallows the key and
nothing arrives), `q` quits. Ctrl+C and Esc are keys here, not quit keys: the tty is in
raw mode with ISIG and ICRNL off (the script prints that it checked), so Ctrl+C arrives
as the byte 03 and nobody gets a SIGINT. Everything is restored on the way out (`q`,
a killed process, an error): the kitty flags pushed are popped with `CSI < u`,
modifyOtherKeys goes back to 0 with `CSI > 4 ; 0 m`, and the tty settings return.

Unattended mode, for keydrive.py (the driver that types real key events through System
Events): `--auto --out FILE --title TOKEN`. No prompt is shown. For each key it flushes
the input, appends `ready <phase> <index> <key id>` to FILE.sync, and records whatever
bytes arrive within --key-timeout seconds, or "none". The driver sends the key only
after that line. FILE gets the results as JSON and FILE.table.txt the same RESULTS
table. An empty FILE.abort file stops the run at the next key. When a key sends
nothing it can be asked for again (--retries, default 0) and every attempt is logged with
the time `ready` was written, the time the first byte came, and whatever bytes had
arrived before the input was flushed: that tells a late key from a dropped one. The
driver can drop a key it cannot send by writing `<phase> <index> <reason>` to FILE.skip
(atomically);
the key is then recorded as skipped with that reason.

A key that sent nothing may have left something open in the terminal (Ctrl+Enter opens
Terminal.app's context menu, which then swallowed the next keys). So after the last
attempt at a key keyprobe.py writes `none <phase> <index> <key id>` to the handshake file
and waits up to --settle-timeout seconds for FILE.settled, which the driver writes once
it has cleaned up; the file's text becomes the key's note. The next `ready` flushes the
input, so anything the cleanup typed is gone before the next key is asked for.

Terminal.app: what Option sends depends on Profile > Keyboard > "Use Option as Meta
key"; note whether it was on. Nothing is written to a file; copy the table printed at
the end.
"""

import argparse
import json
import os
import re
import select
import signal
import sys
import termios
import time
import tty

CSI = b"\x1b["
# (id the driver keys on, label shown to the user, quiet time that ends the key's
# bytes in seconds, multiplier of --key-timeout in --auto mode).
KEYS = [
    ("shift-enter", "Shift+Enter", 0.08, 1),
    ("enter", "Enter", 0.08, 1),
    ("ctrl-enter", "Ctrl+Enter", 0.08, 1),
    ("ctrl-b", "Ctrl+B", 0.08, 1),
    ("ctrl-c", "Ctrl+C", 0.08, 1),
    ("ctrl-[", "Ctrl+[", 0.08, 1),
    ("ctrl-i", "Ctrl+I", 0.08, 1),
    ("ctrl-m", "Ctrl+M", 0.08, 1),
    ("ctrl-/", "Ctrl+/", 0.08, 1),
    ("ctrl--", "Ctrl+-", 0.08, 1),
    ("ctrl-,", "Ctrl+,", 0.08, 1),
    ("ctrl-.", "Ctrl+.", 0.08, 1),
    ("ctrl-;", "Ctrl+;", 0.08, 1),
    ("ctrl-=", "Ctrl+=", 0.08, 1),
    ("ctrl-shift-/", "Ctrl+Shift+/ (?)", 0.08, 1),
    ("ctrl-shift-\\", "Ctrl+Shift+\\ (|)", 0.08, 1),
    ("ctrl-shift-`", "Ctrl+Shift+` (~)", 0.08, 1),
    ("ctrl-1", "Ctrl+1", 0.08, 1),
    ("ctrl-9", "Ctrl+9", 0.08, 1),
    ("ctrl-0", "Ctrl+0", 0.08, 1),
    ("ctrl-shift-2", "Ctrl+Shift+2 (@)", 0.08, 1),
    ("ctrl-shift-6", "Ctrl+Shift+6 (^)", 0.08, 1),
    ("ctrl-shift--", "Ctrl+Shift+- (_)", 0.08, 1),
    ("tab", "Tab", 0.08, 1),
    ("shift-tab", "Shift+Tab", 0.08, 1),
    ("ctrl-tab", "Ctrl+Tab", 0.08, 1),
    ("esc", "Esc", 0.08, 1),
    ("opt-backspace", "Option+Backspace", 0.08, 1),
    ("opt-enter", "Option+Enter", 0.08, 1),
    ("opt-left", "Option+Left (the left arrow)", 0.08, 1),
    ("opt-yen", "Option+¥ (gives a backslash on a JIS keyboard)", 0.08, 1),  # see --yen-label
    ("shift-a", "Shift+A", 0.08, 1),
    ("ctrl-2", "Ctrl+2", 0.08, 1),
    ("ctrl-backspace", "Ctrl+Backspace", 0.08, 1),
    ("keypad-enter", "keypad Enter", 0.08, 1),
    # The Japanese keys of a Windows keyboard. One that sends nothing is skipped with `s`.
    ("hankaku", "Hankaku/Zenkaku (半角/全角)", 0.08, 1),
    ("henkan", "Henkan (変換)", 0.08, 1),
    ("muhenkan", "Muhenkan (無変換)", 0.08, 1),
    ("kana-key", "Kana key (カタカナ/ひらがな)", 0.08, 1),
    # The IME holds the text back until it is committed, and a commit can arrive in
    # two writes, so this key waits longer for the tail. Turn the IME off again after.
    ("kana", "kana commit (IME on, type か, Enter)", 0.6, 3),
]
FINAL_ID = "shift-enter-final"
FINAL_KEY = "Shift+Enter, once more (every request reset: expect a bare CR)"
MOK_OFF = CSI + b">4;0m"
PHASES = ["baseline", "kitty", "mok1", "mok2"]
REPLY_TIMEOUT = 1.5


class Quit(Exception):
    pass


class Auto:
    """Unattended-mode state; `on` is False for the manual run."""

    on = False
    key_timeout = 3.0
    sync_fd = None
    abort_path = None
    token = ""
    query_raw = b""
    retries = 0
    skip_path = None
    settle_path = None
    settle_timeout = 6.0


def sync(line):
    if Auto.sync_fd is not None:
        os.write(Auto.sync_fd, (line + "\n").encode())


def say(text):
    """Raw mode turns off output post-processing, so a newline must be CR LF."""
    os.write(1, text.replace("\r\n", "\n").replace("\n", "\r\n").encode("utf-8", "replace"))


def send(data):
    os.write(1, data)


def drain(quiet):
    """Read until the input has been quiet for `quiet` seconds."""
    out = b""
    while select.select([0], [], [], quiet)[0]:
        chunk = os.read(0, 256)
        if not chunk:
            break
        out += chunk
    return out


def ask_terminal():
    """Send the queries and return the printable summary."""
    send(CSI + b"?u" + CSI + b"?4m" + CSI + b">0q" + CSI + b"c")
    buf = b""
    got_da1 = False
    while True:
        wait = 0.15 if got_da1 else REPLY_TIMEOUT
        if not select.select([0], [], [], wait)[0]:
            break
        chunk = os.read(0, 256)
        if not chunk:
            break
        buf += chunk
        if re.search(rb"\x1b\[\?[0-9;]*c", buf):
            got_da1 = True
    Auto.query_raw = buf
    lines = ["raw reply: %r" % (buf,) if buf else "raw reply: none within %.1f s" % REPLY_TIMEOUT]
    kitty = re.search(rb"\x1b\[\?(\d+)u", buf)
    if kitty:
        lines.append("kitty keyboard protocol: supported, current flags = %s" % kitty.group(1).decode())
    elif got_da1:
        lines.append("kitty keyboard protocol: no reply to `CSI ? u` although DA1 answered (unsupported)")
    else:
        lines.append("kitty keyboard protocol: unknown (the terminal answered nothing at all)")
    mod = re.search(rb"\x1b\[>4;(\d+)m", buf)
    lines.append("modifyOtherKeys level: %s" % (mod.group(1).decode() if mod else "no reply"))
    ver = re.search(rb"\x1bP>\|(.*?)\x1b\\", buf, re.S)
    lines.append("XTVERSION: %s" % (ver.group(1).decode("utf-8", "replace") if ver else "no reply"))
    da1 = re.search(rb"\x1b\[\?[0-9;]*c", buf)
    lines.append("primary DA: %s" % (repr(da1.group(0))[2:-1] if da1 else "no reply"))
    return "\n".join("  " + l for l in lines)


KANA_HELP = ("switch the IME ON, type か (k a), press Enter to commit it.\r\n"
             "     (Then switch the IME OFF again; the next prompt waits for that.)")


def capture(key_id, label, quiet, phase, index, timeout_mult):
    """Returns (bytes or None, meta). meta["status"] is bytes, none or skipped."""
    if Auto.on:
        return capture_auto(key_id, label, quiet, phase, index, timeout_mult)
    if key_id == "kana":
        say("\n  kana: " + KANA_HELP)
    say("\n  press %s   (s = skip, q = quit): " % label)
    first = os.read(0, 256)
    if not first:
        raise Quit
    buf = first + drain(quiet)
    if buf == b"q":
        raise Quit
    if buf == b"s":
        say("skipped")
        return None, {"status": "skipped", "reason": "skipped by the user"}
    say("%r  hex=%s" % (buf, buf.hex(" ")))
    if key_id == "kana":
        say("\n  now switch the IME OFF, then press Enter: ")
        while True:
            more = os.read(0, 256)
            if not more:
                raise Quit
            if b"\r" in more or b"\n" in more:
                break
        drain(0.2)
    return buf, {"status": "bytes"}


def take_skip(phase, index):
    """The driver's reason for not sending this key, once, or None. The file reads
    `<phase> <index> <reason>`: one written for a key that has already timed out must
    not skip the next one, so a line for another key is dropped unread."""
    try:
        with open(Auto.skip_path) as f:
            text = f.read().strip()
        os.unlink(Auto.skip_path)
    except FileNotFoundError:
        return None
    head, _, reason = text.partition(" ")
    idx, _, reason = reason.partition(" ")
    if head != phase or idx != str(index):
        return None
    return reason or "skipped by the driver"


def wait_settled():
    """The driver's note, once it signals it is done, or "" after --settle-timeout."""
    end = time.monotonic() + Auto.settle_timeout
    while time.monotonic() < end:
        try:
            with open(Auto.settle_path) as f:
                note = f.read().strip()
            os.unlink(Auto.settle_path)
            return note
        except FileNotFoundError:
            time.sleep(0.05)
    return ""


def capture_auto(key_id, label, quiet, phase, index, timeout_mult):
    log = []
    for attempt in range(1, 2 + (Auto.retries if timeout_mult == 1 else 0)):
        if os.path.exists(Auto.abort_path):
            raise Quit
        # Bytes that arrived before this key was asked for would be taken for it;
        # read them out (so the log shows them) before the flush clears the rest.
        flushed = drain(0)
        termios.tcflush(0, termios.TCIFLUSH)
        say("\n  [%s %d] waiting for %s%s: " % (phase, index, label, " (attempt %d)" % attempt if attempt > 1 else ""))
        t_ready = time.time()
        sync("ready %s %d %s attempt=%d t=%.3f" % (phase, index, key_id, attempt, t_ready))
        end = time.monotonic() + Auto.key_timeout * timeout_mult
        got = False
        while True:
            left = end - time.monotonic()
            if left <= 0:
                break
            if select.select([0], [], [], min(left, 0.05))[0]:
                got = True
                break
            reason = take_skip(phase, index)
            if reason is not None:
                say("skipped: " + reason)
                return None, {"status": "skipped", "reason": reason, "attempt_log": log}
        entry = {"attempt": attempt, "t_ready": round(t_ready, 3), "flushed_hex": flushed.hex(" ")}
        if not got:
            say("none")
            entry["status"] = "none"
            log.append(entry)
            continue
        t_first = time.time()
        first = os.read(0, 256)
        if not first:
            raise Quit
        buf = first + drain(quiet)
        say("%r  hex=%s" % (buf, buf.hex(" ")))
        entry.update(status="bytes", t_first_byte=round(t_first, 3), latency_s=round(t_first - t_ready, 3))
        log.append(entry)
        return buf, {"status": "bytes", "attempts": attempt, "attempt_log": log}
    sync("none %s %d %s" % (phase, index, key_id))
    note = wait_settled()
    say("   (settled%s)" % (": " + note if note else ""))
    meta = {"status": "none", "attempts": len(log), "attempt_log": log}
    if note:
        meta["note"] = note
    return None, meta


def run_phase(phase, title, enter, leave, results, undo, keys=None):
    """`undo` holds what is still to be sent to put the terminal back: the leave
    bytes go in before the enter bytes are sent, and come out only once they have
    been sent, so an exception in between leaves them for the final restore."""
    say("\n\n== %s ==" % title)
    sync("phase %s" % phase)
    undo.append(leave)
    send(enter)
    for index, (key_id, label, quiet, mult) in enumerate(KEYS if keys is None else keys):
        buf, meta = capture(key_id, label, quiet, phase, index, mult)
        results.append((phase, title, key_id, label, buf, meta))
    send(undo.pop())
    drain(0.05)


def parse_keys(text):
    """`all`, or a comma separated list of key ids: only those keys are asked for."""
    if text.strip() == "all":
        return None
    ids = [k.strip() for k in text.split(",") if k.strip()]
    known = [k[0] for k in KEYS]
    bad = [k for k in ids if k not in known]
    if bad or not ids:
        sys.exit("--keys takes `all` or a comma separated list of: %s (got %r)" % (", ".join(known), text))
    return [k for k in KEYS if k[0] in ids]


def parse_phases(text):
    names = [p.strip() for p in text.split(",") if p.strip()]
    bad = [p for p in names if p not in PHASES]
    if bad or not names:
        sys.exit("--phases takes a comma separated list of %s, got %r" % (", ".join(PHASES), text))
    return names


def table_text(results):
    out = ["RESULTS (copy from here):",
           "TERM_PROGRAM=%s %s" % (os.environ.get("TERM_PROGRAM"), os.environ.get("TERM_PROGRAM_VERSION", ""))]
    for phase, title, key_id, label, buf, meta in results:
        if buf is not None:
            shown = "%r  hex=%s" % (buf, buf.hex(" "))
        elif meta["status"] == "skipped":
            shown = "skipped (%s)" % meta.get("reason", "")
        else:
            shown = "none" + (" (%s)" % meta["note"] if meta.get("note") else "")
        out.append("  %-28s %-62s %s" % (title.split(" (")[0], label, shown))
    return "\n".join(out) + "\n"


def write_outputs(path, results, phases, complete, note):
    doc = {
        "term": os.environ.get("TERM"),
        "term_program": os.environ.get("TERM_PROGRAM"),
        "term_program_version": os.environ.get("TERM_PROGRAM_VERSION"),
        "lc_terminal": os.environ.get("LC_TERMINAL"),
        "title_token": Auto.token,
        "phases_requested": phases,
        "query_reply_hex": Auto.query_raw.hex(" "),
        "query_reply_repr": repr(Auto.query_raw),
        "complete": complete,
        "note": note,
        "keys": [
            {"phase": phase, "id": key_id, "label": label,
             "status": meta["status"], "reason": meta.get("reason"), "note": meta.get("note"),
             "hex": None if buf is None else buf.hex(" "),
             "repr": None if buf is None else repr(buf),
             "attempts": meta.get("attempts", len(meta.get("attempt_log", []))),
             "attempt_log": meta.get("attempt_log", [])}
            for phase, title, key_id, label, buf, meta in results
        ],
    }
    tmp = path + ".tmp"
    with open(tmp, "w", encoding="utf-8", errors="replace") as f:
        json.dump(doc, f, ensure_ascii=True, indent=2)
        f.write("\n")
    os.replace(tmp, path)
    with open(path + ".table.txt", "w", encoding="utf-8", errors="replace") as f:
        f.write(table_text(results))


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--phases", default="baseline,mok1", help="default baseline,mok1; choices: " + ", ".join(PHASES))
    ap.add_argument("--keys", default="all",
                    help="`all`, or key ids to ask for, e.g. --keys kana; the final Shift+Enter check runs only "
                         "with `all`. Ids: " + ", ".join(k[0] for k in KEYS))
    ap.add_argument("--kitty-flags", type=int, default=1, help="flags the kitty phase pushes (default 1)")
    ap.add_argument("--auto", action="store_true", help="unattended: no prompts, driven by keydrive.py; needs --out")
    ap.add_argument("--out", help="--auto: write the results here as JSON, and the table to <out>.table.txt")
    ap.add_argument("--sync", help="--auto: handshake file (default <out>.sync)")
    ap.add_argument("--title", default="", help="--auto: window title token the driver looks for")
    ap.add_argument("--settle-timeout", type=float, default=6.0, help="--auto: seconds to wait for the driver after a key sent nothing")
    ap.add_argument("--retries", type=int, default=0, help="--auto: asks again this many times when a key sends nothing")
    ap.add_argument("--yen-label", help="--auto: replaces the label of the opt-yen key (the driver sets it for a US keyboard)")
    ap.add_argument("--key-timeout", type=float, default=3.0, help="--auto: seconds to wait for each key's bytes")
    args = ap.parse_args()
    phases = parse_phases(args.phases)
    keys = parse_keys(args.keys)
    if args.auto and not args.out:
        sys.exit("--auto needs --out FILE")
    if not (os.isatty(0) and os.isatty(1)):
        sys.exit("keyprobe.py needs a terminal on stdin and stdout")
    if args.auto:
        Auto.on = True
        Auto.key_timeout = args.key_timeout
        Auto.token = args.title
        Auto.retries = max(0, args.retries)
        Auto.settle_timeout = args.settle_timeout
        Auto.settle_path = args.out + ".settled"
        Auto.skip_path = args.out + ".skip"
        if args.yen_label:
            KEYS[[k[0] for k in KEYS].index("opt-yen")] = ("opt-yen", args.yen_label, 0.08, 1)
        Auto.abort_path = args.out + ".abort"
        os.makedirs(os.path.dirname(os.path.abspath(args.out)), exist_ok=True)
        Auto.sync_fd = os.open(args.sync or args.out + ".sync", os.O_WRONLY | os.O_APPEND | os.O_CREAT | os.O_TRUNC, 0o644)
        for stale in (Auto.abort_path, Auto.skip_path, Auto.settle_path, args.out):
            if os.path.exists(stale):
                os.unlink(stale)

    fd = 0
    saved = termios.tcgetattr(fd)
    undo = []
    results = []
    note = ""

    def restore():
        for leave in reversed(undo):
            send(leave)
        undo.clear()
        termios.tcsetattr(fd, termios.TCSAFLUSH, saved)

    def die(signum, frame):
        raise SystemExit(128 + signum)

    for sig in (signal.SIGTERM, signal.SIGHUP):
        signal.signal(sig, die)

    try:
        tty.setraw(fd)
        now = termios.tcgetattr(fd)
        isig, icrnl = bool(now[3] & termios.ISIG), bool(now[0] & termios.ICRNL)
        if isig or icrnl:
            say("cannot run: raw mode left ISIG=%s ICRNL=%s on\n" % (isig, icrnl))
            note = "raw mode left ISIG or ICRNL on"
            raise SystemExit(2)
        if Auto.on and Auto.token:
            send(b"\x1b]0;" + Auto.token.encode() + b"\x07")
        say("keyprobe: TERM=%s TERM_PROGRAM=%s %s LC_TERMINAL=%s\n"
            % (os.environ.get("TERM"), os.environ.get("TERM_PROGRAM"),
               os.environ.get("TERM_PROGRAM_VERSION", ""), os.environ.get("LC_TERMINAL")))
        if Auto.on:
            say("tty checked: ISIG off and ICRNL off. Unattended run: do not touch the keyboard.\n")
            sync("hello %s %d" % (Auto.token, os.getpid()))
        else:
            say("tty checked: ISIG off and ICRNL off, so Ctrl+C is the byte 03 and Enter is CR;\n"
                "only a lone `q` quits. If a key sends nothing, press `s` to skip it.\n")
        say("\nasking the terminal what it supports...\n")
        say(ask_terminal() + "\n")
        sync("queries-done")
        for phase in phases:
            if phase == "baseline":
                run_phase(phase, "baseline (no keyboard protocol requested)", b"", b"", results, undo, keys)
            elif phase == "kitty":
                run_phase(phase, "kitty keyboard protocol, flags %d (CSI > %d u)" % (args.kitty_flags, args.kitty_flags),
                          CSI + b">%du" % args.kitty_flags, CSI + b"<u", results, undo, keys)
            elif phase == "mok1":
                run_phase(phase, "xterm modifyOtherKeys level 1 (CSI > 4 ; 1 m)",
                          CSI + b">4;1m", MOK_OFF, results, undo, keys)
            else:
                run_phase(phase, "xterm modifyOtherKeys level 2 (CSI > 4 ; 2 m)",
                          CSI + b">4;2m", MOK_OFF, results, undo, keys)
        if keys is None:
            say("\n\n== final check: all requests reset ==")
            sync("phase final")
            buf, meta = capture(FINAL_ID, FINAL_KEY, 0.08, "final", 0, 1)
            results.append(("final", "after reset", FINAL_ID, FINAL_KEY, buf, meta))
    except Quit:
        note = "stopped early (q, or the abort file)"
    finally:
        restore()
        if Auto.on:
            expected = len(phases) * len(KEYS if keys is None else keys) + (1 if keys is None else 0)
            complete = len(results) == expected and not note
            try:
                write_outputs(args.out, results, phases, complete, note or "ok")
            finally:
                sync("done" if complete else "aborted")
    sys.stdout.write("\n\n" + table_text(results))
    sys.stdout.write("restored: kitty flags popped, modifyOtherKeys reset, tty settings back.\n")


if __name__ == "__main__":
    main()
