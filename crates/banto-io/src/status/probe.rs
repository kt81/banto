//! PID liveness (and ancestry) behind a mockable trait.

use std::collections::HashSet;

use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};

use super::LiveSession;

/// Checks whether a process id refers to a live process, and its parentage.
///
/// Kept behind a trait so unit tests can substitute a mock instead of
/// touching real processes.
pub trait ProcessProbe {
    /// Return `true` if a process with `pid` is currently alive.
    fn is_alive(&self, pid: u32) -> bool;

    /// The parent process id of `pid`, if it could be determined (the
    /// process may no longer exist, or the platform may not expose this).
    /// Used to recognize a brigade member's `claude` process even when it
    /// isn't banto's own direct PTY child — see [`ancestry_reaches`].
    fn parent_pid(&self, pid: u32) -> Option<u32>;

    /// True if `pid` is alive **and**, when identity can be established, it
    /// is provably the same process that recorded `proc_start` — the
    /// `procStart` field Claude Code itself writes to
    /// `sessions/<pid>.json` (see `crate::status::live::LiveSession`).
    ///
    /// A bare [`Self::is_alive`] only answers "does some process own this
    /// pid right now", which a pid recycled after a crash/kill can answer
    /// `true` for even though it is a completely unrelated process — a risk
    /// this crate's own audit flagged as more likely on Linux/WSL, which
    /// recycles pids far faster than Windows typically does. This method
    /// closes that gap where possible.
    ///
    /// Falls back to [`Self::is_alive`] whenever identity can't be
    /// established: `proc_start` fails to parse, or this implementation has
    /// no reliable way to read the compared-against process's own start
    /// time on the current platform. Declining to strengthen the check is
    /// always safe; a wrong mismatch is not — see
    /// [`SysinfoProbe::is_alive_matching`]'s doc comment for what is and
    /// isn't verified.
    fn is_alive_matching(&self, pid: u32, proc_start: &str) -> bool;
}

/// [`ProcessProbe`] implementation backed by the `sysinfo` crate.
#[derive(Debug, Default, Clone, Copy)]
pub struct SysinfoProbe;

impl SysinfoProbe {
    /// Snapshot which of `pids` are alive. This belongs outside
    /// [`ProcessProbe`]: it serves a list pass that already knows every PID,
    /// while the trait deliberately stays a small mockable point-query
    /// interface for open/resume and ancestry. Because [`ProcessProbe::is_alive`]
    /// calls this helper, the `banto` binary crate's `launch::is_live` reaches
    /// it for its no-double-resume guard; display-only policy must stay above
    /// this helper.
    ///
    /// Windows deliberately opens each requested PID instead of asking
    /// `sysinfo` for `ProcessesToUpdate::Some`: measured on the operator's
    /// machine on 2026-11-10, sysinfo still enumerated the full process table
    /// for that subset, making the emporium's one-second relay tick spend
    /// about 12ms in this operation. The Windows branch preserves the exact
    /// liveness meaning and its fail-safe direction; see `windows_pid_state`.
    pub fn alive_pids(pids: impl IntoIterator<Item = u32>) -> HashSet<u32> {
        let pids = pids.into_iter().collect::<HashSet<_>>();
        if pids.is_empty() {
            return HashSet::new();
        }
        alive_pids(&pids)
    }

    /// The pids among `entries` whose process is the one that wrote its file: the
    /// batch every reader of the live files' liveness shares (the list, the
    /// quit question, the brigade watch, the relay), so that none of them can
    /// call a recycled pid the session still running.
    ///
    /// An entry that recorded its start time counts when the process with that
    /// pid started then, exactly as [`ProcessProbe::is_alive_matching`] decides
    /// it; one that did not, or whose process this platform cannot read the
    /// start time of, counts by pid alone. The start time is read once per entry
    /// and **only the entries it could not settle** go to the one batched
    /// [`Self::alive_pids`] refresh: asking `is_alive_matching` entry by entry
    /// would fall back to a refresh of its own for each entry the start time
    /// does not settle (every one, on a platform with no readable start time).
    /// A pid is in the set if any entry naming it matches; Claude Code names
    /// each file after its pid, so there is one.
    pub fn alive_live_pids(entries: &[LiveSession]) -> HashSet<u32> {
        alive_from_entries(entries, identity_verdict, Self::alive_pids)
    }
}

/// The pure half of [`SysinfoProbe::alive_live_pids`]: `verdict` settles an
/// entry (`Some`) or declines (`None`), and `batch` is asked, once, about the
/// pids of the entries it declined. `pub(super)` so the readers' own tests build
/// their alive set the way the real one is built, with a mock in place of the OS.
pub(super) fn alive_from_entries(
    entries: &[LiveSession],
    verdict: impl Fn(u32, &str) -> Option<bool>,
    batch: impl FnOnce(HashSet<u32>) -> HashSet<u32>,
) -> HashSet<u32> {
    let mut alive = HashSet::new();
    let mut undecided = HashSet::new();
    for entry in entries {
        match entry
            .proc_start
            .as_deref()
            .and_then(|start| verdict(entry.pid, start))
        {
            Some(true) => {
                alive.insert(entry.pid);
            }
            Some(false) => {}
            None => {
                undecided.insert(entry.pid);
            }
        }
    }
    alive.extend(batch(undecided));
    alive
}

/// Whether `pid` is provably the process that recorded `proc_start`: `Some`
/// when this platform could say, `None` when the recorded value does not parse or
/// the start time cannot be read, and the caller must settle for liveness alone.
/// Never a `Some(false)` for a value that could not be read: a false mismatch
/// reads a running session as dead, and resuming it would fork its history.
fn identity_verdict(pid: u32, proc_start: &str) -> Option<bool> {
    let expected = recorded_start(proc_start)?;
    match process_start(pid)? {
        Some(actual) => Some(actual == expected),
        None => Some(false),
    }
}

/// The value to compare against [`process_start`] from the `procStart` a live
/// file recorded, `None` when it is not in the form this platform's Claude Code
/// writes. That form is the platform's: an integer on Windows and Linux, the
/// text of `ps -o lstart=` on macOS ([`parse_lstart`]).
fn recorded_start(proc_start: &str) -> Option<u64> {
    #[cfg(target_os = "macos")]
    {
        parse_lstart(proc_start)
    }

    #[cfg(not(target_os = "macos"))]
    {
        proc_start.parse().ok()
    }
}

fn alive_pids(pids: &HashSet<u32>) -> HashSet<u32> {
    #[cfg(windows)]
    {
        pids.iter()
            .copied()
            .filter(|&pid| windows_pid_state(pid).is_alive())
            .collect()
    }

    #[cfg(not(windows))]
    {
        let pids = pids.iter().copied().map(Pid::from_u32).collect::<Vec<_>>();
        let mut system = System::new();
        system.refresh_processes_specifics(
            ProcessesToUpdate::Some(&pids),
            true,
            ProcessRefreshKind::nothing(),
        );
        pids.into_iter()
            .filter(|pid| system.process(*pid).is_some())
            .map(Pid::as_u32)
            .collect()
    }
}

impl ProcessProbe for SysinfoProbe {
    fn is_alive(&self, pid: u32) -> bool {
        Self::alive_pids([pid]).contains(&pid)
    }

    fn parent_pid(&self, pid: u32) -> Option<u32> {
        let pid = Pid::from_u32(pid);
        let mut system = System::new();
        system.refresh_processes_specifics(
            ProcessesToUpdate::Some(&[pid]),
            true,
            ProcessRefreshKind::nothing(),
        );
        system.process(pid)?.parent().map(Pid::as_u32)
    }

    /// Verified on Linux (which WSL2 counts as: it has a real kernel
    /// `/proc`), by comparing `proc_start` against the kernel's own
    /// `starttime` field for `pid` (`/proc/<pid>/stat`, field 22 — clock
    /// ticks since boot, per `man 5 proc`). This is the exact quantity
    /// Claude Code's `procStart` records: confirmed by direct, on-device
    /// comparison of live `sessions/<pid>.json` files against
    /// `/proc/<pid>/stat` (identical values, same units, same reference
    /// point) — not assumed.
    ///
    /// Deliberately does *not* go through `sysinfo`'s own
    /// `Process::start_time()`: that method only returns whole *seconds
    /// since the Unix epoch* (`boot_time + raw_ticks / CLK_TCK`), and
    /// neither `boot_time` nor `CLK_TCK` (needed to convert `proc_start`'s
    /// raw ticks into the same units for a lossless comparison) is part of
    /// its public API — reconstructing them would mean hardcoding an
    /// assumed `CLK_TCK` (typically 100 on Linux, but not guaranteed, and
    /// not verifiable through this crate), turning an exact match into a
    /// guess. Reading the raw ticks directly instead needs no such
    /// assumption: both sides are the same unconverted integer.
    ///
    /// Windows compares the raw unsigned FILETIME from `GetProcessTimes`.
    /// This was checked directly on the operator's machine on 2026-11-10:
    /// the three live Claude `sessions/<pid>.json` `procStart` values were
    /// bit-for-bit equal to their processes' creation FILETIMEs.
    ///
    /// macOS records text, not a number: measured on Claude Code 2.1.332 on
    /// 2026-11-30, all three live sessions' `procStart` equalled
    /// `LC_ALL=C TZ=UTC ps -o lstart= -p <pid>` (`Mon Nov 30 03:43:04 2026` for
    /// a process that JST read as 12:43:04), so it is UTC and whole seconds, and
    /// that is as exact as the comparison can be. It is read as Unix seconds
    /// ([`parse_lstart`]) against the kernel's own `pbi_start_tvsec`.
    ///
    /// Elsewhere, or when either side cannot obtain a comparable value, this
    /// falls back to [`Self::is_alive`] — see the trait doc for why that is safe.
    fn is_alive_matching(&self, pid: u32, proc_start: &str) -> bool {
        identity_verdict(pid, proc_start).unwrap_or_else(|| self.is_alive(pid))
    }
}

/// `Some(Some(start))` identifies a live process and its comparable creation
/// value; `Some(None)` proves no live process owns that PID; `None` means the
/// platform/API could not establish identity and must use the safe liveness
/// fallback instead.
fn process_start(pid: u32) -> Option<Option<u64>> {
    #[cfg(windows)]
    {
        windows_process_start(pid)
    }

    // `Some(None)` is not offered here: a failed read says nothing about whether
    // the process is alive, and the batched refresh will settle that.
    #[cfg(target_os = "macos")]
    {
        macos_process_start(pid).map(Some)
    }

    #[cfg(not(any(windows, target_os = "macos")))]
    {
        read_proc_start_ticks(pid).map(Some)
    }
}

#[cfg(windows)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WindowsPidState {
    Alive,
    Dead,
    Unknown,
}

#[cfg(windows)]
impl WindowsPidState {
    fn is_alive(self) -> bool {
        // `Unknown` is deliberately live. This reaches the double-resume
        // guard, where a mistaken `false` forks session history; a conservative
        // refusal is the only safe outcome when Windows cannot answer.
        !matches!(self, Self::Dead)
    }
}

/// Inspect one PID without enumerating Windows' process table.
///
/// `OpenProcess` success is not enough: a process object remains while some
/// caller (including banto's own `Child`) still holds a handle after exit.
/// `GetExitCodeProcess` distinguishes that retained, already-dead object from
/// `STILL_ACTIVE`, matching what a process-table snapshot means. Access
/// denied proves that the process exists and therefore counts as live. Missing
/// PIDs (`ERROR_INVALID_PARAMETER`) are dead. Every other API failure is
/// unknown and intentionally maps to live through [`WindowsPidState::is_alive`]
/// to protect AGENTS.md invariant 4's no-double-resume guarantee.
#[cfg(windows)]
fn windows_pid_state(pid: u32) -> WindowsPidState {
    use windows_sys::Win32::Foundation::{
        CloseHandle, ERROR_ACCESS_DENIED, ERROR_INVALID_PARAMETER, GetLastError, STILL_ACTIVE,
    };
    use windows_sys::Win32::System::Threading::{
        GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    };

    // SAFETY: OpenProcess returns either null or an owned process HANDLE. It
    // is closed exactly once below before this function returns.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return match GetLastError() {
                ERROR_ACCESS_DENIED => WindowsPidState::Alive,
                ERROR_INVALID_PARAMETER => WindowsPidState::Dead,
                _ => WindowsPidState::Unknown,
            };
        }
        let mut exit_code = 0;
        let got_exit_code = GetExitCodeProcess(handle, &mut exit_code) != 0;
        let _ = CloseHandle(handle);
        if !got_exit_code {
            WindowsPidState::Unknown
        } else if exit_code == STILL_ACTIVE as u32 {
            WindowsPidState::Alive
        } else {
            WindowsPidState::Dead
        }
    }
}

/// Return a live process's raw creation FILETIME. See [`windows_pid_state`]
/// for why an exited process object that remains handle-referenced is `Dead`,
/// not an identity-bearing live process.
#[cfg(windows)]
fn windows_process_start(pid: u32) -> Option<Option<u64>> {
    use windows_sys::Win32::Foundation::{
        CloseHandle, ERROR_ACCESS_DENIED, ERROR_INVALID_PARAMETER, FILETIME, GetLastError,
        STILL_ACTIVE,
    };
    use windows_sys::Win32::System::Threading::{
        GetExitCodeProcess, GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    };

    // SAFETY: the handle returned by OpenProcess is owned here and closed
    // exactly once. FILETIME output pointers all point at initialized locals.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return match GetLastError() {
                ERROR_INVALID_PARAMETER => Some(None),
                // Access denied establishes liveness but not the creation
                // time, so let the caller safely fall back to bare liveness.
                ERROR_ACCESS_DENIED => None,
                _ => None,
            };
        }

        let mut exit_code = 0;
        if GetExitCodeProcess(handle, &mut exit_code) == 0 {
            let _ = CloseHandle(handle);
            return None;
        }
        if exit_code != STILL_ACTIVE as u32 {
            let _ = CloseHandle(handle);
            return Some(None);
        }

        let mut creation = FILETIME::default();
        let mut exit = FILETIME::default();
        let mut kernel = FILETIME::default();
        let mut user = FILETIME::default();
        let got_times =
            GetProcessTimes(handle, &mut creation, &mut exit, &mut kernel, &mut user) != 0;
        // A handle keeps an exited process object queryable, so check again
        // after obtaining its creation time. This is the closest equivalent
        // to a process-table snapshot's single "still present" observation.
        let mut final_exit_code = 0;
        let still_running = GetExitCodeProcess(handle, &mut final_exit_code) != 0
            && final_exit_code == STILL_ACTIVE as u32;
        let _ = CloseHandle(handle);
        if !got_times {
            None
        } else if !still_running {
            Some(None)
        } else {
            Some(Some(
                (u64::from(creation.dwHighDateTime) << 32) | u64::from(creation.dwLowDateTime),
            ))
        }
    }
}

/// Parse the `starttime` field (the 22nd, 1-indexed, per `man 5 proc`) out of
/// the raw contents of a `/proc/<pid>/stat` file.
///
/// Robust against the second field (`comm`, the executable name in
/// parentheses) itself containing spaces or parentheses, by locating the
/// *last* `)` in the line before whitespace-splitting the remaining fields —
/// mirrors the algorithm the `sysinfo` crate uses internally for the same
/// file (it does not expose the raw value publicly; see
/// [`SysinfoProbe::is_alive_matching`]'s doc comment for why that matters
/// here). Field indices below were cross-checked against a real
/// `/proc/<pid>/stat` line on-device, not derived from documentation alone.
#[cfg(any(not(any(windows, target_os = "macos")), test))]
fn parse_starttime_ticks(stat: &str) -> Option<u64> {
    let after_comm = stat.rsplit_once(')')?.1;
    // state(0) ppid(1) pgrp(2) session(3) tty(4) tpgid(5) flags(6) minflt(7)
    // cminflt(8) majflt(9) cmajflt(10) utime(11) stime(12) cutime(13)
    // cstime(14) priority(15) nice(16) num_threads(17) itrealvalue(18)
    // starttime(19) — the 20th field after `comm`, i.e. the 22nd overall.
    after_comm.split_whitespace().nth(19)?.parse().ok()
}

/// Read and parse `pid`'s kernel-reported start time, in clock ticks since
/// boot. `None` if there is no `/proc` to read at all, the process doesn't
/// exist, the file can't be read, or its contents don't parse — all treated
/// identically by [`SysinfoProbe::is_alive_matching`]'s caller.
///
/// Only this filesystem read is platform-split. The parser is still compiled
/// by its platform-neutral unit tests on Windows, so Windows CI continues to
/// type-check the pure parsing logic while avoiding an uncallable `/proc`
/// read in its non-test build.
#[cfg(not(any(windows, target_os = "macos")))]
fn read_proc_start_ticks(pid: u32) -> Option<u64> {
    parse_starttime_ticks(&proc_stat(pid)?)
}

/// The raw contents of `/proc/<pid>/stat`.
#[cfg(target_os = "linux")]
fn proc_stat(pid: u32) -> Option<String> {
    std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()
}

/// No `/proc` on this platform (neither Linux, Windows nor macOS, which has
/// its own read) to take a start time from: always declines, deferring identity
/// verification to [`SysinfoProbe::is_alive`]'s bare liveness check (see that
/// method's doc comment for why that fallback direction is the safe one).
#[cfg(not(any(target_os = "linux", windows, target_os = "macos")))]
fn proc_stat(_pid: u32) -> Option<String> {
    None
}

/// The kernel's start time for `pid`, in Unix seconds, from
/// `proc_pidinfo(PROC_PIDTBSDINFO)`: one call for one pid, with no process table
/// refresh. `None` when the call fails (no such process, or not allowed to
/// look), when it answers about another pid, or when it reads 0: none of these
/// is a start time to compare, and a decline leaves the pid alone to decide.
#[cfg(target_os = "macos")]
fn macos_process_start(pid: u32) -> Option<u64> {
    let want = libc::c_int::try_from(pid).ok()?;
    let size = libc::c_int::try_from(std::mem::size_of::<libc::proc_bsdinfo>()).ok()?;
    // SAFETY: `proc_bsdinfo` is plain integers and byte arrays, so the zeroed
    // value is valid. `proc_pidinfo` writes at most `size` bytes into it, and
    // it is read only when the call reports it filled all of them.
    let info = unsafe {
        let mut info = std::mem::MaybeUninit::<libc::proc_bsdinfo>::zeroed();
        let written = libc::proc_pidinfo(
            want,
            libc::PROC_PIDTBSDINFO,
            0,
            info.as_mut_ptr().cast(),
            size,
        );
        if written != size {
            return None;
        }
        info.assume_init()
    };
    (info.pbi_pid == pid && info.pbi_start_tvsec != 0).then_some(info.pbi_start_tvsec)
}

/// Unix seconds from the text `ps -o lstart=` prints under `LC_ALL=C TZ=UTC`,
/// which is what macOS Claude Code records as `procStart`: `Mon Nov 30 03:43:04
/// 2026`, five fields in UTC. `None` for anything else, and for 1970-01-01
/// 00:00:00, which reads as 0.
///
/// Fields are split on any run of whitespace, so a day padded to two columns
/// (`Sun Nov  1 00:00:00 2026`, which is how libc's `%c` pads one: measured with
/// `date +%c`, no `ps` line had a day below 10 to look at) and the blanks `ps`
/// pads the end with are read alike. The weekday must be a weekday name but is
/// not checked against the date: a mismatch there cannot make two different
/// instants read equal.
#[cfg(any(target_os = "macos", test))]
fn parse_lstart(text: &str) -> Option<u64> {
    const WEEKDAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let mut fields = text.split_whitespace();
    let (weekday, month, day, time, year) = (
        fields.next()?,
        fields.next()?,
        fields.next()?,
        fields.next()?,
        fields.next()?,
    );
    if fields.next().is_some() || !WEEKDAYS.contains(&weekday) {
        return None;
    }
    let month = u32::try_from(MONTHS.iter().position(|name| *name == month)?).ok()? + 1;
    let year: i64 = year.parse().ok()?;
    let day: u32 = day.parse().ok()?;
    if year < 1970 || day == 0 || day > days_in_month(year, month) {
        return None;
    }
    let mut clock = time.split(':');
    let (hour, minute, second) = (clock.next()?, clock.next()?, clock.next()?);
    if clock.next().is_some() {
        return None;
    }
    let hour: u64 = hour.parse().ok()?;
    let minute: u64 = minute.parse().ok()?;
    let second: u64 = second.parse().ok()?;
    if hour > 23 || minute > 59 || second > 59 {
        return None;
    }
    let days = u64::try_from(days_from_civil(year, month, day)).ok()?;
    let seconds = days * 86_400 + hour * 3_600 + minute * 60 + second;
    (seconds != 0).then_some(seconds)
}

pub(crate) fn days_in_month(year: i64, month: u32) -> u32 {
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// Days from 1970-01-01 to the given proleptic Gregorian date (month 1-12).
///
/// Pure date arithmetic, so it is built on every platform: the macOS `procStart`
/// parser above and the Codex rollout timestamps (`crate::codex_activity`) both
/// read it, and a copy of it per reader would be two chances to differ.
pub(crate) fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year.rem_euclid(400);
    let month_from_march = i64::from((month + 9) % 12);
    let day_of_year = (153 * month_from_march + 2) / 5 + i64::from(day) - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

/// Whether `live_pid`'s own process ancestry — itself, then its parent, its
/// parent's parent, and so on up to `max_depth` hops — reaches `target_pid`.
/// The multi-hop walk (not just a direct-parent check) is what survives
/// `claude` being launched via a cmd/npm shim, where banto's own PTY child
/// is the shim, not `claude` itself; `max_depth` bounds the walk so a
/// mocked (or genuinely cyclic) probe can never loop forever.
pub fn ancestry_reaches(
    live_pid: u32,
    target_pid: u32,
    probe: &dyn ProcessProbe,
    max_depth: u32,
) -> bool {
    ancestry_distance(live_pid, target_pid, probe, max_depth).is_some()
}

/// How many parent hops from `live_pid` up to `target_pid` (`0` when they are
/// the same process), or `None` when [`ancestry_reaches`] would say no. For
/// choosing the nearest of several processes that all descend from one pane.
pub fn ancestry_distance(
    live_pid: u32,
    target_pid: u32,
    probe: &dyn ProcessProbe,
    max_depth: u32,
) -> Option<u32> {
    if live_pid == target_pid {
        return Some(0);
    }
    let mut pid = live_pid;
    for hops in 1..=max_depth {
        match probe.parent_pid(pid) {
            Some(parent) if parent == target_pid => return Some(hops),
            Some(parent) => pid = parent,
            None => return None,
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    #[test]
    fn sysinfo_probe_sees_current_process() {
        let probe = SysinfoProbe;
        assert!(probe.is_alive(std::process::id()));
    }

    #[test]
    fn batched_probe_sees_current_process() {
        let alive = SysinfoProbe::alive_pids([std::process::id(), u32::MAX]);
        assert!(alive.contains(&std::process::id()));
        assert!(!alive.contains(&u32::MAX));
    }

    #[cfg(windows)]
    #[test]
    fn windows_probe_sees_self_and_rejects_an_impossible_pid() {
        let probe = SysinfoProbe;
        assert!(probe.is_alive(std::process::id()));
        assert!(!probe.is_alive(u32::MAX));
    }

    #[cfg(windows)]
    #[test]
    fn windows_probe_marks_an_exited_child_dead_while_its_handle_is_held() {
        let mut child = std::process::Command::new("cmd")
            .args(["/C", "exit 0"])
            .spawn()
            .unwrap();
        let pid = child.id();
        let _ = child.wait().unwrap();

        // `child` remains in scope and still owns its process HANDLE. A
        // snapshot would omit this exited process; GetExitCodeProcess must
        // make our direct check agree rather than mistaking the object for a
        // live PID.
        assert!(!SysinfoProbe.is_alive(pid));
    }

    #[cfg(windows)]
    #[test]
    fn windows_identity_check_matches_our_filetime_and_rejects_a_different_one() {
        let pid = std::process::id();
        let creation = windows_process_start(pid)
            .expect("the current process query must not be indeterminate")
            .expect("the current process must be alive");
        let probe = SysinfoProbe;
        assert!(probe.is_alive_matching(pid, &creation.to_string()));
        assert!(!probe.is_alive_matching(pid, &creation.saturating_add(1).to_string()));
    }

    fn recorded(pid: u32, proc_start: Option<&str>) -> LiveSession {
        LiveSession {
            pid,
            session_id: None,
            cwd: None,
            status: None,
            waiting_for: None,
            kind: None,
            name: None,
            proc_start: proc_start.map(str::to_string),
            version: None,
            started_at: None,
        }
    }

    #[test]
    fn the_batch_is_asked_once_and_only_about_the_entries_the_start_time_did_not_settle() {
        let entries = [
            recorded(1, Some("matches")),
            recorded(2, Some("differs")),
            recorded(3, Some("unreadable")),
            recorded(4, None),
        ];
        let mut asked = Vec::new();
        let alive = alive_from_entries(
            &entries,
            |_, start| match start {
                "matches" => Some(true),
                "differs" => Some(false),
                _ => None,
            },
            |pids| {
                let mut pids: Vec<u32> = pids.into_iter().collect();
                pids.sort_unstable();
                asked.push(pids.clone());
                pids.into_iter().filter(|pid| *pid == 4).collect()
            },
        );
        assert_eq!(asked, vec![vec![3, 4]], "one batch, undecided entries only");
        assert_eq!(alive, [1, 4].into_iter().collect::<HashSet<u32>>());
    }

    #[test]
    fn no_entry_with_a_readable_start_time_costs_a_batch_of_anything() {
        let mut batch_sizes = Vec::new();
        alive_from_entries(
            &[recorded(1, Some("a")), recorded(2, Some("b"))],
            |_, _| Some(true),
            |pids| {
                batch_sizes.push(pids.len());
                HashSet::new()
            },
        );
        assert_eq!(batch_sizes, vec![0]);
    }

    /// The start time the platform records for the running test process, `later`
    /// units on, in the form a live-state file records it, where it can be read
    /// at all.
    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    fn own_recorded_start(later: u64) -> String {
        let pid = std::process::id();
        #[cfg(windows)]
        let start = windows_process_start(pid).flatten();
        #[cfg(target_os = "linux")]
        let start = read_proc_start_ticks(pid);
        #[cfg(target_os = "macos")]
        let start = macos_process_start(pid);
        let start = start.expect("this test process must have a readable start time") + later;
        #[cfg(target_os = "macos")]
        return format_lstart(start);
        #[cfg(not(target_os = "macos"))]
        return start.to_string();
    }

    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    #[test]
    fn the_real_alive_set_keeps_this_process_by_its_start_time_and_drops_a_recycled_pid() {
        let me = std::process::id();
        let own = own_recorded_start(0);
        let other_start = own_recorded_start(1);
        let entries = [recorded(me, Some(&own)), recorded(u32::MAX, Some(&own))];
        let alive = SysinfoProbe::alive_live_pids(&entries);
        assert!(alive.contains(&me));
        assert!(!alive.contains(&u32::MAX));
        // A running pid recorded with some other start time is somebody else's.
        assert!(!SysinfoProbe::alive_live_pids(&[recorded(me, Some(&other_start))]).contains(&me));
        // With no start time, or one that cannot be read as a number, the pid is
        // all there is to go on.
        assert!(SysinfoProbe::alive_live_pids(&[recorded(me, None)]).contains(&me));
        assert!(SysinfoProbe::alive_live_pids(&[recorded(me, Some("x"))]).contains(&me));
    }

    /// A probe whose parentage is an explicit `child -> parent` map — no
    /// real process table involved.
    struct MockAncestryProbe(HashMap<u32, u32>);

    impl ProcessProbe for MockAncestryProbe {
        fn is_alive(&self, _pid: u32) -> bool {
            true
        }

        fn parent_pid(&self, pid: u32) -> Option<u32> {
            self.0.get(&pid).copied()
        }

        fn is_alive_matching(&self, pid: u32, _proc_start: &str) -> bool {
            self.is_alive(pid)
        }
    }

    #[test]
    fn ancestry_reaches_when_the_pids_are_equal() {
        let probe = MockAncestryProbe(HashMap::new());
        assert!(ancestry_reaches(100, 100, &probe, 5));
    }

    #[test]
    fn ancestry_reaches_through_a_one_level_shim() {
        // live_pid (claude) -> target_pid (the shim banto actually spawned).
        let probe = MockAncestryProbe(HashMap::from([(200, 100)]));
        assert!(ancestry_reaches(200, 100, &probe, 5));
    }

    #[test]
    fn ancestry_does_not_reach_past_the_depth_cap() {
        // A chain of exactly 6 hops from 206 down to 200; target 100 sits
        // one hop beyond that. depth 5 walks 206->205->204->203->202->201
        // (5 parent lookups) without ever reaching 200, let alone 100.
        let probe = MockAncestryProbe(HashMap::from([
            (206, 205),
            (205, 204),
            (204, 203),
            (203, 202),
            (202, 201),
            (201, 200),
            (200, 100),
        ]));
        assert!(!ancestry_reaches(206, 100, &probe, 5));
    }

    #[test]
    fn ancestry_does_not_reach_when_the_chain_terminates_first() {
        // 200's parent is unknown (probe returns None) before ever reaching
        // target_pid — a genuine non-match, not just a depth exhaustion.
        let probe = MockAncestryProbe(HashMap::new());
        assert!(!ancestry_reaches(200, 100, &probe, 5));
    }

    // --- parse_starttime_ticks --------------------------------------------

    #[test]
    fn parse_starttime_ticks_reads_field_22_after_a_plain_comm() {
        // A real (trimmed) /proc/<pid>/stat line shape: pid (comm) state
        // ppid pgrp session tty tpgid flags minflt cminflt majflt cmajflt
        // utime stime cutime cstime priority nice num_threads itrealvalue
        // starttime ...
        let stat = "78739 (claude) S 77993 78739 78739 34818 78739 4194304 \
                     374378 1315564 0 262 8309 4928 1791 1539 20 0 12 0 \
                     1105463 6445989888 108819";
        assert_eq!(parse_starttime_ticks(stat), Some(1_105_463));
    }

    #[test]
    fn parse_starttime_ticks_handles_a_comm_containing_parens_and_spaces() {
        // `comm` (the 2nd field) can itself contain spaces and parentheses;
        // parsing must key off the *last* `)` in the line, not the first.
        let stat = "999 (my (weird) prog) S 1 2 3 4 5 6 7 8 9 10 11 12 13 14 \
                     15 16 17 18 4242 0 0";
        assert_eq!(parse_starttime_ticks(stat), Some(4242));
    }

    #[test]
    fn parse_starttime_ticks_is_none_without_a_comm_delimiter() {
        assert_eq!(parse_starttime_ticks("not a stat line at all"), None);
    }

    #[test]
    fn parse_starttime_ticks_is_none_when_too_few_fields_follow_comm() {
        let stat = "1 (sh) S 1 2 3";
        assert_eq!(parse_starttime_ticks(stat), None);
    }

    #[test]
    fn parse_starttime_ticks_is_none_when_the_field_is_not_numeric() {
        let stat = "1 (sh) S 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 \
                     not-a-number 0 0";
        assert_eq!(parse_starttime_ticks(stat), None);
    }

    // --- parse_lstart -------------------------------------------------------

    /// The inverse of [`parse_lstart`], as `ps -o lstart=` prints it under
    /// `LC_ALL=C TZ=UTC`, a day below 10 padded with a space.
    fn format_lstart(seconds: u64) -> String {
        const WEEKDAYS: [&str; 7] = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"];
        const MONTHS: [&str; 12] = [
            "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
        ];
        let days = i64::try_from(seconds / 86_400).unwrap();
        let rest = seconds % 86_400;
        // Walk to the date by the same calendar the parser counts with.
        let (mut year, mut month) = (1970_i64, 1_u32);
        while days_from_civil(year + 1, 1, 1) <= days {
            year += 1;
        }
        while month < 12 && days_from_civil(year, month + 1, 1) <= days {
            month += 1;
        }
        let day = days - days_from_civil(year, month, 1) + 1;
        format!(
            "{} {} {day:2} {:02}:{:02}:{:02} {year}",
            WEEKDAYS[usize::try_from(days % 7).unwrap()],
            MONTHS[usize::try_from(month - 1).unwrap()],
            rest / 3_600,
            rest % 3_600 / 60,
            rest % 60,
        )
    }

    #[test]
    fn parse_lstart_reads_what_ps_printed_on_the_measured_machine() {
        // Measured: this exact text was a live session's `procStart`.
        assert_eq!(
            parse_lstart("Mon Nov 30 03:43:04 2026"),
            Some(1_796_010_184)
        );
        // ps pads the end with blanks; the file does not.
        assert_eq!(
            parse_lstart("Mon Nov 30 03:43:04 2026    "),
            Some(1_796_010_184)
        );
    }

    #[test]
    fn parse_lstart_reads_a_single_digit_day_padded_or_not() {
        for text in ["Sun Nov  1 00:00:00 2026", "Sun Nov 1 00:00:00 2026"] {
            assert_eq!(parse_lstart(text), Some(1_793_491_200), "{text:?}");
        }
        assert_eq!(
            parse_lstart("Wed Dec  9 07:08:09 2026"),
            Some(1_796_800_089)
        );
    }

    #[test]
    fn parse_lstart_counts_leap_days_and_century_years() {
        assert_eq!(
            parse_lstart("Sat Feb 29 12:00:00 2020"),
            Some(1_582_977_600)
        );
        assert_eq!(parse_lstart("Tue Feb 29 23:59:59 2000"), Some(951_868_799));
        assert_eq!(
            parse_lstart("Mon Mar  1 00:00:00 2100"),
            Some(4_107_542_400)
        );
        assert_eq!(
            parse_lstart("Mon Feb 29 00:00:00 2100"),
            None,
            "not a leap year"
        );
        assert_eq!(parse_lstart("Sun Feb 29 00:00:00 2026"), None);
    }

    #[test]
    fn parse_lstart_round_trips_every_day_of_a_leap_cycle_and_a_century_boundary() {
        // One timestamp per day from 1999 through 2101 at an odd time of day.
        let start = parse_lstart("Fri Jan  1 00:00:00 1999").unwrap();
        let end = parse_lstart("Fri Jan  1 00:00:00 2101").unwrap();
        for seconds in (start + 12_345..end).step_by(86_400) {
            assert_eq!(
                parse_lstart(&format_lstart(seconds)),
                Some(seconds),
                "{}",
                format_lstart(seconds)
            );
        }
    }

    #[test]
    fn parse_lstart_declines_what_it_cannot_read_and_reads_zero_as_nothing() {
        for text in [
            "",
            "   ",
            "1105463",
            "Mon Nov 30 03:43:04",
            "Mon Nov 30 03:43:04 2026 UTC",
            "Mon Nov 30 03:43 2026",
            "Mon Nov 30 03:43:04:05 2026",
            "Mon November 30 03:43:04 2026",
            "Mox Nov 30 03:43:04 2026",
            "Mon Nov 31 03:43:04 2026",
            "Mon Nov 0 03:43:04 2026",
            "Mon Nov 30 24:00:00 2026",
            "Mon Nov 30 03:60:00 2026",
            "Mon Nov 30 03:43:60 2026",
            "Mon Nov 30 03:43:04 1969",
            "Mon Nov 30 03:43:04 20x6",
            "Mon Nov 30 03:43:-4 2026",
            "月 Nov 30 03:43:04 2026",
            "Thu Jan  1 00:00:00 1970",
        ] {
            assert_eq!(parse_lstart(text), None, "{text:?}");
        }
        assert_eq!(parse_lstart("Thu Jan  1 00:00:01 1970"), Some(1));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_reads_this_processs_start_and_confirms_it_by_the_recorded_text() {
        let pid = std::process::id();
        let start = macos_process_start(pid).expect("this process must have a start time");
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();
        assert!(start <= now && now - start < 7 * 86_400, "{start} vs {now}");
        assert!(SysinfoProbe.is_alive_matching(pid, &format_lstart(start)));
        assert!(!SysinfoProbe.is_alive_matching(pid, &format_lstart(start + 1)));
        assert!(!SysinfoProbe.is_alive_matching(pid, &format_lstart(start - 1)));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_declines_for_a_pid_it_cannot_read_and_for_an_integer_procstart() {
        // No such process: nothing to read, so nothing to call a mismatch.
        assert_eq!(macos_process_start(u32::MAX), None);
        assert_eq!(identity_verdict(u32::MAX, "Mon Nov 30 03:43:04 2026"), None);
        // This platform does not record an integer, so one decides nothing.
        assert_eq!(identity_verdict(std::process::id(), "1105463"), None);
        assert!(SysinfoProbe.is_alive_matching(std::process::id(), "1105463"));
    }

    // --- SysinfoProbe::is_alive_matching -----------------------------------

    #[test]
    fn is_alive_matching_falls_back_to_is_alive_when_proc_start_does_not_parse() {
        let probe = SysinfoProbe;
        // The current test process is genuinely alive; a garbage proc_start
        // can't be compared against anything, so this must degrade to the
        // same answer plain `is_alive` gives, never to `false`.
        assert!(probe.is_alive_matching(std::process::id(), "not-a-pid-start"));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn is_alive_matching_confirms_the_current_process_by_its_real_kernel_start_time() {
        let pid = std::process::id();
        let real_ticks =
            read_proc_start_ticks(pid).expect("this test process must have a readable /proc entry");

        assert!(SysinfoProbe.is_alive_matching(pid, &real_ticks.to_string()));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn is_alive_matching_rejects_a_mismatched_start_time_even_though_the_pid_is_alive() {
        // Proves this isn't secretly just `is_alive` again: a live pid with
        // a *wrong* recorded start time (as if the pid had been recycled
        // since the record was written) must read as not-a-match.
        let pid = std::process::id();
        let real_ticks =
            read_proc_start_ticks(pid).expect("this test process must have a readable /proc entry");

        assert!(!SysinfoProbe.is_alive_matching(pid, &(real_ticks + 1).to_string()));
    }
}
