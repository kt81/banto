"""Shared helpers: the import path, and a pty to stand in for a terminal."""
import os
import select
import sys
import time
import unittest

if os.name == "nt":
    # keyprobe.py reads a tty with termios, and the driver is macOS-only: nothing to test here.
    raise unittest.SkipTest("keyprobe is Unix-only")

import pty
import termios

HERE = os.path.dirname(os.path.abspath(__file__))
TOOL_DIR = os.path.dirname(HERE)
sys.path.insert(0, TOOL_DIR)

# Where the tests run a program on a pty: Windows has neither fork nor termios.
HAS_PTY = hasattr(os, "fork")

DA_REPLY = b"\x1b[?1;2c"  # what a terminal answers to `CSI c`, so the probe's queries end at once


def run_on_pty(argv, env=None, on_output=None, on_tick=None, timeout=60):
    """Run `argv` with a pty as its terminal. `on_output(fd, bytes_so_far)` sees each read,
    `on_tick(fd)` runs every 0.1 s. Returns (output, exit status, termios before, after)."""
    pid, fd = pty.fork()
    if pid == 0:
        try:
            if env is None:
                os.execv(argv[0], argv)
            os.execve(argv[0], argv, env)
        finally:
            os._exit(127)
    before = termios.tcgetattr(fd)
    out = b""
    start = time.time()
    while time.time() - start < timeout:
        if select.select([fd], [], [], 0.1)[0]:
            try:
                data = os.read(fd, 4096)
            except OSError:
                break
            if not data:
                break
            out += data
            if on_output:
                on_output(fd, out)
        if on_tick:
            on_tick(fd)
    try:
        _, status = os.waitpid(pid, 0)
    except ChildProcessError:
        status = None
    try:
        after = termios.tcgetattr(fd)
    except termios.error:
        after = None
    return out, status, before, after
