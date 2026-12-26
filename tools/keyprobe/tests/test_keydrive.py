"""keydrive.py: key codes per layout, the scripts it would hand to System Events, and whole
runs against a fake backend. Nothing here calls osascript, System Events or a terminal app;
the AppleScript is only compiled, and only where osacompile exists."""
import contextlib
import io
import json
import os
import shutil
import subprocess
import sys
import tempfile
import time
import types
import unittest
from unittest import mock

import support

import keydrive
import keyprobe
from fakes import JAPANESE, REFUSAL, ROMAN, FakeBackend

ALL_IDS = [k[0] for k in keyprobe.KEYS] + [keyprobe.FINAL_ID]
NOT_ON_A_MAC = ["hankaku", "henkan", "muhenkan", "kana-key"]


def namespace(**over):
    # The timeouts are keydrive's own defaults, since the whole runs time a real keyprobe.py
    # against a driver that polls for `ready`. A key that arrives after --key-timeout is
    # recorded as "none", and an Esc sent after --settle-timeout can be taken for the next
    # key. At 0.4 s a macOS runner once recorded Shift+Enter as "none". A key meant to send
    # nothing waits the whole timeout out.
    base = dict(layout="ansi", phases="baseline", keys="all", kitty_flags=1, key_timeout=3.0, iterm_profile="",
                ime_toggle="cmd-space", retries=0, key_delay=0.0, settle_timeout=6.0)
    base.update(over)
    return types.SimpleNamespace(**base)


class KeyCodes(unittest.TestCase):
    def test_every_key_has_a_code_on_ansi(self):
        missing = [k for k in ALL_IDS if keydrive.key_steps(k, "ansi") is None]
        self.assertEqual(missing, NOT_ON_A_MAC)

    def test_what_jis_lacks(self):
        missing = sorted(k for k in ALL_IDS if keydrive.key_steps(k, "jis") is None)
        self.assertEqual(missing, sorted(NOT_ON_A_MAC + ["ctrl-=", "ctrl-shift-`", "ctrl-shift-2", "ctrl-shift-6", "ctrl-shift--"]))

    def test_modifiers_and_codes(self):
        s = keydrive.key_steps
        self.assertEqual(s("shift-enter", "ansi"), [(36, ("shift",))])
        self.assertEqual(s("opt-enter", "ansi"), [(36, ("option",))])
        self.assertEqual(s("ctrl-shift-/", "ansi"), [(44, ("control", "shift"))])
        self.assertEqual(s("ctrl-1", "ansi"), [(18, ("control",))])
        self.assertEqual(s("ctrl-2", "jis"), [(19, ("control",))])
        self.assertEqual(s("ctrl-backspace", "ansi"), [(51, ("control",))])
        self.assertEqual(s("keypad-enter", "ansi"), [(76, ())])
        self.assertEqual(s("ctrl-[", "ansi"), [(33, ("control",))])
        self.assertEqual(s("ctrl-[", "jis"), [(30, ("control",))])
        # the yen key: JIS has one (93); ANSI gets Option+\ instead
        self.assertEqual(s("opt-yen", "jis"), [(93, ("option",))])
        self.assertEqual(s("opt-yen", "ansi"), [(42, ("option",))])
        self.assertEqual(s("ctrl-shift-\\", "jis"), [(93, ("control", "shift"))])

    def test_kana_is_k_a_return(self):
        self.assertEqual([c for c, _ in keydrive.key_steps("kana", "ansi")], [40, 0, 36])

    def test_the_dry_run_table_follows_the_key_list(self):
        rows = keydrive.key_table("ansi", "cmd-space")
        self.assertEqual([r[0] for r in rows], ALL_IDS)
        self.assertEqual([r[0] for r in keydrive.key_table("ansi", "cmd-space", "ctrl-b,esc")], ["ctrl-b", "esc"])
        jis = {r[0]: r[2] for r in keydrive.key_table("jis", "cmd-space")}
        self.assertIn("NOT ON THIS LAYOUT", jis["ctrl-shift-`"])


class Scripts(unittest.TestCase):
    def test_every_step_is_preceded_by_the_guard(self):
        script = keydrive.send_script([(36, ("shift",)), (49, ("command",))])
        body = script.split("on run argv")[1]
        self.assertEqual(body.count("my guard("), 2)
        self.assertLess(body.index("my guard("), body.index("key code 36"))
        self.assertLess(body.rindex("my guard("), body.index("key code 49"))
        self.assertIn("key code 36 using {shift down}", body)

    def test_no_steps_is_the_guard_alone(self):
        body = keydrive.send_script([]).split("on run argv")[1]
        self.assertEqual(body.count("my guard("), 1)
        self.assertNotIn("key code", body)

    def test_the_input_source_switch_back_has_no_guard_and_nothing_else_does_without(self):
        self.assertNotIn("guard", keydrive.system_key_script([(49, ("command",))]))
        for text in (keydrive.MENU_PROBE, keydrive.PROBE):
            self.assertNotIn("key code", text)

    @unittest.skipUnless(shutil.which("osacompile"), "osacompile is macOS only")
    def test_the_applescripts_compile(self):
        sources = {"guard": keydrive.send_script([(36, ("shift",))]), "system": keydrive.system_key_script([(49, ())]),
                   "menu": keydrive.MENU_PROBE, "probe": keydrive.PROBE}
        captured = []
        backend = keydrive.RealBackend()
        backend.target_pid = 1
        with mock.patch.object(keydrive, "osascript", lambda script, *a, **k: (captured.append(script), (0, "ok", ""))[1]):
            backend.launch("ghostty", "tok", ["/tmp/x.sh"], types.SimpleNamespace(iterm_profile=""))
            backend.activate("ghostty", "tok")
        # those two name Ghostty's own terms, which compile only where Ghostty is installed
        if os.path.exists(keydrive.APPS["ghostty"]["path"]):
            sources.update(ghostty_launch=captured[0], ghostty_raise=captured[1])
        with tempfile.TemporaryDirectory() as d:
            for name, text in sources.items():
                path = os.path.join(d, name + ".applescript")
                with open(path, "w") as f:
                    f.write(text)
                done = subprocess.run(["osacompile", "-o", path + ".scpt", path], capture_output=True, text=True)
                self.assertEqual(done.returncode, 0, "%s: %s" % (name, done.stderr))


class Helpers(unittest.TestCase):
    def test_find_instance_pid_walks_up_to_the_terminal_process(self):
        table = {30: (20, "bash x"), 20: (10, "/usr/bin/login -flp u"),
                 10: (1, "/Applications/Ghostty.app/Contents/MacOS/ghostty")}
        marker = keydrive.APPS["ghostty"]["exe"]
        self.assertEqual(keydrive.find_instance_pid(30, marker, table), 10)
        self.assertIsNone(keydrive.find_instance_pid(30, marker, {30: (20, "bash"), 20: (1, "launchd")}))
        self.assertIsNone(keydrive.find_instance_pid(99, marker, table))

    def test_outdir_inside_the_repository_is_refused(self):
        self.assertTrue(keydrive.inside_repo(os.path.join(keydrive.REPO_ROOT, "tools", "keyprobe", "results")))
        self.assertTrue(keydrive.inside_repo(keydrive.REPO_ROOT))
        self.assertFalse(keydrive.inside_repo(keydrive.DEFAULT_OUTDIR))
        self.assertFalse(keydrive.inside_repo(os.path.join(tempfile.gettempdir(), "elsewhere")))

    def test_main_refuses_an_outdir_inside_the_repository(self):
        err = io.StringIO()
        argv = ["keydrive.py", "--dry-run", "--app", "terminal", "--outdir", os.path.join(keydrive.REPO_ROOT, "r")]
        with mock.patch.object(sys, "argv", argv), contextlib.redirect_stderr(err), self.assertRaises(SystemExit):
            keydrive.main()
        self.assertIn("inside the repository", err.getvalue())

    def dry_run(self, *extra, term_program=""):
        out = io.StringIO()
        argv = ["keydrive.py", "--dry-run", "--layout", "ansi", *extra]
        env = dict(os.environ, TERM_PROGRAM=term_program)
        with mock.patch.object(sys, "argv", argv), mock.patch.dict(os.environ, env), \
                mock.patch.object(keydrive, "input_source", lambda: "test/Roman"), \
                mock.patch.object(keydrive.os.path, "exists", lambda p: True), \
                mock.patch.object(keydrive, "RealBackend", side_effect=AssertionError("a dry run needs no backend calls")), \
                contextlib.redirect_stdout(out):
            keydrive.RealBackend = lambda: mock.Mock(check=mock.Mock(side_effect=AssertionError("no checks in a dry run")))
            code = keydrive.main()
        return code, out.getvalue()

    def test_dry_run_for_ghostty_recommends_another_terminal_and_warns_inside_ghostty(self):
        code, text = self.dry_run("--app", "ghostty", term_program="ghostty")
        self.assertEqual(code, 0)
        self.assertIn("run this driver from Terminal.app or iTerm2", text)
        self.assertIn("WARNING: this driver is running inside Ghostty", text)
        _, text = self.dry_run("--app", "ghostty")
        self.assertNotIn("WARNING", text)

    def test_dry_run_lists_the_selected_keys(self):
        _, text = self.dry_run("--app", "terminal", "--keys", "ctrl-b,esc")
        self.assertIn("ctrl-b", text)
        self.assertNotIn("shift-tab", text)


@unittest.skipUnless(support.HAS_PTY and shutil.which("bash"), "needs a pty and bash")
class Launcher(unittest.TestCase):
    def test_the_launcher_runs_with_no_shell_and_no_path_and_reports_a_failure(self):
        with tempfile.TemporaryDirectory() as d:
            out = os.path.join(d, "r.json")
            argv = [sys.executable, keydrive.KEYPROBE, "--auto", "--out", out, "--phases", "nope", "--title", "t"]
            launcher = keydrive.write_launcher(out, argv)
            self.assertEqual(os.stat(launcher).st_mode & 0o777, 0o755)
            # as iTerm2 runs `command`: execvp of the path itself, empty environment, no tty
            done = subprocess.run([launcher], env={}, stdin=subprocess.DEVNULL, capture_output=True, text=True,
                                  timeout=30)
            self.assertNotEqual(done.returncode, 0)
            self.assertIn("exit status", keydrive.launch_log_tail(out))
            self.assertIn("failed with exit status", done.stdout)

    def test_no_launch_log_means_the_launcher_never_ran(self):
        self.assertIn("never ran", keydrive.launch_log_tail("/nonexistent/dir/r.json"))


@unittest.skipUnless(support.HAS_PTY and shutil.which("bash"), "needs a pty and bash")
class WholeRuns(unittest.TestCase):
    """run_app against the fake backend: the real handshake with a real keyprobe.py."""

    # For a run the driver stops before sending any key, where nothing is timed. If keyprobe.py
    # has already asked for its first key, it waits out that key and the cleanup after it, and
    # only then reads the abort file: 9 s at keydrive's defaults on a macOS runner.
    SENDS_NOTHING = dict(key_timeout=0.4, settle_timeout=1.0)

    def run_app(self, app, backend, **over):
        for name in ("IME_WAIT_S", "IME_RESTORE_WAIT_S"):
            patcher = mock.patch.object(keydrive, name, 0.3)
            patcher.start()
            self.addCleanup(patcher.stop)
        d = tempfile.mkdtemp()
        self.addCleanup(shutil.rmtree, d, True)
        self.addCleanup(backend.close)
        messages = []
        ok, message = keydrive.run_app(app, backend, namespace(**over), d, say=messages.append,
                                       sleep=lambda s: time.sleep(min(s, 0.05)))
        files = [f for f in os.listdir(d) if f.endswith(".json")]
        doc = None
        if files:
            with open(os.path.join(d, files[0])) as f:
                doc = json.load(f)
        abort = [os.path.join(d, f) for f in os.listdir(d) if f.endswith(".abort")]
        reason = open(abort[0]).read() if abort else None
        return ok, message, doc, reason, messages

    def test_a_complete_run_and_the_menu_ctrl_enter_opens(self):
        backend = FakeBackend()
        ok, message, doc, _, _ = self.run_app("terminal", backend, keys="shift-enter,ctrl-enter,ctrl-b,esc,kana")
        self.assertTrue(ok, message)
        keys = {k["id"]: k for k in doc["keys"]}
        self.assertEqual(keys["shift-enter"]["hex"], "1b 0d")
        self.assertEqual(keys["ctrl-b"]["hex"], "02")
        self.assertEqual(keys["ctrl-enter"]["status"], "none")
        self.assertIn("menu", keys["ctrl-enter"]["note"])
        self.assertIn("Esc", keys["ctrl-enter"]["note"])
        # the key after the menu was not swallowed: the Esc closed it
        self.assertEqual(keys["ctrl-b"]["status"], "bytes")
        self.assertEqual(keys["kana"]["status"], "bytes")
        self.assertEqual(backend.mode, ROMAN, "the input source must be back where it started")

    def test_a_blind_menu_probe_still_sends_the_esc(self):
        backend = FakeBackend(menu_probe=False)
        ok, _, doc, _, _ = self.run_app("terminal", backend, keys="ctrl-enter,ctrl-b", ime_toggle="none")
        self.assertTrue(ok)
        self.assertEqual({k["id"]: k["status"] for k in doc["keys"]}, {"ctrl-enter": "none", "ctrl-b": "bytes"})

    def test_kana_is_skipped_when_the_switch_changes_nothing(self):
        backend = FakeBackend(toggle_works=False)
        ok, _, doc, _, _ = self.run_app("terminal", backend, keys="ctrl-b,kana")
        keys = {k["id"]: k for k in doc["keys"]}
        self.assertEqual((keys["kana"]["status"], keys["kana"]["reason"]), ("skipped", "ime-switch-failed"))
        self.assertEqual(backend.mode, ROMAN)

    def test_kana_is_skipped_when_the_input_source_is_not_roman_at_the_start(self):
        backend = FakeBackend()
        backend.mode = JAPANESE
        _, _, doc, _, _ = self.run_app("terminal", backend, keys="kana")
        self.assertEqual(doc["keys"][0]["reason"], "ime-not-roman-at-start")
        self.assertEqual(backend.log, [])

    def test_kana_is_skipped_when_the_toggle_is_none(self):
        _, _, doc, _, _ = self.run_app("terminal", FakeBackend(), keys="kana", ime_toggle="none")
        self.assertEqual(doc["keys"][0]["reason"], "ime-toggle-disabled")

    def test_a_refusal_stops_the_run_and_no_later_key_is_sent(self):
        backend = FakeBackend(refuse_after="ctrl-b")
        # keyprobe.py reads the abort file only at its next key, so it waits out the refused key
        # and then a cleanup the stopped driver never sends: that second wait times nothing.
        ok, message, doc, reason, _ = self.run_app("terminal", backend, keys="shift-enter,ctrl-b,esc,tab",
                                                   settle_timeout=1.0)
        self.assertFalse(ok)
        self.assertTrue(message.startswith("ABORTED"), message)
        self.assertIn("refused", reason)
        sent = [k for k, _ in backend.log]
        self.assertEqual(sent, ["shift-enter", "ctrl-b", "tab"])  # tab was refused; esc was never tried

    def test_keys_the_layout_lacks_are_skipped_not_sent(self):
        backend = FakeBackend()
        ok, _, doc, _, _ = self.run_app("terminal", backend, keys="ctrl-shift-`,ctrl-b", layout="jis")
        keys = {k["id"]: k for k in doc["keys"]}
        self.assertEqual(keys["ctrl-shift-`"]["reason"], "not-on-layout-jis")
        self.assertNotIn("ctrl-shift-`", [k for k, _ in backend.log])

    def test_ghostty_is_found_by_process_and_raised_before_any_key(self):
        backend = FakeBackend()
        ok, message, doc, _, messages = self.run_app("ghostty", backend, keys="shift-enter,ctrl-b", ime_toggle="none")
        self.assertTrue(ok, message)
        self.assertEqual(backend.activated[0], "ghostty")
        self.assertEqual(backend.activated[2], 900)
        self.assertEqual(doc["driver"]["instance_pid"], 900)
        self.assertEqual(backend.log[0][0], "probe")  # the guard alone, before the first key
        self.assertEqual(backend.log[0][1], [])

    def test_ghostty_with_no_probe_pass_sends_nothing(self):
        backend = FakeBackend(probe_refused=True)
        ok, message, _, reason, _ = self.run_app("ghostty", backend, keys="shift-enter", ime_toggle="none",
                                                 **self.SENDS_NOTHING)
        self.assertFalse(ok)
        self.assertIn("nothing was sent", message)
        self.assertIn("refused", message)
        self.assertEqual({k for k, _ in backend.log}, {"probe"})

    def test_ghostty_without_a_process_to_check_sends_nothing(self):
        backend = FakeBackend()
        backend.chain = lambda kp: {kp: (900, "python keyprobe.py"), 900: (1, "launchd")}
        ok, message, _, _, _ = self.run_app("ghostty", backend, keys="shift-enter", ime_toggle="none",
                                            **self.SENDS_NOTHING)
        self.assertFalse(ok)
        self.assertIn("could not find the Ghostty process", message)
        self.assertEqual(backend.log, [])

    def test_a_path_a_command_line_could_split_is_refused(self):
        d = tempfile.mkdtemp()
        self.addCleanup(shutil.rmtree, d, True)
        bad = os.path.join(d, "a b")
        ok, message = keydrive.run_app("terminal", FakeBackend(), namespace(), bad, say=lambda m: None)
        self.assertFalse(ok)
        self.assertIn("--outdir", message)


if __name__ == "__main__":
    unittest.main()
