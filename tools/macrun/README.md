# macrun

Sends this working tree from a Windows (or any) machine to a Mac over SSH, runs a
command there, and brings the output and the exit status back. It exists so that a
change can be tested on macOS (`cargo test --workspace`, the scenarios) without a
second session on the Mac.

Requirements: Python 3.9 or later, standard library only; `ssh` and `git` on the
sending machine. On the Mac: Remote Login on, `cargo` found by the login shell, and
the `tar` and `shasum` macOS ships. The Mac must be awake, and reachable at the name
you give.

## Running it

The SSH target is `--host` or `$BANTO_MAC_HOST`: whatever `ssh` takes as a
destination (a `Host` alias works). Nothing about the Mac, its user or its key is
kept in the repository. `--identity <file>` (or `$BANTO_MAC_SSH_IDENTITY`) passes
`ssh -i`; without it ssh picks its default key.

```powershell
$env:BANTO_MAC_HOST = "<ssh target>"
python tools/macrun/macrun.py check                                   # reach it, change nothing
python tools/macrun/macrun.py run -- cargo test --workspace           # send, run, print, exit with its status
python tools/macrun/macrun.py run -- "cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings"
python tools/macrun/macrun.py run -- cargo test -p banto --test e2e   # the scenarios
```

```sh
export BANTO_MAC_HOST='<ssh target>'
python3 tools/macrun/macrun.py run -- cargo test --workspace
```

- `run -- <command>`: one argument is shell text (use it for `&&`, pipes and
  quotes); several are joined with POSIX quoting. The command is run by `/bin/sh`
  inside the copy of the tree, started through the Mac user's login shell so that
  `cargo` is on `PATH`. Its output comes back as it is produced, and the tool exits
  with its status. Standard input is empty. Run from the repository root, or pass
  `--repo <dir>`.
- `check`: connects, prints the Mac's OS, shell, free space and where `cargo`,
  `rustc`, `git`, `tar` and `shasum` are, and what state the dedicated directory
  is in. Creates nothing.
- `stop`: ends the command a `run` started (TERM to its process group; the `run`
  it ends reports 255 or 143, since its SSH session dies with it). Ctrl-C on a `run`
  is meant to do the same but has not been exercised. Without it a cargo started
  over SSH keeps going on the Mac after the connection drops.
- `unlock`: removes the lock a `run` that died left behind. Refuses while its
  command is still running.
- `purge`: deletes the whole dedicated directory (only if it carries the marker,
  and not while a run holds the lock). The way to leave the Mac as it was.

Exit status: the command's own, except `1` for a failure before it started (and
`130` after Ctrl-C). The tool's own failures on the Mac use 21 to 27 and 30, which a
command could also return; the message says which. `255` is ssh failing. When the
Mac cannot be reached the message says so (asleep or another network, Remote Login
off, key not accepted, host key changed) and the tool stops. A name that did not
resolve is tried once more, since a `.local` name can miss once right after the Mac
wakes.

## Running the scenarios with the real agents

The login shell does not have `claude` or `codex` on its `PATH` (they are put there
by `~/.zshrc`, which a login shell does not read), so the scenarios that run the
real agents print `skipped:` and pass. To run them:

```sh
python3 tools/macrun/macrun.py run -- 'PATH=/Users/<user>/.local/bin:$PATH BANTO_E2E_REQUIRE=claude,codex cargo test -p banto --test e2e'
```

- Name the directory by its real path. `run` points `HOME` at the dedicated
  directory, so `$HOME/.local/bin` would be an empty one. Keep `:$PATH`: it holds
  `cargo` and `rustc`, which the stand-in `crit` needs.
- `BANTO_E2E_REQUIRE` turns a missing agent into a failure, so a wrong `PATH` cannot
  pass as a skip.
- `claude` and `codex` there are the Mac user's own installed executables (symlinks
  to the real binaries, not wrappers), so a scenario runs whichever version is
  installed. Each scenario puts the agent's home, its temporary files and its
  `PATH` inside its own world; none of this was seen to write in the Mac user's
  `~/.claude`, `~/.codex` or `~/.local` (a before-and-after listing of those and
  of `~/.cache` and `/private/tmp` was identical).

## What goes where

What is sent: every file git tracks, and every untracked file that is not ignored,
as the working tree has it now (uncommitted edits included; a tracked file deleted
in the working tree is not sent). No `.git` is sent and git never runs on the Mac.
Only files that differ from what the Mac holds are sent, and what the Mac holds is
compared by SHA-256 each time, so a file edited on the Mac is put back.

The Mac is written only under one directory, fixed in `macrun.py` (`DEDICATED`;
no option or variable moves it):

```
~/banto-remote-run/
  .banto-remote-run   the marker: the tool's own first line, nothing else counts
  tree/               the copy of the working tree
  target/             CARGO_TARGET_DIR
  home/               the HOME the command sees
  tmp/                the TMPDIR the command sees (emptied at the start of each run)
  lock/ run.pid       one run at a time; the running command's pid
  manifest.sha256 delete.list run.sh   the last run's inputs
```

The one exception is what cargo keeps in the real `~/.cargo` (the registry and git
caches), which the command still uses through `CARGO_HOME`; `RUSTUP_HOME` stays real
too, so no toolchain is downloaded again.

The command is a program run as the Mac's user, so these are fences and not a
sandbox. `HOME`, `TMPDIR` and `CARGO_TARGET_DIR` point into the directory, and
`CLAUDE_CONFIG_DIR`, `CODEX_HOME` and `BANTO_DATA_DIR` are unset, so a test that
looks for an agent's home, banto's config or the temp directory finds the stand-ins.
A command that names another path writes there. Do not start Claude Code, Codex,
agy or banto's UI on the Mac through this tool; scenarios that need an agent are
for a separate decision.

## What is deleted, and when

- Only inside `~/banto-remote-run`, and only when the directory holds the marker
  file this tool wrote when it created it. A directory that exists without it (or
  is a symbolic link) is refused: nothing is deleted and the run fails (exit 22).
  `run`, `stop`, `unlock` and `purge` all check it first.
- Files that are no longer in the tree are removed from `tree/`, by paths that were
  checked (no `..`, nothing absolute); emptied directories go with them.
- Before a command starts, the Mac checks every file's SHA-256 and the count of
  files against what was sent, and does not run the command if they differ.

## Line endings

A Windows checkout with `core.autocrlf=true` holds CRLF where the repository holds
LF. Git is asked what each file is (`git ls-files --eol`): a file that is CRLF in
the working tree and LF in the index (or untracked) is sent as LF, which is what a
clone on the Mac holds, so `cargo fmt --check` and tests that read files see the
same bytes. A file committed with CRLF, one a `.gitattributes` rule forces to CRLF,
a file with mixed endings and a binary one are sent untouched. The hashes the Mac
verifies are of the bytes sent.

## Stopping access

The tool needs only the key it connects with and Remote Login. To cut it off:

- On the Mac, delete the line for that key from `~/.ssh/authorized_keys`. **As long
  as the key is the operator's everyday key and not one made for this, deleting its
  line also ends the operator's own access with it.** With a dedicated key, only the
  tool's access ends.
- Or turn Remote Login off (System Settings, General, Sharing). That ends every
  SSH login, the operator's too.
- Where the key sits in `ssh-agent`, `ssh-add -d <key>` removes it from the agent.
- To leave nothing behind on the Mac, run `purge` first.

Anyone who can run commands on the sending machine as its user can use the key, so
the Mac's whole user account is within reach of that machine's sessions. The tool's
fences keep a careless command out of the operator's files; they do not keep a
determined one out.

## Tests

```sh
python3 -m unittest discover -s tools/macrun/tests
```

The parts that run on the Mac are plain `sh`, so the tests run them here with `HOME`
pointed at a scratch directory (marker, lock, deletions, the manifest check). They
need `sh` and `shasum` and skip without. The transport is not tested: that is
`check` and `run` against a real Mac.
