# Releasing banto

For the maintainer. A release is a tag; the workflow
([.github/workflows/release.yml](../.github/workflows/release.yml)) does the building
and leaves a **draft** release. Publishing is a deliberate step by hand, after the
checks below, and it publishes the exact files the workflow produced.

## 1. Version and tag

1. Bump `version` under `[workspace.package]` in the root `Cargo.toml` (and let
   `Cargo.lock` follow: the workflow builds with `--locked`).
2. Move the five `version` requirements that sit beside the `path` dependencies in
   the crate manifests to the new version as well. A
   `path` dependency with a `version` is checked against the version it finds, so they
   do not follow the workspace version by themselves.
3. Write the release notes in English in `docs/release-notes/v<version>.md`, using the
   Cargo version exactly, including any prerelease suffix (for example,
   `docs/release-notes/v0.2.0-rc.1.md`). This file becomes the draft release body.
   In release notes and commit bodies, say what was checked rather than who checked it
   (do not write phrases such as "the operator checked").
   Under "Fixed" list only a fault that a user of the previous release could have met; a fault in a
   feature that is new in this release, found and mended before it ships, belongs to that feature's
   entry under "New", written as the feature works now, and the release does not tell how it got there.
4. Commit the version changes and release notes before tagging, then tag `v<version>`
   and push the tag. The tag **must equal Cargo's version
   exactly**, prerelease suffix included: tag `v0.2.0-rc.1` needs version `0.2.0-rc.1`.
   The first job fails otherwise, because `banto --version` prints the Cargo version and
   a binary must not name a different release than the page it is downloaded from. A tag
   with a `-` in it becomes a prerelease. Push the tag with git, not from GitHub's "Draft
   a new release" page: v0.1.0 was first tagged there, which also published an empty
   release for the tag, and the workflow's own draft step would have failed on it.

You can rehearse everything except the draft without a tag: run the workflow by hand
(`workflow_dispatch`). It uses a throwaway tag name and stops before attesting and
drafting. It still checks for the notes file named after the Cargo version, so commit
the notes before rehearsing.

## 2. What the workflow does

1. Checks the tag against the `banto` crate's version and requires the corresponding
   release notes file (also on a tagless rehearsal).
2. Builds `--release --locked` for `x86_64-pc-windows-msvc`, `x86_64-unknown-linux-gnu`
   (on Ubuntu 22.04, so the glibc floor is 2.35; the step fails if the binary needs a
   newer one and writes the real floor to the job summary) and `aarch64-apple-darwin`,
   with `BANTO_BUILD_COMMIT` set to the commit (`crates/banto/build.rs` uses a value
   already in the environment in preference to asking git, cut to 12 characters; the
   `dirty=` field of the pane log's start line is always git's, so a release from the
   workflow's clean checkout says `no`). On Windows it also runs an
   informational Microsoft Defender scan of the built `banto.exe` and writes the result
   and the definitions version to the job summary.
3. Packs `banto-<tag>-<target>.zip` / `.tar.gz` (the single binary at the root), fails if
   an archive holds anything else, and writes `SHA256SUMS`.
4. Runs `install.ps1` (Windows PowerShell 5.1 and 7) and `install.sh` (Linux, macOS)
   from the checkout against those archives in an empty home: install, upgrade in
   place, refusal while a banto runs, refusal to overwrite a file that is not a banto
   (one that answers `--version` with something else), replacing an old banto, refusal
   on a wrong checksum. The upgrade runs once with the new banto on `PATH` (replaced where
   it is) and the refusals run against `BANTO_INSTALL_DIR` and `PATH`. A small stand-in
   program plays the old banto. Not in CI, only tested by hand: a new binary that
   does not run or hangs past 10 seconds (the run-before-replace refusal), links and
   junctions, the warning about more than one banto on `PATH`, the `PATH` hint and its
   quoting, and the cleanup of stale staging files.
5. Attests the three archives (build provenance, `actions/attest`).
6. Creates a **draft** release with the archives, `SHA256SUMS`, `install.sh` and
   `install.ps1`, using the committed notes file as its body.

The actions the workflows use are pinned by `.github/workflows/actions.lock`, not by their
`uses:` lines. When you change an action's version there (or add an action), run
`gh actions-lock` and commit the lock with the workflow; `gh actions-lock --verify` checks
it without writing.

## 3. The gate before publishing

The Audit run of the version commit must be green: the bump changes `Cargo.lock`, so
pushing it to `main` starts one ([audit.yml](../.github/workflows/audit.yml)); if only the
tag was pushed, run it by hand with the tag as `ref`. If it is red, bump the crate (a new
tag, as below), or write the reason in `.cargo/audit.toml` and ignore the advisory there.

Do these on the draft's own files. **Never rebuild between the gate and publishing**: what
you checked must be the bytes users get. If a check fails, fix the cause and start again
with a new tag; do not edit the draft's assets. A run that fails before it drafts has put
nothing where anyone can download it, so there the tag can move instead: fix the cause on
`main`, rehearse with `workflow_dispatch`, then `git tag -f v<version> <fixed commit>` and
`git push -f origin v<version>` (v0.1.0 went out this way after its first run failed in a
test step).

Code scanning must have no open alert. GitHub's CodeQL default setup is on for the
workflows only (`actions`), and it runs on each push to `main` and weekly. Work lands here
without a pull request, so a new alert may show nowhere but the Security tab: read the
list here, and after changing a workflow. Fix each one, or dismiss it with the reason in
its comment.

```sh
gh api "repos/kt81/banto/code-scanning/alerts?state=open" --jq '.[] | .rule.id + " " + .most_recent_instance.location.path'
gh api repos/kt81/banto/code-scanning/default-setup --jq .languages   # ["actions"]
```

Rust and Python are left out on purpose. Measured on 0.10.1 with CodeQL 2.27.7 and the
default suite: 29 alerts for Rust, none a real fault and 28 of them in tests, with the
code behind `cfg(windows)` and `cfg(macos)` not scanned at all; one for Python, false. Try
Rust again when banto listens on more than loopback or gains an HTTP client.

### a. Defender scan of the Windows archive

Download `banto-<tag>-x86_64-pc-windows-msvc.zip` from the draft, extract it into a
scratch directory, and scan the exe (this ignores exclusions and takes no action):

```powershell
& "$env:ProgramFiles\Windows Defender\MpCmdRun.exe" -Scan -ScanType 3 -File <path-to-banto.exe> -DisableRemediation
```

It reports whether it found a threat. On a clean file it printed "found no threats" and
exited 0 (observed on a scratch file); the exit code for a detection was not observed, so
read the output rather than trust the code alone. Write down the definitions version
(`(Get-MpComputerStatus).AntivirusSignatureVersion`).

Windows installation is checked before the draft by CI's `install.ps1` job on
`windows-latest` and after publishing by the documented one-liner in section 4;
SmartScreen's response to browser downloads is not checked for every release.

macOS installation is checked before the draft by CI's `install.sh` job on
`macos-latest`, which runs the archive's binary only as far as `--version`. Panes,
file watch, drawing and input on macOS are covered by daily use of a build of main
on the maintainer's Mac, not of the release's binary; Gatekeeper's response is not
checked for every release.

### b. If Defender flags anything

Do not publish. Submit the file at
<https://www.microsoft.com/en-us/wdsi/filesubmission> as a software developer, and
record the incident in [notes/windows-defender.md](notes/windows-defender.md) using its
template. Publish once it is cleared, or decide knowingly to publish with the risk
written on the release page; never tell users to add an exclusion.

## 4. Publish

Publish the draft in the GitHub UI. The one-line installs use
`releases/latest/download/...`, which only resolves once a release is published (and is
not a prerelease), so check both lines against the published release straight away, and
check one archive with `gh attestation verify <archive> --repo kt81/banto`.
