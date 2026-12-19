#!/usr/bin/env python3
"""Send this working tree to a Mac over SSH and run a command there.

    python3 tools/macrun/macrun.py --host <ssh target> check
    python3 tools/macrun/macrun.py --host <ssh target> run -- cargo test --workspace
    python3 tools/macrun/macrun.py --host <ssh target> stop | unlock | purge

The target is `--host` or $BANTO_MAC_HOST: anything `ssh` accepts as a destination.
The name, the user and the key are never kept in the repository.

Everything this tool writes on the Mac is inside ONE directory, `~/banto-remote-run`
(DEDICATED below, a constant: no argument or variable can move it), which holds the
copy of the tree (`tree/`), `CARGO_TARGET_DIR` (`target/`), a stand-in `HOME`
(`home/`) and a stand-in `TMPDIR` (`tmp/`). The one exception is what cargo keeps
under the real `~/.cargo` (the registry and git caches), reached through CARGO_HOME.
Nothing is deleted inside that directory unless it holds the marker file this tool
wrote when it created it; with the directory present and no marker, the tool fails
and deletes nothing. git never runs on the Mac, and no `.git` is sent.

Every ssh call is `BatchMode=yes`, so nothing can prompt. The Mac side is plain POSIX
sh text sent over stdin (no quoting through the Mac's login shell), run by /bin/sh.
Standard library only; Python 3.9 or later.
"""
from __future__ import annotations

import argparse
import hashlib
import io
import os
import re
import secrets
import shlex
import subprocess
import sys
import tarfile
import time
from typing import Dict, Iterable, List, Optional, Sequence, Tuple

DEDICATED = "banto-remote-run"  # under the Mac user's $HOME; never configurable
MARKER_NAME = ".banto-remote-run"
# The marker's first line. A directory is ours only if it carries exactly this.
MARKER_MAGIC = "banto-remote-run marker, written by tools/macrun/macrun.py"

# Exit codes the Mac scripts use, so a failure can be told from the command's own.
EXIT_LINK, EXIT_NO_MARKER, EXIT_NO_DIR, EXIT_LOCKED, EXIT_NOT_OURS, EXIT_ODD_PATH, EXIT_MISMATCH = (
    21, 22, 23, 24, 25, 26, 27)

# The variables an agent or banto reads to find its home. The Mac's login shell sets none
# of them (measured), and `HOME` is replaced as well, so this is a second fence.
UNSET_ON_MAC = ("CLAUDE_CONFIG_DIR", "CODEX_HOME", "BANTO_DATA_DIR", "GEMINI_CLI_HOME")

SSH_BASE = ["ssh", "-o", "BatchMode=yes", "-o", "ConnectTimeout=15",
            "-o", "ServerAliveInterval=30", "-o", "ServerAliveCountMax=6", "-T"]


class MacrunError(Exception):
    """A failure to report in one line and exit 1, with no traceback."""


# ---------------------------------------------------------------------------
# What to send


class Entry:
    """One file to place on the Mac, with its content already normalised."""

    def __init__(self, path: str, data: bytes, executable: bool, mtime: float,
                 link_target: Optional[str] = None) -> None:
        self.path = path
        self.data = data
        self.executable = executable
        self.mtime = mtime
        self.link_target = link_target
        self.sha256 = hashlib.sha256(data).hexdigest() if link_target is None else ""

    @property
    def is_link(self) -> bool:
        return self.link_target is not None


_EOL_LINE = re.compile(rb"^i/(\S*)\s+w/(\S*)\s+attr/(.*?)\s*$")


def normalise_eol(data: bytes, index_eol: str, worktree_eol: str, attr: str) -> bytes:
    """The bytes a checkout on the Mac would hold for this file.

    Git itself says what a file's line endings are (`ls-files --eol`). A file that
    is all CRLF in the working tree while the index holds LF (or nothing yet) is
    an autocrlf checkout, so it goes out as LF: with an LF index, that is what the
    Mac would have after a clone. A file committed with CRLF, one a `.gitattributes`
    rule forces to CRLF, a mixed file and a binary one go out as they are.
    """
    if worktree_eol != "crlf" or index_eol in ("crlf", "mixed", "-text") or "eol=crlf" in attr:
        return data
    return data.replace(b"\r\n", b"\n")


def _git(repo: str, *args: str) -> bytes:
    try:
        done = subprocess.run(["git", "-C", repo, *args], stdout=subprocess.PIPE,
                              stderr=subprocess.PIPE, check=False)
    except FileNotFoundError as err:
        raise MacrunError("git is not on PATH") from err
    if done.returncode != 0:
        raise MacrunError("git %s failed: %s" % (" ".join(args), done.stderr.decode("utf-8", "replace").strip()))
    return done.stdout


def _decode_path(raw: bytes) -> str:
    return os.fsdecode(raw)


def collect(repo: str) -> List[Entry]:
    """Tracked files and untracked files that are not ignored, as the working tree has them.

    A tracked file that was deleted in the working tree is not sent: the Mac gets
    the tree as it is on disk, not as the index has it.
    """
    root = _git(repo, "rev-parse", "--show-toplevel").decode("utf-8", "replace").strip()
    modes: Dict[str, str] = {}
    for rec in _git(root, "ls-files", "-s", "-z").split(b"\0"):
        if not rec:
            continue
        head, _, name = rec.partition(b"\t")
        modes.setdefault(_decode_path(name), head.split()[0].decode())
    entries: List[Entry] = []
    seen = set()
    listing = _git(root, "ls-files", "--eol", "-z", "--cached", "--others", "--exclude-standard")
    for rec in listing.split(b"\0"):
        if not rec:
            continue
        head, _, name = rec.partition(b"\t")
        path = _decode_path(name)
        if path in seen:
            continue
        seen.add(path)
        found = _EOL_LINE.match(head)
        index_eol, worktree_eol, attr = found.groups() if found else ("", "", "")
        index_eol, worktree_eol, attr = (index_eol.decode(), worktree_eol.decode(), attr.decode())
        full = os.path.join(root, path)
        try:
            info = os.lstat(full)
        except FileNotFoundError:
            continue
        if re.search(r"[\n\r\\]", path) or ".." in path.split("/"):
            raise MacrunError("path cannot be sent safely: %r" % path)
        mode = modes.get(path, "100644")
        if mode == "160000":  # a submodule: nothing to send, and no submodule is used here
            continue
        if mode == "120000":
            if os.path.islink(full):
                target = os.readlink(full)
            else:  # a checkout that cannot make symlinks keeps the target as the content
                with open(full, "rb") as handle:
                    target = handle.read().decode("utf-8").strip()
            entries.append(Entry(path, b"", False, info.st_mtime, link_target=target))
            continue
        if os.path.islink(full):
            continue  # an untracked link: not part of what a clone would hold
        with open(full, "rb") as handle:
            data = handle.read()
        data = normalise_eol(data, index_eol, worktree_eol, attr)
        entries.append(Entry(path, data, mode == "100755", info.st_mtime))
    entries.sort(key=lambda e: e.path)
    return entries


def manifest_text(entries: Iterable[Entry]) -> bytes:
    """`shasum -c` input for every regular file, paths relative to the tree root."""
    lines = ["%s  ./%s\n" % (e.sha256, e.path) for e in entries if not e.is_link]
    return "".join(lines).encode("utf-8")


class Remote:
    """What `tree/` on the Mac holds now, as the prep script printed it."""

    def __init__(self, hashes: Dict[str, str], executable: set, links: Dict[str, str]) -> None:
        self.hashes = hashes
        self.executable = executable
        self.links = links


def parse_remote(text: str) -> Remote:
    hashes: Dict[str, str] = {}
    executable: set = set()
    links: Dict[str, str] = {}
    section = ""
    for line in text.splitlines():
        if line.startswith("#"):
            section = line
        elif section == "#files":
            digest, _, path = line.partition("  ")
            if path.startswith("./"):
                hashes[path[2:]] = digest
        elif section == "#executable" and line.startswith("./"):
            executable.add(line[2:])
        elif section == "#links" and line.startswith("./"):
            path, _, target = line.partition("\t")
            links[path[2:]] = target
    return Remote(hashes, executable, links)


def plan_sync(entries: Sequence[Entry], remote: Remote) -> Tuple[List[Entry], List[str]]:
    """What to send, and what to delete, to make the Mac's tree equal to `entries`.

    Only changed files are sent, so that a file that did not change keeps the time
    the Mac gave it when it arrived, and cargo does not rebuild what did not change.
    (Windows modification times are not sent for that reason: a clock on the Mac
    that runs ahead would make a fresh edit look older than the last build.)
    """
    wanted = {e.path for e in entries}
    send: List[Entry] = []
    for e in entries:
        if e.is_link:
            if remote.links.get(e.path) != e.link_target:
                send.append(e)
        elif remote.hashes.get(e.path) != e.sha256 or (e.path in remote.executable) != e.executable:
            send.append(e)
    stale = sorted((set(remote.hashes) | set(remote.links)) - wanted)
    return send, stale


def build_archive(sink, entries: Sequence[Entry], send: Sequence[Entry], stale: Sequence[str]) -> None:
    """A gzip tar stream: `tree/<path>` for each file, plus the manifest and delete list."""
    with tarfile.open(fileobj=sink, mode="w|gz") as archive:
        for e in send:
            member = tarfile.TarInfo("tree/" + e.path)
            member.mtime = int(e.mtime)
            member.uid = member.gid = 0
            member.uname = member.gname = ""
            if e.is_link:
                member.type = tarfile.SYMTYPE
                member.linkname = e.link_target or ""
                member.mode = 0o777
                archive.addfile(member)
            else:
                member.size = len(e.data)
                member.mode = 0o755 if e.executable else 0o644
                archive.addfile(member, io.BytesIO(e.data))
        for name, body in (("manifest.sha256", manifest_text(entries)),
                           ("delete.list", "".join(p + "\n" for p in stale).encode("utf-8"))):
            member = tarfile.TarInfo(name)
            member.size = len(body)
            member.mtime = int(time.time())
            member.mode = 0o644
            archive.addfile(member, io.BytesIO(body))


# ---------------------------------------------------------------------------
# The scripts that run on the Mac. Plain POSIX sh, sent on stdin.

PRELUDE = """\
set -eu
umask 022
if [ -z "${HOME:-}" ] || [ ! -d "$HOME" ]; then echo "macrun: HOME is not usable on the Mac" >&2; exit 30; fi
D="$HOME/@DIR@"
MARK="$D/@MARKER@"
MAGIC='@MAGIC@'
refuse_link() {
  if [ -L "$D" ]; then echo "macrun: $D is a symbolic link; refusing to touch it" >&2; exit @LINK@; fi
}
require_marker() {
  refuse_link
  if [ ! -d "$D" ]; then echo "macrun: $D does not exist" >&2; exit @NODIR@; fi
  if [ -L "$MARK" ] || [ ! -f "$MARK" ] || [ "$(head -n 1 "$MARK")" != "$MAGIC" ]; then
    echo "macrun: $D exists but holds no marker file written by this tool; nothing was deleted. Move or remove it by hand." >&2
    exit @NOMARK@
  fi
}
require_lock() {
  if [ "$(sed -n 1p "$D/lock/owner" 2>/dev/null || true)" != '@TOKEN@' ]; then
    echo "macrun: the lock on $D is not this run's" >&2; exit @NOTOURS@
  fi
}
"""

PREP = """\
refuse_link
if [ -e "$D" ]; then
  require_marker
else
  mkdir "$D"
  printf '%s\\n' "$MAGIC" > "$MARK"
fi
if ! mkdir "$D/lock" 2>/dev/null; then
  echo "macrun: another run holds the lock on $D (since $(sed -n 2p "$D/lock/owner" 2>/dev/null || echo unknown))." >&2
  echo "macrun: if no run is active, 'macrun.py unlock' removes it." >&2
  exit @LOCKED@
fi
printf '%s\\n%s\\n' '@TOKEN@' "$(date '+%Y-%m-%d %H:%M:%S')" > "$D/lock/owner"
rm -rf -- "$D/tmp"
mkdir -p "$D/tree" "$D/home" "$D/target" "$D/tmp"
rm -f -- "$D/manifest.sha256" "$D/delete.list" "$D/run.sh"
cd "$D/tree"
echo '#files'
find . -type f -exec shasum -a 256 {} +
echo '#executable'
find . -type f -perm -100 -print
echo '#links'
find . -type l -exec sh -c 'for f in "$@"; do printf "%s\\t%s\\n" "$f" "$(readlink "$f")"; done' _ {} +
"""

RUN = """\
require_marker
require_lock
cd "$D/tree"
if [ -f "$D/delete.list" ]; then
  while IFS= read -r p; do
    case "$p" in
      ''|/*|..|../*|*/..|*/../*) echo "macrun: refusing the path '$p' in the delete list" >&2; exit @ODDPATH@ ;;
    esac
    rm -f -- "$D/tree/$p"
  done < "$D/delete.list"
  find "$D/tree" -mindepth 1 -type d -empty -delete
fi
bad=$(shasum -a 256 -c "$D/manifest.sha256" 2>&1 | grep -v ': OK$' || true)
if [ -n "$bad" ]; then
  echo "macrun: the tree on the Mac does not match what was sent:" >&2
  echo "$bad" | head -n 10 >&2
  exit @MISMATCH@
fi
have=$(find . -type f | wc -l | tr -d ' ')
sent=$(wc -l < "$D/manifest.sha256" | tr -d ' ')
if [ "$have" != "$sent" ]; then
  echo "macrun: the Mac has $have files in the tree, $sent were sent" >&2
  exit @MISMATCH@
fi
cat > "$D/run.sh" <<'@EOF@'
D="$HOME/@DIR@"
echo $$ > "$D/run.pid"
trap 'rm -f "$D/run.pid"' EXIT
CARGO_HOME="${CARGO_HOME:-$HOME/.cargo}"
RUSTUP_HOME="${RUSTUP_HOME:-$HOME/.rustup}"
export CARGO_HOME RUSTUP_HOME
unset @UNSET@
export CARGO_TARGET_DIR="$D/target" TMPDIR="$D/tmp" HOME="$D/home"
cd "$D/tree" || exit 97
@COMMAND@
@EOF@
exec "$SHELL" -l -c 'exec /bin/sh "$HOME/@DIR@/run.sh"' < /dev/null
"""

RELEASE = """\
require_marker
require_lock
rm -rf -- "$D/lock"
"""

STOP = """\
require_marker
if [ ! -f "$D/run.pid" ]; then echo "macrun: no run is recorded"; exit 0; fi
pid=$(cat "$D/run.pid")
case "$(ps -o command= -p "$pid" 2>/dev/null || true)" in
  *"@DIR@/run.sh"*) ;;
  *) echo "macrun: pid $pid is not a macrun command; not signalling it"; rm -f "$D/run.pid"; exit 0 ;;
esac
pgid=$(ps -o pgid= -p "$pid" | tr -d ' ')
kill -TERM -- "-$pgid"
echo "macrun: sent TERM to process group $pgid"
"""

UNLOCK = """\
require_marker
if [ -f "$D/run.pid" ] && ps -p "$(cat "$D/run.pid")" > /dev/null 2>&1; then
  echo "macrun: a command is still running (pid $(cat "$D/run.pid")); 'stop' it first" >&2; exit @LOCKED@
fi
rm -rf -- "$D/lock"
rm -f -- "$D/run.pid"
echo "macrun: lock removed"
"""

PURGE = """\
require_marker
if [ -d "$D/lock" ]; then echo "macrun: a run holds the lock; 'stop' and 'unlock' first" >&2; exit @LOCKED@; fi
rm -rf -- "$D"
echo "macrun: removed $D"
"""

CHECK = """\
echo "host: $(uname -srm)"
echo "shell: $SHELL"
echo "free: $(df -h "$HOME" | tail -n 1 | awk '{print $4}') on $(df -h "$HOME" | tail -n 1 | awk '{print $1}')"
"$SHELL" -l -c 'for t in cargo rustc git tar shasum; do printf "%s: " "$t"; command -v "$t" || echo MISSING; done; cargo --version; rustc --version' < /dev/null
if [ -L "$D" ]; then echo "dedicated directory: $D is a symbolic link (the tool will refuse it)"
elif [ ! -e "$D" ]; then echo "dedicated directory: $D does not exist yet (the first run creates it)"
elif [ -f "$MARK" ] && [ ! -L "$MARK" ] && [ "$(head -n 1 "$MARK")" = "$MAGIC" ]; then
  echo "dedicated directory: $D, marked"
  if [ -d "$D/lock" ]; then echo "lock: held since $(sed -n 2p "$D/lock/owner" 2>/dev/null || echo unknown)"; else echo "lock: free"; fi
else echo "dedicated directory: $D exists WITHOUT the marker (the tool will refuse it and delete nothing)"
fi
"""


def render(*parts: str, token: str = "", command: str = "") -> bytes:
    text = PRELUDE + "".join(parts)
    heredoc = "MACRUN_EOF_" + (token or "x")
    swaps = {
        "@DIR@": DEDICATED, "@MARKER@": MARKER_NAME, "@MAGIC@": MARKER_MAGIC, "@TOKEN@": token,
        "@LINK@": str(EXIT_LINK), "@NOMARK@": str(EXIT_NO_MARKER), "@NODIR@": str(EXIT_NO_DIR),
        "@LOCKED@": str(EXIT_LOCKED), "@NOTOURS@": str(EXIT_NOT_OURS), "@ODDPATH@": str(EXIT_ODD_PATH),
        "@MISMATCH@": str(EXIT_MISMATCH), "@UNSET@": " ".join(UNSET_ON_MAC), "@EOF@": heredoc,
    }
    for key, value in swaps.items():
        text = text.replace(key, value)
    # The command goes in last, after the placeholders: it is the one part that may
    # contain an `@` of its own.
    text = text.replace("@COMMAND@", command)
    if command and heredoc in command:
        raise MacrunError("the command contains the here-document delimiter")
    return text.encode("utf-8")


# ---------------------------------------------------------------------------
# ssh


def explain_ssh_failure(stderr: str, host: str) -> Optional[str]:
    """A sentence for a failure to reach the Mac, or None when ssh got through."""
    if "Could not resolve hostname" in stderr or "Name or service not known" in stderr:
        return ("cannot resolve %s: the Mac may be asleep, or on another network "
                "(a .local name is found through mDNS, which fails when the Mac sleeps)" % host)
    if re.search(r"timed out|No route to host|Network is unreachable|Host is down", stderr):
        return "cannot reach %s: no answer (asleep, or on another network)" % host
    if "Connection refused" in stderr:
        return "%s refuses connections: Remote Login is probably off on the Mac" % host
    if "Permission denied" in stderr:
        return "%s did not accept the key (BatchMode: no password is ever asked)" % host
    if "REMOTE HOST IDENTIFICATION HAS CHANGED" in stderr or "Host key verification failed" in stderr:
        return "the host key of %s is not the one known; check it before anything else" % host
    if "Connection closed" in stderr or "kex_exchange_identification" in stderr:
        return "%s closed the connection during login" % host
    return None


class Ssh:
    def __init__(self, host: str, identity: Optional[str]) -> None:
        if not host or host.startswith("-") or any(c.isspace() for c in host):
            raise MacrunError("the SSH target is empty or malformed (--host or BANTO_MAC_HOST)")
        self.host = host
        self.base = list(SSH_BASE)
        if identity:
            self.base += ["-i", identity]

    def argv(self, remote: str) -> List[str]:
        return self.base + [self.host, remote]

    def capture(self, script: bytes, remote: str = "/bin/sh -s") -> Tuple[int, str, str]:
        """Run a script, collect its output. Retries once if the name did not resolve:
        nothing was sent then, and mDNS is known to miss once after the Mac sleeps."""
        for attempt in (1, 2):
            done = subprocess.run(self.argv(remote), input=script, stdout=subprocess.PIPE,
                                  stderr=subprocess.PIPE, check=False)
            err = done.stderr.decode("utf-8", "replace")
            if attempt == 1 and "Could not resolve hostname" in err:
                time.sleep(2)
                continue
            break
        return done.returncode, done.stdout.decode("utf-8", "replace"), err

    def fail_reason(self, code: int, err: str) -> str:
        said = explain_ssh_failure(err, self.host) if code == 255 else None
        return said or (err.strip() or "ssh exited %d" % code)


def script_failure(ssh: Ssh, code: int, err: str) -> MacrunError:
    reason = ssh.fail_reason(code, err)
    return MacrunError(reason[len("macrun: "):] if reason.startswith("macrun: ") else reason)


# ---------------------------------------------------------------------------
# Commands


def say(text: str) -> None:
    print("[macrun] " + text, file=sys.stderr, flush=True)


def cmd_check(ssh: Ssh, _args: argparse.Namespace) -> int:
    code, out, err = ssh.capture(render(CHECK))
    if code != 0:
        raise script_failure(ssh, code, err)
    sys.stdout.write(out)
    return 0


def release(ssh: Ssh, token: str) -> None:
    code, _out, err = ssh.capture(render(RELEASE, token=token))
    if code != 0:
        say("could not release the lock (%s); 'unlock' removes it" % (err.strip() or "exit %d" % code))


def cmd_run(ssh: Ssh, args: argparse.Namespace) -> int:
    words = list(args.command)
    if words and words[0] == "--":
        words = words[1:]
    if not words:
        raise MacrunError("no command given: macrun.py run -- <command>")
    command = words[0] if len(words) == 1 else shlex.join(words)
    entries = collect(args.repo)
    say("%d files in the tree" % len(entries))
    token = secrets.token_hex(8)
    code, out, err = ssh.capture(render(PREP, token=token))
    if code != 0:
        raise script_failure(ssh, code, err)
    try:
        send, stale = plan_sync(entries, parse_remote(out))
        say("sending %d changed or new files, removing %d" % (len(send), len(stale)))
        proc = subprocess.Popen(ssh.argv("tar -x -m -z -f - -C " + DEDICATED),
                                stdin=subprocess.PIPE, stderr=subprocess.PIPE)
        assert proc.stdin is not None and proc.stderr is not None
        try:
            build_archive(proc.stdin, entries, send, stale)
            proc.stdin.close()
        except (BrokenPipeError, OSError):
            pass  # the reason is on ssh's stderr, read below
        tar_err = proc.stderr.read().decode("utf-8", "replace")
        if proc.wait() != 0:
            raise MacrunError("sending the tree failed: " + ssh.fail_reason(proc.returncode, tar_err))
        say("running on the Mac: " + command)
        started = time.time()
        runner = subprocess.Popen(ssh.argv("/bin/sh -s"), stdin=subprocess.PIPE)
        assert runner.stdin is not None
        try:
            runner.stdin.write(render(RUN, token=token, command=command))
            runner.stdin.close()
        except (BrokenPipeError, OSError):
            pass
        try:
            status = runner.wait()
        except KeyboardInterrupt:
            say("interrupted; stopping the command on the Mac")
            ssh.capture(render(STOP))
            runner.wait()
            status = 130
        if status == 255:
            say("ssh itself may have failed (exit 255); the command's own status is unknown")
        say("exit status %d after %.0f s" % (status, time.time() - started))
        return status
    finally:
        release(ssh, token)


def simple_script(ssh: Ssh, script: str) -> int:
    code, out, err = ssh.capture(render(script))
    sys.stdout.write(out)
    sys.stderr.write(err)
    return code


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(description="Send this working tree to a Mac over SSH and run a command there.")
    parser.add_argument("--host", default=os.environ.get("BANTO_MAC_HOST", ""),
                        help="SSH destination (default: $BANTO_MAC_HOST)")
    parser.add_argument("--identity", default=os.environ.get("BANTO_MAC_SSH_IDENTITY", ""),
                        help="key file for ssh -i (default: $BANTO_MAC_SSH_IDENTITY, else ssh's own choice)")
    parser.add_argument("--repo", default=".", help="the working tree to send (default: the current directory)")
    sub = parser.add_subparsers(dest="action", required=True)
    sub.add_parser("check", help="reach the Mac and report; changes nothing")
    run = sub.add_parser("run", help="sync the tree, run a command in it, print its output, exit with its status")
    run.add_argument("command", nargs=argparse.REMAINDER, help="-- then the command (one string is shell text)")
    sub.add_parser("stop", help="end the command a run started (TERM to its process group)")
    sub.add_parser("unlock", help="remove a lock left behind by a run that died")
    sub.add_parser("purge", help="delete the dedicated directory, if it carries the marker")
    return parser


def main(argv: Optional[Sequence[str]] = None) -> int:
    args = build_parser().parse_args(argv)
    try:
        ssh = Ssh(args.host, args.identity or None)
        if args.action == "check":
            return cmd_check(ssh, args)
        if args.action == "run":
            return cmd_run(ssh, args)
        scripts = {"stop": STOP, "unlock": UNLOCK, "purge": PURGE}
        return simple_script(ssh, scripts[args.action])
    except MacrunError as err:
        print("macrun: %s" % err, file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
