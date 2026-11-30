"""A stand-in for keydrive.RealBackend. It runs the real launcher script and keyprobe.py on
a pty and "types" keys by writing bytes to that pty: no System Events, no terminal app."""
import os
import pty
import threading

ROMAN, JAPANESE = "test/Roman", "test/Hiragana"
KNOWN = {  # (key code, modifiers) -> what a terminal would send
    (36, ("shift",)): b"\x1b\r",
    (36, ()): b"\r",
    (11, ("control",)): b"\x02",
    (8, ("control",)): b"\x03",
    (53, ()): b"\x1b",
}
REFUSAL = 'failed: refused: frontmost bundle is com.example.Other (process Other, window "")'


class FakeBackend:
    def __init__(self, toggle_works=True, silent=(), refuse_after=None, probe_refused=False, menu_probe=True):
        self.mode = ROMAN
        self.toggle_works = toggle_works
        self.silent = set(silent)            # key ids that send no bytes
        self.refuse_after = refuse_after     # key id after which every guarded send is refused
        self.probe_refused = probe_refused
        self.menu_probe = menu_probe         # False: the menu probe cannot tell ("unknown")
        self.log = []                        # (key id, steps) for each guarded send
        self.system_log = []
        self.activated = None
        self.target_pid = 0
        self.activate_error = ""
        self.menu = False
        self.refused = False
        self.fd = None
        self.pid = None
        self.argv = None
        self.chain = None                    # set by a test that wants process_table to find a process

    # -- what run_app asks of a backend
    def input_source(self):
        return self.mode

    def check(self):
        return True, "fake"

    def menu_state(self):
        if not self.menu_probe:
            return "unknown"
        return "open: menu in a window" if self.menu else "none seen"

    def launch(self, app, token, argv, args):
        self.argv = argv
        pid, fd = pty.fork()
        if pid == 0:
            try:
                os.environ["TERM_PROGRAM"] = "faketerm"
                os.execv(argv[0], argv)
            finally:
                os._exit(127)
        self.pid, self.fd = pid, fd
        threading.Thread(target=self._pump, daemon=True).start()
        return True, ""

    def activate(self, app, token):
        self.activated = (app, token, self.target_pid)
        return True

    def process_table(self):
        """keyprobe.py (the pid in the hello line) runs under a launcher under a fake Ghostty."""
        sync = self.argv[0][: -len(".launch.sh")] + ".sync"
        with open(sync) as f:
            kp = int(f.readline().split()[2])
        if self.chain is None:
            return {kp: (900, "python keyprobe.py"), 900: (1, "/opt/x/Ghostty.app/Contents/MacOS/ghostty")}
        return self.chain(kp)

    def send_system(self, steps):
        self.system_log.append(steps)
        self._toggle()
        return "ok"

    def send(self, app, token, key_id, steps):
        self.log.append((key_id, steps))
        if self.refused or (self.probe_refused and key_id == "probe"):
            return REFUSAL
        for code, mods in steps:
            mods = tuple(mods)
            if key_id == "ctrl-enter":
                self.menu = True  # Terminal.app opens a context menu and swallows what follows
                continue
            if self.menu:
                self.menu = (code, mods) != (53, ())
                continue
            if (code, mods) == (49, ("command",)):
                self._toggle()
                continue
            if self.mode == JAPANESE and (code, mods) == (36, ()):
                os.write(self.fd, "か".encode())
                continue
            if self.mode == JAPANESE or key_id in self.silent:
                continue
            os.write(self.fd, KNOWN.get((code, mods), b"\x1b[%d;%du" % (code, len(mods) + 1)))
        if key_id == self.refuse_after:
            self.refused = True
        return "ok"

    # -- test plumbing
    def _toggle(self):
        if self.toggle_works:
            self.mode = JAPANESE if self.mode == ROMAN else ROMAN

    def _pump(self):
        """Drain the terminal's output, and answer the probe's `CSI c` as a terminal would so
        its start-up queries do not wait out their timeout."""
        seen, answered = b"", False
        while True:
            try:
                data = os.read(self.fd, 4096)
            except OSError:
                return
            if not data:
                return
            seen += data
            if not answered and b"\x1b[c" in seen:
                answered = True
                os.write(self.fd, b"\x1b[?1;2c")

    def close(self):
        if self.pid:
            try:
                os.waitpid(self.pid, 0)
            except ChildProcessError:
                pass
        if self.fd is not None:
            try:
                os.close(self.fd)
            except OSError:
                pass
