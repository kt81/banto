"""Tests for macrun.py. No Mac and no network: the ssh transport is not exercised.

What runs on the Mac is plain sh text, so the scripts are run here with `sh`, with
HOME pointed at a scratch directory. They need `sh` and `shasum`, and skip without.
"""
from __future__ import annotations

import io
import os
import shutil
import subprocess
import sys
import tarfile
import tempfile
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
import macrun  # noqa: E402

TOKEN = "0123456789abcdef"


def git(repo: str, *args: str) -> None:
    subprocess.run(
        ["git", "-C", repo, "-c", "user.name=t", "-c", "user.email=t@example.invalid",
         "-c", "core.autocrlf=false", *args],
        check=True, stdout=subprocess.PIPE, stderr=subprocess.PIPE)


def write(root: str, name: str, data: bytes) -> None:
    path = os.path.join(root, name)
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "wb") as handle:
        handle.write(data)


class NormaliseEol(unittest.TestCase):
    def test_autocrlf_checkout_goes_out_as_lf(self):
        self.assertEqual(macrun.normalise_eol(b"a\r\nb\r\n", "lf", "crlf", ""), b"a\nb\n")
        self.assertEqual(macrun.normalise_eol(b"a\r\n", "", "crlf", ""), b"a\n")  # untracked

    def test_what_a_clone_would_keep_is_kept(self):
        self.assertEqual(macrun.normalise_eol(b"a\r\n", "crlf", "crlf", ""), b"a\r\n")
        self.assertEqual(macrun.normalise_eol(b"a\r\n", "lf", "crlf", "text eol=crlf"), b"a\r\n")
        self.assertEqual(macrun.normalise_eol(b"a\r\nb\n", "lf", "mixed", ""), b"a\r\nb\n")
        self.assertEqual(macrun.normalise_eol(b"\0a\r\n", "-text", "-text", ""), b"\0a\r\n")
        self.assertEqual(macrun.normalise_eol(b"a\nb\n", "lf", "lf", ""), b"a\nb\n")


class Collect(unittest.TestCase):
    def setUp(self):
        self.dir = tempfile.mkdtemp()
        self.addCleanup(shutil.rmtree, self.dir, True)
        git(self.dir, "init", "-q")
        write(self.dir, ".gitignore", b"/target\n*.log\n")
        write(self.dir, ".gitattributes", b"*.bat text eol=crlf\n")
        write(self.dir, "src/lib.rs", b"fn main() {}\n")
        write(self.dir, "run.bat", b"echo hi\r\n")
        write(self.dir, "tool.sh", b"#!/bin/sh\n")
        write(self.dir, "blob.bin", b"\0\x01\r\n\x02")
        write(self.dir, "gone.txt", b"x\n")
        write(self.dir, "CLAUDE.md", b"AGENTS.md")
        git(self.dir, "add", "-A")
        git(self.dir, "update-index", "--chmod=+x", "tool.sh")
        blob = subprocess.run(["git", "-C", self.dir, "hash-object", "-w", "--stdin"], input=b"AGENTS.md",
                              check=True, stdout=subprocess.PIPE).stdout.decode().strip()
        git(self.dir, "update-index", "--cacheinfo", "120000,%s,CLAUDE.md" % blob)
        git(self.dir, "commit", "-q", "-m", "init")
        # The working tree as an autocrlf=true checkout leaves it, plus extras.
        write(self.dir, "src/lib.rs", b"fn main() {}\r\n")
        write(self.dir, "run.bat", b"echo hi\r\n")
        os.remove(os.path.join(self.dir, "gone.txt"))
        write(self.dir, "new.txt", b"untracked\r\n")
        write(self.dir, "target/debug/x", b"ignored")
        write(self.dir, "run.log", b"ignored")

    def entries(self):
        return {e.path: e for e in macrun.collect(self.dir)}

    def test_what_is_sent(self):
        got = self.entries()
        self.assertEqual(sorted(got), [".gitattributes", ".gitignore", "CLAUDE.md", "blob.bin", "new.txt",
                                       "run.bat", "src/lib.rs", "tool.sh"])

    def test_line_endings_match_a_clone(self):
        got = self.entries()
        self.assertEqual(got["src/lib.rs"].data, b"fn main() {}\n")   # tracked, index LF
        self.assertEqual(got["new.txt"].data, b"untracked\n")          # untracked
        self.assertEqual(got["run.bat"].data, b"echo hi\r\n")          # the rule forces CRLF
        self.assertEqual(got["blob.bin"].data, b"\0\x01\r\n\x02")      # binary

    def test_modes_and_links(self):
        got = self.entries()
        self.assertTrue(got["tool.sh"].executable)
        self.assertFalse(got["src/lib.rs"].executable)
        self.assertEqual(got["CLAUDE.md"].link_target, "AGENTS.md")
        self.assertTrue(got["CLAUDE.md"].is_link)

    def test_hash_is_of_the_sent_bytes(self):
        got = self.entries()
        import hashlib
        self.assertEqual(got["src/lib.rs"].sha256, hashlib.sha256(b"fn main() {}\n").hexdigest())


class Sync(unittest.TestCase):
    def entry(self, path, data=b"x", executable=False):
        return macrun.Entry(path, data, executable, 1.0)

    def test_only_changed_files_go(self):
        a, b, c = self.entry("a", b"1"), self.entry("b", b"2"), self.entry("c", b"3")
        keep = macrun.Entry("keep", b"", False, 1.0, link_target="y")
        remote = macrun.parse_remote("#files\n%s  ./a\n%s  ./b\n%s  ./gone\n#executable\n#links\n./oldlink\tx\n./keep\ty\n" % (
            a.sha256, "0" * 64, c.sha256))
        send, stale = macrun.plan_sync([a, b, c, keep], remote)
        self.assertEqual([e.path for e in send], ["b", "c"])  # b changed, c is new
        self.assertEqual(stale, ["gone", "oldlink"])

    def test_executable_bit_counts_as_a_change(self):
        a = self.entry("a", b"1", executable=True)
        remote = macrun.parse_remote("#files\n%s  ./a\n#executable\n#links\n" % a.sha256)
        self.assertEqual([e.path for e in macrun.plan_sync([a], remote)[0]], ["a"])
        remote = macrun.parse_remote("#files\n%s  ./a\n#executable\n./a\n#links\n" % a.sha256)
        self.assertEqual(macrun.plan_sync([a], remote)[0], [])

    def test_archive_holds_changed_files_manifest_and_delete_list(self):
        a, b = self.entry("d/a", b"1"), self.entry("b", b"2", executable=True)
        link = macrun.Entry("l", b"", False, 1.0, link_target="b")
        sink = io.BytesIO()
        macrun.build_archive(sink, [a, b, link], [b, link], ["old"])
        with tarfile.open(fileobj=io.BytesIO(sink.getvalue()), mode="r:gz") as archive:
            names = sorted(archive.getnames())
            self.assertEqual(names, ["delete.list", "manifest.sha256", "tree/b", "tree/l"])
            self.assertEqual(archive.extractfile("tree/b").read(), b"2")
            self.assertEqual(archive.getmember("tree/b").mode, 0o755)
            self.assertTrue(archive.getmember("tree/l").issym())
            self.assertEqual(archive.extractfile("delete.list").read(), b"old\n")
            manifest = archive.extractfile("manifest.sha256").read().decode()
        self.assertEqual(manifest, "%s  ./d/a\n%s  ./b\n" % (a.sha256, b.sha256))


class SshMessages(unittest.TestCase):
    def test_unreachable_says_so(self):
        text = macrun.explain_ssh_failure("ssh: Could not resolve hostname x.local: nodename nor servname", "x.local")
        self.assertIn("asleep", text)
        self.assertIn("Remote Login", macrun.explain_ssh_failure("connect to host x port 22: Connection refused", "x"))
        self.assertIn("key", macrun.explain_ssh_failure("x: Permission denied (publickey).", "x"))
        self.assertIsNone(macrun.explain_ssh_failure("some other failure", "x"))

    def test_bad_targets_are_refused(self):
        for host in ("", "-oProxyCommand=x", "a b"):
            with self.assertRaises(macrun.MacrunError):
                macrun.Ssh(host, None)


class Render(unittest.TestCase):
    def test_no_placeholder_is_left_and_the_command_is_verbatim(self):
        command = "echo '@DIR@ @TOKEN@' && true"
        text = macrun.render(macrun.RUN, token=TOKEN, command=command).decode()
        rest = text.replace(command, "")
        self.assertNotRegex(rest, r"@[A-Z]+@")
        self.assertIn(command, text)

    def test_the_command_cannot_end_the_here_document(self):
        with self.assertRaises(macrun.MacrunError):
            macrun.render(macrun.RUN, token=TOKEN, command="MACRUN_EOF_" + TOKEN)


def sh_has(tool: str) -> bool:
    """Whether `sh` itself finds the tool (on Windows, Git's `shasum` is a script that
    Python's PATH search does not see)."""
    if not shutil.which("sh"):
        return False
    return subprocess.run(["sh", "-c", "command -v " + tool], stdout=subprocess.DEVNULL,
                          stderr=subprocess.DEVNULL, check=False).returncode == 0


@unittest.skipUnless(sh_has("shasum"), "needs sh and shasum")
class MacScripts(unittest.TestCase):
    """The scripts that run on the Mac, run here against a scratch HOME."""

    def setUp(self):
        self.home = tempfile.mkdtemp()
        self.addCleanup(shutil.rmtree, self.home, True)
        self.dir = os.path.join(self.home, macrun.DEDICATED)

    def sh(self, script: bytes, shell="sh"):
        env = dict(os.environ, HOME=self.home, SHELL=shutil.which(shell) or shell)
        done = subprocess.run(["sh", "-s"], input=script, env=env, stdout=subprocess.PIPE,
                              stderr=subprocess.PIPE, check=False)
        return done.returncode, done.stdout.decode(), done.stderr.decode()

    def prep(self):
        return self.sh(macrun.render(macrun.PREP, token=TOKEN))

    def test_a_directory_without_the_marker_is_refused_and_left_alone(self):
        os.makedirs(os.path.join(self.dir, "precious"))
        with open(os.path.join(self.dir, "precious", "file"), "w") as handle:
            handle.write("keep")
        for script in (macrun.PREP, macrun.UNLOCK, macrun.PURGE, macrun.STOP):
            code, _out, err = self.sh(macrun.render(script, token=TOKEN))
            self.assertEqual(code, macrun.EXIT_NO_MARKER, script[:30])
            self.assertIn("no marker", err)
        self.assertTrue(os.path.exists(os.path.join(self.dir, "precious", "file")))
        self.assertEqual(sorted(os.listdir(self.dir)), ["precious"])

    def test_a_marker_with_other_content_does_not_count(self):
        os.makedirs(self.dir)
        with open(os.path.join(self.dir, macrun.MARKER_NAME), "w") as handle:
            handle.write("something else\n")
        self.assertEqual(self.prep()[0], macrun.EXIT_NO_MARKER)

    def test_first_run_creates_the_directory_the_marker_and_the_lock(self):
        code, out, err = self.prep()
        self.assertEqual(code, 0, err)
        self.assertIn("#files", out)
        with open(os.path.join(self.dir, macrun.MARKER_NAME)) as handle:
            self.assertEqual(handle.readline().rstrip("\n"), macrun.MARKER_MAGIC)
        self.assertTrue(os.path.isdir(os.path.join(self.dir, "lock")))
        self.assertEqual(sorted(os.listdir(self.dir)),
                         [".banto-remote-run", "home", "lock", "target", "tmp", "tree"])

    def test_a_second_run_waits_out_and_unlock_frees_it(self):
        self.assertEqual(self.prep()[0], 0)
        self.assertEqual(self.prep()[0], macrun.EXIT_LOCKED)
        self.assertEqual(self.sh(macrun.render(macrun.UNLOCK))[0], 0)
        self.assertEqual(self.prep()[0], 0)

    def test_release_needs_the_same_token(self):
        self.assertEqual(self.prep()[0], 0)
        code, _out, err = self.sh(macrun.render(macrun.RELEASE, token="ffffffffffffffff"))
        self.assertEqual(code, macrun.EXIT_NOT_OURS, err)
        self.assertTrue(os.path.isdir(os.path.join(self.dir, "lock")))
        self.assertEqual(self.sh(macrun.render(macrun.RELEASE, token=TOKEN))[0], 0)
        self.assertFalse(os.path.exists(os.path.join(self.dir, "lock")))

    def test_purge_removes_only_a_marked_directory(self):
        self.assertEqual(self.prep()[0], 0)
        self.assertEqual(self.sh(macrun.render(macrun.PURGE))[0], macrun.EXIT_LOCKED)  # a run holds it
        self.sh(macrun.render(macrun.RELEASE, token=TOKEN))
        self.assertEqual(self.sh(macrun.render(macrun.PURGE))[0], 0)
        self.assertFalse(os.path.exists(self.dir))

    def test_a_symbolic_link_in_place_of_the_directory_is_refused(self):
        target = os.path.join(self.home, "elsewhere")
        os.makedirs(target)
        try:
            os.symlink(target, self.dir)
        except (OSError, NotImplementedError):
            self.skipTest("cannot make symbolic links here")
        self.assertEqual(self.prep()[0], macrun.EXIT_LINK)
        self.assertEqual(os.listdir(target), [])

    def run_in_place(self, command: str, files=(), delete=(), leftovers=()):
        """Prep, put files in place as the tar would, then run the command."""
        self.assertEqual(self.prep()[0], 0)
        for name in leftovers:
            write(os.path.join(self.dir, "tree"), name, b"x")
        entries = []
        for name, data in files:
            write(os.path.join(self.dir, "tree"), name, data)
            entries.append(macrun.Entry(name, data, False, 1.0))
        write(self.dir, "manifest.sha256", macrun.manifest_text(entries))
        write(self.dir, "delete.list", "".join(p + "\n" for p in delete).encode())
        return self.sh(macrun.render(macrun.RUN, token=TOKEN, command=command))

    def test_the_command_runs_in_the_tree_with_the_dedicated_environment(self):
        code, out, err = self.run_in_place(
            'pwd; echo "$HOME"; echo "$CARGO_TARGET_DIR"; echo "$TMPDIR"; test -z "${CODEX_HOME:-}"; exit 7',
            files=[("a.txt", b"x\n")])
        self.assertEqual(code, 7, err)
        lines = out.strip().splitlines()
        self.assertEqual(len(lines), 4, out)
        base = os.path.basename(self.dir)
        self.assertTrue(lines[0].endswith(base + "/tree"), lines)
        self.assertTrue(lines[1].endswith(base + "/home"), lines)
        self.assertTrue(lines[2].endswith(base + "/target"), lines)
        self.assertTrue(lines[3].endswith(base + "/tmp"), lines)

    def test_stale_files_in_the_delete_list_go_and_odd_paths_are_refused(self):
        code, out, err = self.run_in_place("true", files=[("a.txt", b"x\n")], delete=["old/stale.txt"],
                                           leftovers=["old/stale.txt"])
        self.assertEqual(code, 0, err)
        self.assertFalse(os.path.exists(os.path.join(self.dir, "tree", "old")))  # emptied directory is gone too
        for bad in ("../outside", "a/../../x", "/etc/passwd"):
            self.sh(macrun.render(macrun.RELEASE, token=TOKEN))
            code, _out, err = self.run_in_place("true", files=[("a.txt", b"x\n")], delete=[bad])
            self.assertEqual(code, macrun.EXIT_ODD_PATH, bad)

    def test_a_tree_that_differs_from_the_manifest_does_not_run(self):
        self.assertEqual(self.prep()[0], 0)
        write(os.path.join(self.dir, "tree"), "a.txt", b"changed\n")
        entries = [macrun.Entry("a.txt", b"x\n", False, 1.0)]
        write(self.dir, "manifest.sha256", macrun.manifest_text(entries))
        code, out, err = self.sh(macrun.render(macrun.RUN, token=TOKEN, command="echo ran"))
        self.assertEqual(code, macrun.EXIT_MISMATCH)
        self.assertNotIn("ran", out)
        self.assertIn("a.txt", err)

    def test_an_extra_file_in_the_tree_does_not_run(self):
        self.assertEqual(self.prep()[0], 0)
        write(os.path.join(self.dir, "tree"), "extra.txt", b"x")
        write(self.dir, "manifest.sha256", b"")
        code, out, _err = self.sh(macrun.render(macrun.RUN, token=TOKEN, command="echo ran"))
        self.assertEqual(code, macrun.EXIT_MISMATCH)
        self.assertNotIn("ran", out)


if __name__ == "__main__":
    unittest.main()
