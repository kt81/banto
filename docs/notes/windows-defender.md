# Windows Defender and banto.exe (2026-11-06, 2026-11-18)

A record of what Microsoft Defender has done to banto, kept so the next incident can
be compared with this one. It states what happened and nothing about why Defender
decided it.

## 2026-11-06: a flagged release build

All times are JST (UTC+9), as the maintainer recorded them.

| Time | What happened |
|---|---|
| 16:40:19 | Microsoft Defender real-time protection detected `Trojan:Win32/Bearfoos.A!ml` — an ML detection — on the operator's locally built **release** `banto.exe` in the operator's dogfood directory, and on its five running processes. |
| 16:40:40 | Remediated. banto and every session it was hosting ended with it. |
| 16:43:03 | Detected again when the file was copied back into place. |
| 16:53:44 | An exclusion for the dogfood directory was added. |

Also:

- The **debug** build was not flagged.
- The detection came with a Defender definitions update the same day.
- The file was reported to Microsoft.
- On 2026-11-30 the operator reported that Microsoft had judged the submitted binary clean.

Defender acting on banto is therefore not a warning but the end of the process: banto
hosts its sessions itself, so they end with it.

## 2026-11-18: a release build scanned clean

The release build of that day scanned clean with definitions **1.463.347.0**:

```powershell
& "$env:ProgramFiles\Windows Defender\MpCmdRun.exe" -Scan -ScanType 3 -File <path-to-banto.exe> -DisableRemediation
```

`-ScanType 3` is a custom scan of one file, `-DisableRemediation` makes it report and
take no action, and it needs no administrator rights. It **ignores exclusions**, which
is what makes it usable on a machine like the operator's where the dogfood directory is
excluded. Exit code 0 means nothing was found, 2 means a threat was found. To see
whether a directory is excluded: `MpCmdRun.exe -CheckExclusion -Path <directory>`. The
definitions version is `(Get-MpComputerStatus).AntivirusSignatureVersion`.

The release workflow runs the same scan on the freshly built exe and writes the result
to the job summary; it is informational and never blocks (see
[RELEASING.md](../RELEASING.md)).

## 2026-11-18: v0.1.0, the first release

Nothing flagged it at any step. The binary is unsigned.

| Step | What Windows said |
|---|---|
| Workflow scan of the freshly built exe (run 44249173198, hosted runner, real-time protection off), definitions 1.463.351.0 | no threats, exit 0 |
| The draft's zip downloaded with `gh`, extracted, `banto.exe` (sha256 `883ffd827d3bd1a6eca6e0dbecb1cbc076136df67efd7e4e88aac7432208ab6d`) scanned with the command above, definitions 1.463.347.0 | no threats, exit 0; real-time protection (on) did nothing on extraction |
| The operator's machine: the zip downloaded with a browser (whether that directory is covered by an exclusion: unknown), extracted, `banto.exe` started from a terminal | Defender silent; nothing in Windows stopped it (banto itself refused the start, because the operator's own banto held the database) |
| The same exe double-clicked in Explorer | SmartScreen "Windows protected your PC"; "More info" → "Run anyway" started it |
| The draft's `install.ps1` run as `Get-Content -Raw .\install.ps1 \| iex` on the browser-downloaded files | installed; `banto` resolved on `PATH`; nothing from Defender or SmartScreen |

## 2026-11-20: v0.2.0

Nothing flagged it. SmartScreen warned on the first double-click, as for v0.1.0. The binary is unsigned.

| Step | What Windows said |
|---|---|
| Workflow scan of the freshly built exe (run 44743485012, hosted runner), definitions 1.463.386.0 | no threats, exit 0 |
| The draft's zip downloaded with `gh`, checked against `SHA256SUMS`, extracted, `banto.exe` (sha256 `9a106d7ff2323f4459f665bb0cb8de27c13934ac9cddfc9583a053a64aabfa82`) scanned with the command above, definitions 1.463.379.0 | no threats, exit 0 |
| The operator's machine: the zip downloaded with a browser, `banto.exe` double-clicked in Explorer | SmartScreen warned the first time and started it once allowed; the second time it did not warn (banto itself refused the start, because the operator's own banto held the database) |
| The same exe started from a terminal | unknown for a first start: it was started only after the Explorer start, when SmartScreen no longer warned |
| The draft's `install.ps1` | not run for this release |

## 2026-11-23: v0.3.0

Nothing flagged it, and this time SmartScreen did not warn on the double-click either.
The binary is unsigned.

| Step | What Windows said |
|---|---|
| Workflow scan of the freshly built exe (run 45136256939, hosted runner, real-time protection off), definitions 1.463.335.0 | no threats, exit 0 |
| The operator's machine: the draft's zip downloaded with a browser into a directory under Downloads (whether an exclusion covers it: not checked), matching `SHA256SUMS`, extracted, `banto.exe` (sha256 `e9224729175b253a9d73128897327441ecb5fd62eb4d88af1cbd43d57b18e034`) scanned with the command above, definitions 1.463.424.0 | no threats |
| The same exe started from a terminal and double-clicked in Explorer | Defender and SmartScreen silent |
| The draft's `install.ps1` run as `Get-Content -Raw .\install.ps1 \| iex` on the browser-downloaded files, with `BANTO_INSTALL_DIR` set to a scratch directory | it found the existing install in `~\.local\bin`, ignored `BANTO_INSTALL_DIR` (one banto per machine) and upgraded that one in place, 0.1.0 to 0.3.0; nothing from Defender or SmartScreen |

## 2026-11-24: v0.4.0

Nothing flagged it. SmartScreen warned on the double-click, as for v0.1.0. The binary
is unsigned.

| Step | What Windows said |
|---|---|
| Workflow scan of the freshly built exe (run 45399545495, hosted runner), definitions 1.463.448.0 | no threats, exit 0 |
| The draft's zip fetched with `gh release download` (no web mark), `banto.exe` (sha256 `4b01019a894f2df67a2a0cc17c927bbcdb8e38e7221878d6e08de87e717c1261`) scanned with the command above, definitions 1.463.440.0 | no threats, exit 0 |
| The operator's machine: the draft's zip downloaded with a browser, extracted, the exe scanned explicitly | no threats |
| The same exe double-clicked in Explorer | SmartScreen warned; Defender silent |
| The same exe started from a terminal | unknown |
| The draft's `install.ps1` | unknown |

## 2026-11-30: v0.5.0

Release run 46418367057 for tag `v0.5.0` at commit
`ed7b33baf210ecc1eef81113566e89b2a53c23a5` succeeded in every job, including
attestation and the draft.

| Step | Result |
|---|---|
| The draft's `banto-v0.5.0-x86_64-pc-windows-msvc.zip` | SHA-256 `aa1423ab33259916421527cfc0ec55453cdabe1c96e4520e80fc2869a4a5cef3`, matching `SHA256SUMS` |
| Extracted `banto.exe` | SHA-256 `E6DAACBE86AC8DA407E8BCD8C46AB8A8BF6F8E10BBB93CF49279F17058B76CFC` |
| `MpCmdRun -Scan -ScanType 3 -File <exe> -DisableRemediation`, definitions 1.463.537.0 (updated 2026-11-30 09:53) | "found no threats", exit 0 |
| `banto.exe --version` | `banto 0.5.0 (commit ed7b33baf210, schema 25)` |

## How to record the next one

Add a section like the ones above, with a heading of the date. Copy this table and fill
it in; leave a field as `unknown` rather than guessing.

| Field | Value |
|---|---|
| Date and time (with zone) | |
| Detection name (exactly as Defender prints it) | |
| Where it fired (real-time protection, scheduled scan, SmartScreen, on download, on copy) | |
| Definitions version (`AntivirusSignatureVersion`) | |
| File and its sha256 (`Get-FileHash`) | |
| Build (release tag or commit, who built it, release or debug, signed or not) | |
| What Defender did (quarantined, removed, blocked, only warned) | |
| What it took with it (processes ended, sessions lost) | |
| Does `MpCmdRun -Scan -ScanType 3 -File <exe> -DisableRemediation` flag the same file now | |
| Reported to Microsoft (date, submission id), outcome | |
| Outcome (cleared by a definitions update, exclusion added, build changed, ...) | |
