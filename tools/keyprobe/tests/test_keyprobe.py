"""keyprobe.py --auto on a pty: the handshake, what it records, and that it leaves the
terminal as it found it. The "terminal" is a pty this test writes to; no real key is typed."""
import json
import os
import sys
import tempfile
import termios
import unittest

import support
from support import DA_REPLY, run_on_pty

import keyprobe

SCRIPT = os.path.join(support.TOOL_DIR, "keyprobe.py")
KEY_IDS = [k[0] for k in keyprobe.KEYS]


@unittest.skipUnless(support.HAS_PTY, "needs a pty")
class AutoMode(unittest.TestCase):
    def run_probe(self, extra, on_ready=None):
        """Runs keyprobe.py --auto; `on_ready(fd, fields, out_path)` is called once for each
        `ready <phase> <index> <id> ...` line it writes to the sync file."""
        d = tempfile.mkdtemp()
        self.addCleanup(__import__("shutil").rmtree, d, True)
        out_path = os.path.join(d, "r.json")
        sync = out_path + ".sync"
        argv = [sys.executable, "-I", SCRIPT, "--auto", "--out", out_path, "--title", "tok-test", *extra]
        state = {"handled": 0, "replied": False, "isig": None}

        def on_output(fd, out):
            if not state["replied"] and b"\x1b[c" in out:
                state["replied"] = True
                os.write(fd, DA_REPLY)

        def on_tick(fd):
            try:
                with open(sync) as f:
                    lines = f.read().splitlines()
            except FileNotFoundError:
                return
            if lines and state["isig"] is None:
                state["isig"] = termios.tcgetattr(fd)[3] & termios.ISIG
            ready = [l for l in lines if l.startswith("ready")]
            while len(ready) > state["handled"]:
                fields = ready[state["handled"]].split()
                state["handled"] += 1
                if on_ready:
                    on_ready(fd, fields, out_path)

        env = dict(os.environ, TERM_PROGRAM="testterm")
        out, status, before, after = run_on_pty(argv, env=env, on_output=on_output, on_tick=on_tick)
        self.assertEqual(os.waitstatus_to_exitcode(status) if status is not None else 0, 0, out[-300:])
        self.assertEqual(before, after, "the tty settings were not restored")
        self.assertFalse(state["isig"], "ISIG must be off while keys are read, or Ctrl+C would be a signal")
        with open(sync) as f:
            lines = f.read().splitlines()
        with open(out_path) as f:
            return json.load(f), lines, out_path

    def test_nobody_presses_anything(self):
        doc, lines, _ = self.run_probe(["--phases", "baseline", "--key-timeout", "0.1", "--settle-timeout", "0"])
        self.assertTrue(lines[0].startswith("hello tok-test "), lines[:2])
        self.assertEqual(lines[1:3], ["queries-done", "phase baseline"])
        self.assertEqual(lines[-1], "done")
        self.assertTrue(doc["complete"])
        self.assertEqual([k["id"] for k in doc["keys"]], KEY_IDS + [keyprobe.FINAL_ID])
        self.assertTrue(all(k["status"] == "none" for k in doc["keys"]))

    def test_bytes_are_recorded_and_ctrl_c_is_a_key(self):
        answers = {"shift-enter": b"\x1b\r", "ctrl-c": b"\x03", "esc": b"\x1b", "ctrl-b": b"\x02"}

        def on_ready(fd, fields, _out):
            if fields[3] in answers:
                os.write(fd, answers[fields[3]])

        doc, _, _ = self.run_probe(["--phases", "baseline", "--keys", "shift-enter,enter,ctrl-b,ctrl-c,esc",
                                    "--key-timeout", "1", "--settle-timeout", "0"], on_ready)
        by_id = {k["id"]: k for k in doc["keys"]}
        for key_id, data in answers.items():
            self.assertEqual(by_id[key_id]["status"], "bytes", key_id)
            self.assertEqual(by_id[key_id]["hex"], data.hex(" "), key_id)
        self.assertEqual(by_id["enter"]["status"], "none")

    def test_the_abort_file_stops_the_run_at_the_next_key(self):
        def on_ready(_fd, fields, out_path):
            if fields[2] == "2":
                with open(out_path + ".abort", "w") as f:
                    f.write("stopped by the test")

        doc, lines, _ = self.run_probe(["--phases", "baseline", "--key-timeout", "0.1", "--settle-timeout", "0"],
                                       on_ready)
        self.assertFalse(doc["complete"])
        self.assertIn("abort file", doc["note"])
        self.assertEqual(len(doc["keys"]), 3)
        self.assertEqual(lines[-1], "aborted")

    def test_a_skip_line_marks_the_key_skipped_with_its_reason(self):
        def on_ready(_fd, fields, out_path):
            if fields[2] == "1":
                with open(out_path + ".skip", "w") as f:
                    f.write("baseline 1 not-on-layout-test")

        doc, _, _ = self.run_probe(["--phases", "baseline", "--keys", "ctrl-b,ctrl-c,esc", "--key-timeout", "0.1",
                                    "--settle-timeout", "0"], on_ready)
        second = doc["keys"][1]
        self.assertEqual((second["status"], second["reason"]), ("skipped", "not-on-layout-test"))

    def test_keys_option_asks_for_those_keys_only(self):
        doc, _, _ = self.run_probe(["--phases", "baseline", "--keys", "ctrl-b,esc", "--key-timeout", "0.1",
                                    "--settle-timeout", "0"])
        self.assertEqual([k["id"] for k in doc["keys"]], ["ctrl-b", "esc"])
        self.assertTrue(doc["complete"])


class KeyList(unittest.TestCase):
    def test_ids_are_unique_and_the_order_is_what_results_files_assume(self):
        self.assertEqual(len(KEY_IDS), len(set(KEY_IDS)))
        self.assertEqual(KEY_IDS[0], "shift-enter")
        self.assertEqual(KEY_IDS[-1], "kana")
        self.assertLess(KEY_IDS.index("ctrl-="), KEY_IDS.index("ctrl-shift-/"))
        self.assertLess(KEY_IDS.index("ctrl-shift--"), KEY_IDS.index("tab"))
        self.assertLess(KEY_IDS.index("opt-backspace"), KEY_IDS.index("opt-enter"))

    def test_the_selection_syntax(self):
        self.assertEqual([k[0] for k in keyprobe.parse_keys("ctrl-b,esc")], ["ctrl-b", "esc"])
        self.assertIsNone(keyprobe.parse_keys("all"))


if __name__ == "__main__":
    unittest.main()
