//! `banto _agy_hook`: what agy's hooks run in a pane
//! banto started. The decisions and the shapes are `banto_core::agy_hook`'s, and
//! its module doc is the account of why agy is wired through variables and what
//! "said once" means; this is the reading of stdin, the environment and the store
//! around them.
//!
//! Not `_hook`. That one is Codex's, takes no argument forever because Codex
//! trusts a hook by hashing its command string, and records its briefing against
//! a `session_id` agy does not send. This one is reached through the plugin's
//! `hook.cmd` (`%BANTO_AGY_HOOK%`) or `hook.sh` (`"$BANTO_AGY_HOOK"`), which are
//! fixed texts, so nothing here is held to an unchanging command line.
//!
//! Like `_hook` it runs inside the operator's own agy on every model call, so
//! nothing here may fail the turn: every failure (no variable, a store that will
//! not open, a record that cannot be kept, stdin that is not JSON) answers `{}`,
//! which agy reads as "nothing to add". A process that dies without answering is
//! caught by `hook.cmd` or `hook.sh`, which prints `{}` itself.
//!
//! It reads first and writes only when something changed: a write takes the
//! database's write lock, which another process can hold for up to the 5 seconds
//! of `busy_timeout`, and a model call must not wait that long to find out there
//! was nothing to record.
//!
//! The one call that does not return at once is a `Stop` the decision says to hold
//! open ([`hold_open`]): the process is the waiter, and it ends when mail wakes
//! it, when anything advances the member's waiter generation (the next model
//! call, the UI, a newer waiter), or when its own poll count runs out.

use std::io::{Read, Write};
use std::path::Path;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

use banto_core::agy_hook::{self as pure, Facts, HookEvent, HookMarks, MarkWrite, PaneEnv};
use banto_core::config::Config;
use banto_core::model::{AgentKind, BrigadeId, BrigadeRole};
use banto_io::data_dir::DataDir;
use banto_io::store::{AgyBindOutcome, AgyWorkerMarkWrite, Store};

use crate::hook::{HookIdentity, load_leniently, read_identity, request_path};

/// Where what the hook has said is kept between its processes, one process per
/// call. A seam so the decision is tested without a database file.
pub(crate) trait MarkStore {
    /// This member's marks (`Some(default)` for a member nothing was recorded
    /// for), and `None` when they cannot be read: the hook then says nothing,
    /// because saying a thing it cannot remember saying is the pile-up the marks
    /// exist to stop.
    fn read(&self, brigade_id: BrigadeId, token: &str) -> Option<HookMarks>;
    /// Records `write` in one go; `false` when it could not be.
    fn write(
        &self,
        brigade_id: BrigadeId,
        token: &str,
        write: &MarkWrite,
        launch: Option<i64>,
    ) -> bool;
}

/// The marks in banto's database (`brigade_members`, migration v27).
struct StoreMarks<'a>(&'a Store);

impl MarkStore for StoreMarks<'_> {
    fn read(&self, brigade_id: BrigadeId, token: &str) -> Option<HookMarks> {
        self.0.hook_marks(brigade_id, token).ok().flatten()
    }
    fn write(
        &self,
        brigade_id: BrigadeId,
        token: &str,
        write: &MarkWrite,
        launch: Option<i64>,
    ) -> bool {
        match launch {
            Some(at) => self.0.write_agy_hook_marks(
                brigade_id,
                token,
                at,
                write,
                &AgyWorkerMarkWrite::default(),
            ),
            None => self.0.write_hook_marks(brigade_id, token, write),
        }
        .unwrap_or(false)
    }
}

/// The time of one firing: when it is, and how a held `Stop` passes it: how long
/// it waits at most, how long it has been since the hook started, and what it does
/// between two polls. A seam so the wait is tested without waiting; the real one
/// is the clock, `banto_core::agy_hook`'s constants and a sleep.
pub(crate) struct Timing<'a> {
    pub now: SystemTime,
    pub deadline: Duration,
    pub elapsed: &'a dyn Fn() -> Duration,
    pub between: &'a dyn Fn(),
}

/// Entry point for `banto _agy_hook`. Always exits 0 and always prints one line of
/// valid JSON.
pub fn run_hook() {
    // Taken first, because agy's `timeout` is assumed to count from the hook's
    // launch (a measured `timeout` ended the turn about 90.9 s after the script's
    // first log line; at a second's precision that does not say whether the start
    // is the launch or the script's beginning). Counting from the earliest of them
    // keeps the wait inside it whichever it is, the margin being far larger than
    // the difference.
    let started = Instant::now();
    let mut input = String::new();
    let _ = std::io::stdin().read_to_string(&mut input);
    let stdin: Value = serde_json::from_str(&input).unwrap_or(Value::Null);

    let identity = read_identity(|key| std::env::var(key).ok());
    let pane = PaneEnv::read(|key| std::env::var(key).ok());
    // Cheaply first: nearly every call of a hook is in an agy that is not a
    // brigade member (the plugin is installed for all of them), and those
    // must not open a database.
    let output = if pure::applies(&pure::parse_stdin(&stdin), identity.role, &pane).is_none() {
        json!({})
    } else {
        let (config, store, data_dir) = load_leniently();
        match store.as_ref() {
            Some(store) => fire(
                &stdin,
                &identity,
                &pane,
                &BriefingSource {
                    config: &config,
                    data_dir: data_dir.as_ref(),
                },
                Some(store),
                &StoreMarks(store),
                &Timing {
                    now: SystemTime::now(),
                    deadline: Duration::from_secs(pure::WAIT_SECS),
                    elapsed: &|| started.elapsed(),
                    between: &|| std::thread::sleep(Duration::from_millis(pure::WAIT_POLL_MS)),
                },
            ),
            None => json!({}),
        }
    };
    let _ = writeln!(std::io::stdout(), "{output}");
}

/// What a briefing is rendered from besides the member: the operator's config and
/// the data directory the request files live in (`None` where it is not known, and
/// a Goinkyo or a Planner then has no file to be pointed at).
pub(crate) struct BriefingSource<'a> {
    pub config: &'a Config,
    pub data_dir: Option<&'a DataDir>,
}

/// This member's briefing as agy's hook renders it. A Goinkyo's `{request}` and the
/// request file a Planner's paragraph names are the paths the Codex hook derives
/// from the same data directory ([`request_path`]), so neither product's briefing
/// can name a file the consultation or the Plan was not written to.
fn briefing_for(
    source: &BriefingSource<'_>,
    store: &Store,
    identity: &HookIdentity,
    brigade_id: BrigadeId,
    token: &str,
    role: BrigadeRole,
) -> Option<String> {
    let peers = crate::briefing::peers_of(store, brigade_id, role);
    let request = request_path(identity, source.data_dir);
    crate::briefing::compose(
        &source.config.brigade,
        AgentKind::Agy,
        role,
        brigade_id,
        token,
        &peers,
        request.as_deref(),
    )
}

fn unix_ms(at: SystemTime) -> i64 {
    at.duration_since(UNIX_EPOCH).map_or(0, |elapsed| {
        i64::try_from(elapsed.as_millis()).unwrap_or(i64::MAX)
    })
}

/// The answer of one firing: the pure decision, with the briefing, the unread
/// mail and the marks it needs read from the store, and what it asks to be
/// recorded written before the answer is given. `{}` for anything this cannot
/// settle.
pub(crate) fn fire(
    stdin: &Value,
    identity: &HookIdentity,
    pane: &PaneEnv,
    source: &BriefingSource<'_>,
    store: Option<&Store>,
    marks: &dyn MarkStore,
    timing: &Timing<'_>,
) -> Value {
    let stdin = pure::parse_stdin(stdin);
    let Some(event) = pure::applies(&stdin, identity.role, pane) else {
        return json!({});
    };
    let (
        Some(brigade_id),
        Some(token),
        Some(role),
        Some(conversation),
        Some(launched_at_ms),
        Some(store),
    ) = (
        identity.brigade_id,
        identity.token.as_deref(),
        identity.role,
        stdin.conversation_id.as_deref(),
        pane.launched_at_ms,
        store,
    )
    else {
        return json!({});
    };
    // A Worker, a Goinkyo and a Planner are held in the hook and woken from it; the
    // Director's hold is its own (`hold_open`).
    let held_in_hook = role.waits_in_agy_hook();
    if held_in_hook {
        match store.bind_agy_conversation(brigade_id, token, launched_at_ms, conversation) {
            Ok(AgyBindOutcome::Bound(binding) | AgyBindOutcome::Existing(binding))
                if binding.conversation_id == conversation => {}
            _ => return json!({}),
        }
    }
    if held_in_hook {
        if event == HookEvent::PreInvocation {
            if !store
                .begin_agy_worker_invocation(brigade_id, token, launched_at_ms)
                .unwrap_or(false)
            {
                return json!({});
            }
        } else {
            return fire_worker(
                event,
                &stdin,
                store,
                brigade_id,
                token,
                role,
                launched_at_ms,
                timing,
            );
        }
    }
    let Some(current) = marks.read(brigade_id, token) else {
        return json!({});
    };
    let Ok(unseen) = store.unseen_batch(brigade_id, token, role) else {
        return json!({});
    };
    // Rendered only when this launch has not judged it yet, so a model call in a
    // judged launch does no rendering and reads nothing but the marks and the mail.
    let briefing = (event == HookEvent::PreInvocation
        && pure::briefing_due(&current, launched_at_ms))
    .then(|| briefing_for(source, store, identity, brigade_id, token, role))
    .flatten();
    let outcome = pure::decide(
        event,
        conversation,
        unix_ms(timing.now),
        Facts {
            briefing: briefing.as_deref(),
            unseen_newest: unseen.newest,
            // Each read only on the event that uses it: a model call asks whether a
            // hold is armed and nothing else, a `Stop` asks who could report.
            hold_armed: role == BrigadeRole::Director
                && event == HookEvent::PreInvocation
                && store.hold_armed(brigade_id, token).unwrap_or(false),
            others_can_report: role == BrigadeRole::Director
                && event == HookEvent::Stop
                && store.brigade_members(brigade_id).is_ok_and(|members| {
                    members
                        .iter()
                        .any(|member| member.role != BrigadeRole::Director)
                }),
            execution_num: stdin.execution_num,
            fully_idle: stdin.fully_idle,
        },
        &current,
    );
    if !outcome.write.is_empty()
        && !marks.write(
            brigade_id,
            token,
            &outcome.write,
            held_in_hook.then_some(launched_at_ms),
        )
    {
        return json!({});
    }
    // The model is being called, so no `Stop` of this member is waiting any more:
    // moving the generation ends a waiter this call did not wait for. That is one
    // of an agy that was interrupted and whose hook process outlived the turn: on
    // Windows an Esc or a `timeout` leaves the waiter running until agy exits. On
    // macOS and Linux the same two kill the hook's whole process group with SIGKILL
    // (no trap runs), so the waiter is gone and what stays is the armed mark; only a
    // `kill -9` of agy leaves a live orphan there
    // (`docs/requirements/agy-data-sources-observed-macos-2026-12-10.md`, "A Stop
    // hook that waits", and the same section of
    // `docs/requirements/agy-data-sources-observed-linux-2026-12-20.md`, which also
    // found that a child that left the group with `setsid` survives an Esc). banto's
    // hook (`hook.sh` and the `_agy_hook` it runs) starts nothing but that one
    // process, in the `sh`'s own group, and calls no `setsid`, so that case does not
    // arise here. Either way this is what ends the mark.
    if outcome.end_hold {
        let _ = store.end_hold(brigade_id, token);
    }
    if outcome.wait {
        return hold_open(store, marks, brigade_id, token, role, timing).unwrap_or(outcome.output);
    }
    outcome.output
}

/// A `PostInvocation` or `Stop` of a member held in the hook ([`BrigadeRole::
/// waits_in_agy_hook`]); `role` is the member's own, which is the role its mail is
/// addressed to.
#[expect(
    clippy::too_many_arguments,
    reason = "one launch-fenced answer: the member's key, its role and launch, and the clock"
)]
fn fire_worker(
    event: HookEvent,
    input: &pure::HookStdin,
    store: &Store,
    brigade: BrigadeId,
    token: &str,
    role: BrigadeRole,
    launch: i64,
    timing: &Timing<'_>,
) -> Value {
    let Ok(Some(worker)) = store.agy_worker_marks(brigade, token) else {
        return json!({});
    };
    let Ok(Some(marks)) = store.hook_marks(brigade, token) else {
        return json!({});
    };
    let Ok(unseen) = store.unseen_batch(brigade, token, role) else {
        return json!({});
    };
    let idle = if event == HookEvent::PostInvocation {
        input.transcript_path.as_deref().map(|transcript| {
            let artifact = input.artifact_directory_path.as_deref().unwrap_or("");
            let mut snapshot =
                banto_io::agy_idle::read_idle(Path::new(transcript), Path::new(artifact));
            snapshot.conversation = input.conversation_id.clone().unwrap_or_default();
            if input.artifact_directory_path.is_none() {
                snapshot.subagents = Err(());
            }
            banto_core::agy_idle::decide(&snapshot)
        })
    } else {
        None
    };
    if event == HookEvent::Stop
        && input.fully_idle != Some(false)
        && !worker.no_recatch
        && let Some(reason) = input
            .termination_reason
            .as_deref()
            .filter(|r| *r != "NO_TOOL_CALL")
        && !store
            .set_agy_stop_reason(brigade, token, launch, reason)
            .unwrap_or(false)
    {
        return json!({});
    }
    let action = pure::worker_action(
        event,
        pure::WorkerFacts {
            idle: idle.as_ref(),
            newest: unseen.newest,
            nudged: marks.nudged_id.unwrap_or(0),
            stop_nudged: worker.stop_nudged_id.unwrap_or(0),
            no_recatch: worker.no_recatch,
            fully_idle: input.fully_idle,
            execution: input.execution_num,
            reason: input.termination_reason.as_deref(),
        },
    );
    match action {
        pure::WorkerAction::Nothing => json!({}),
        pure::WorkerAction::NudgePost(id) => worker_nudge(store, brigade, token, launch, id, false),
        pure::WorkerAction::NudgeStop(id) => worker_nudge(store, brigade, token, launch, id, true),
        pure::WorkerAction::WaitPost => worker_hold(
            store,
            brigade,
            token,
            role,
            launch,
            timing,
            input.artifact_directory_path.as_deref(),
            true,
        ),
        pure::WorkerAction::WaitStop => {
            worker_hold(store, brigade, token, role, launch, timing, None, false)
        }
    }
}

fn worker_nudge(
    store: &Store,
    brigade: BrigadeId,
    token: &str,
    launch: i64,
    id: i64,
    stop: bool,
) -> Value {
    let write = MarkWrite {
        briefing: None,
        nudged_id: Some(id),
    };
    let worker = AgyWorkerMarkWrite {
        no_recatch: None,
        stop_nudged_id: stop.then_some(id),
    };
    if store
        .write_agy_hook_marks(brigade, token, launch, &write, &worker)
        .unwrap_or(false)
    {
        if stop {
            json!({"decision": "continue", "reason": banto_core::engine::RELAY_NUDGE_LINE})
        } else {
            pure::post_nudge()
        }
    } else {
        json!({})
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "one launch-fenced hold: the member's key, its role and launch, and the clock"
)]
fn worker_hold(
    store: &Store,
    brigade: BrigadeId,
    token: &str,
    role: BrigadeRole,
    launch: i64,
    timing: &Timing<'_>,
    artifact: Option<&str>,
    post: bool,
) -> Value {
    let Ok(Some(generation)) = store.arm_agy_worker_hold(brigade, token, launch) else {
        return json!({});
    };
    loop {
        match store.poll_agy_worker_wake(brigade, token, launch, generation) {
            Ok(Some(true)) => {
                if let Ok(unseen) = store.unseen_batch(brigade, token, role)
                    && unseen.newest > 0
                {
                    if store
                        .end_own_agy_worker_hold(brigade, token, launch, generation)
                        .unwrap_or(false)
                    {
                        let answer =
                            worker_nudge(store, brigade, token, launch, unseen.newest, !post);
                        if answer == json!({}) {
                            let _ = store
                                .mark_ended_agy_worker_hold(brigade, token, launch, generation);
                        }
                        return answer;
                    }
                    let _ = store.mark_ended_agy_worker_hold(brigade, token, launch, generation);
                    return json!({});
                }
            }
            Ok(Some(false)) => {}
            Ok(None) => {
                let _ = store.mark_ended_agy_worker_hold(brigade, token, launch, generation);
                return json!({});
            }
            Err(_) => break,
        }
        if post
            && artifact.is_some_and(|path| {
                banto_core::agy_idle::pending(&banto_io::agy_idle::read_messages(Path::new(path)))
            })
        {
            if !store
                .end_own_agy_worker_hold(brigade, token, launch, generation)
                .unwrap_or(false)
            {
                let _ = store.mark_ended_agy_worker_hold(brigade, token, launch, generation);
            }
            return json!({});
        }
        if (timing.elapsed)() >= timing.deadline {
            break;
        }
        (timing.between)();
    }
    let _ = store.end_agy_worker_hold(brigade, token, launch, generation);
    json!({})
}

/// A `Stop` held open until the member has mail, and no longer than `waiter`
/// allows. `Some(answer)` when the wait ran; `None` when it could not be started,
/// and the caller answers `{}`.
///
/// Arms a generation of the member's waiter and polls it as the Claude waiter does
/// (`wake.rs`): `Some(true)` is a wake with mail, which answers `continue`;
/// `None` is a generation that something moved past (a model call, the UI, a newer
/// waiter), which answers `{}`. It ends the same way at its deadline or when the
/// store fails; whichever way it ends, short of a generation that something else
/// already moved, it first moves its own generation past itself, so that the tile
/// stops reading the pane as waiting before agy has the answer, and the same mail
/// is not found by a second wait. A failed poll is not told apart from the end of
/// the wait: a mark left armed would read the pane as waiting for as long as it
/// reports `working`, with nobody there.
fn hold_open(
    store: &Store,
    marks: &dyn MarkStore,
    brigade_id: BrigadeId,
    token: &str,
    role: BrigadeRole,
    timing: &Timing<'_>,
) -> Option<Value> {
    let generation = store.arm_hold(brigade_id, token).ok().flatten()?;
    let mut answer = None;
    // At least one poll, then one after each sleep until the deadline.
    loop {
        match store.poll_wake(brigade_id, token, generation) {
            Ok(Some(true)) => {
                let newest = store
                    .unseen_batch(brigade_id, token, role)
                    .map_or(0, |b| b.newest);
                if let Some(woken) = pure::wake_answer(newest) {
                    answer = Some(woken);
                    break;
                }
            }
            Ok(Some(false)) => {}
            // Superseded, or the row is gone: something else ended it, and there is
            // nothing of ours left to end.
            Ok(None) => return Some(json!({})),
            // The store failed: end the hold if it can still be written.
            Err(_) => break,
        }
        if (timing.elapsed)() >= timing.deadline {
            break;
        }
        (timing.between)();
    }
    let _ = store.end_own_hold(brigade_id, token, generation);
    match answer {
        Some(woken) if marks.write(brigade_id, token, &woken.write, None) => Some(woken.output),
        _ => Some(json!({})),
    }
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};
    use std::collections::HashMap;
    use std::time::Duration;

    use banto_core::engine::RELAY_NUDGE_LINE;
    use banto_core::model::BrigadeRole;

    use super::*;

    const CONVERSATION: &str = "aaaaaaaa-0000-0000-0000-000000000001";

    /// Marks kept in memory, with the two ways a real store can fail.
    #[derive(Default)]
    struct Memory {
        marks: RefCell<HashMap<(BrigadeId, String), HookMarks>>,
        cannot_read: bool,
        cannot_write: bool,
        writes: Cell<u32>,
    }

    impl MarkStore for Memory {
        fn read(&self, brigade_id: BrigadeId, token: &str) -> Option<HookMarks> {
            if self.cannot_read {
                return None;
            }
            Some(
                self.marks
                    .borrow()
                    .get(&(brigade_id, token.to_string()))
                    .cloned()
                    .unwrap_or_default(),
            )
        }
        fn write(
            &self,
            brigade_id: BrigadeId,
            token: &str,
            write: &MarkWrite,
            _launch: Option<i64>,
        ) -> bool {
            if self.cannot_write {
                return false;
            }
            self.writes.set(self.writes.get() + 1);
            let mut all = self.marks.borrow_mut();
            let marks = all.entry((brigade_id, token.to_string())).or_default();
            if let Some(briefing) = &write.briefing {
                marks.briefed_at_ms = Some(briefing.at_ms);
                marks.conversation = Some(briefing.conversation.clone());
                marks.briefing_hash = Some(briefing.hash.clone());
            }
            if let Some(id) = write.nudged_id {
                marks.nudged_id = Some(id);
            }
            true
        }
    }

    /// A brigade with a Director and one Worker, and the Director's identity.
    fn director_in_a_cell() -> (Store, HookIdentity) {
        let mut store = Store::open_in_memory().unwrap();
        let brigade_id = store.create_brigade("cell").unwrap();
        store
            .add_brigade_member(brigade_id, "director", BrigadeRole::Director, None)
            .unwrap();
        store
            .add_brigade_member(brigade_id, "worker-1", BrigadeRole::Worker, None)
            .unwrap();
        let identity = HookIdentity {
            brigade_id: Some(brigade_id),
            token: Some("director".to_string()),
            role: Some(BrigadeRole::Director),
        };
        (store, identity)
    }

    fn pane_launched_at(ms: i64) -> PaneEnv {
        PaneEnv {
            conversation: Some(CONVERSATION.to_string()),
            launched_at_ms: Some(ms),
        }
    }

    fn stdin(event: &str, conversation: &str) -> Value {
        json!({"hookEventName": event, "conversationId": conversation,
               "rootConversationId": CONVERSATION, "invocationNum": 0})
    }

    /// One firing at `at_ms` in a pane launched at `launched_ms`.
    fn fire_at(
        event: &str,
        conversation: &str,
        identity: &HookIdentity,
        store: Option<&Store>,
        marks: &dyn MarkStore,
        launched_ms: i64,
        at_ms: u64,
    ) -> Value {
        fire(
            &stdin(event, conversation),
            identity,
            &pane_launched_at(launched_ms),
            &BriefingSource {
                config: &Config::default(),
                data_dir: None,
            },
            store,
            marks,
            &no_waiting(UNIX_EPOCH + Duration::from_millis(at_ms)),
        )
    }

    /// A timing with no time to wait: a `Stop` that would wait polls once and ends.
    fn no_waiting(now: SystemTime) -> Timing<'static> {
        Timing {
            now,
            deadline: Duration::ZERO,
            elapsed: &|| Duration::ZERO,
            between: &|| {},
        }
    }

    /// The first launch, at 1 000 ms, firing at 5 000 ms.
    fn fire_with(
        event: &str,
        conversation: &str,
        identity: &HookIdentity,
        store: Option<&Store>,
        marks: &dyn MarkStore,
    ) -> Value {
        fire_at(event, conversation, identity, store, marks, 1_000, 5_000)
    }

    fn said(output: &Value) -> Vec<String> {
        output["injectSteps"]
            .as_array()
            .map(|steps| {
                steps
                    .iter()
                    .map(|step| step["systemMessage"]["systemMessage"].as_str().unwrap())
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default()
    }

    fn mail_for_the_director(store: &Store, identity: &HookIdentity, body: &str) -> i64 {
        store
            .enqueue_brigade_message(
                identity.brigade_id.unwrap(),
                "worker-1",
                BrigadeRole::Director,
                None,
                body,
            )
            .unwrap()
    }

    #[test]
    fn worker_losing_its_launch_before_write_says_nothing() {
        struct Rebound<'a>(&'a Store);
        impl MarkStore for Rebound<'_> {
            fn read(&self, brigade: BrigadeId, token: &str) -> Option<HookMarks> {
                StoreMarks(self.0).read(brigade, token)
            }
            fn write(
                &self,
                brigade: BrigadeId,
                token: &str,
                write: &MarkWrite,
                launch: Option<i64>,
            ) -> bool {
                self.0
                    .bind_agy_conversation(brigade, token, 1001, "new-root")
                    .unwrap();
                StoreMarks(self.0).write(brigade, token, write, launch)
            }
        }
        let (store, mut identity) = director_in_a_cell();
        identity.token = Some("worker-1".to_string());
        identity.role = Some(BrigadeRole::Worker);
        let before = store
            .hook_marks(identity.brigade_id.unwrap(), "worker-1")
            .unwrap();
        let result = fire_with(
            "PreInvocation",
            CONVERSATION,
            &identity,
            Some(&store),
            &Rebound(&store),
        );
        assert_eq!(result, json!({}));
        assert_eq!(
            store
                .hook_marks(identity.brigade_id.unwrap(), "worker-1")
                .unwrap(),
            before
        );
    }

    #[test]
    fn the_first_call_briefs_the_director_once_and_says_how_to_reach_the_tools() {
        let (store, identity) = director_in_a_cell();
        let marks = Memory::default();
        let first = fire_with(
            "PreInvocation",
            CONVERSATION,
            &identity,
            Some(&store),
            &marks,
        );
        let texts = said(&first);
        assert_eq!(texts.len(), 1, "{first}");
        assert!(texts[0].contains("call_mcp_tool"), "{}", texts[0]);
        assert!(texts[0].contains("ServerName \"banto\""));
        assert!(texts[0].contains("`check_messages`") && texts[0].contains("`add_workers`"));
        assert!(texts[0].contains("worker-1"), "the roster is in it");
        assert_eq!(marks.writes.get(), 1);

        // Every later model call of the launch: nothing to say and nothing written.
        for _ in 0..3 {
            let again = fire_with(
                "PreInvocation",
                CONVERSATION,
                &identity,
                Some(&store),
                &marks,
            );
            assert_eq!(again, json!({}));
        }
        assert_eq!(marks.writes.get(), 1, "a judged launch takes no write lock");
    }

    #[test]
    fn a_roster_that_changes_mid_launch_is_not_briefed_again() {
        // The point of judging once per launch: Workers come and go through a
        // Director's own calls, and each of those would otherwise put the whole
        // briefing into the history once more.
        let (mut store, identity) = director_in_a_cell();
        let marks = Memory::default();
        fire_with(
            "PreInvocation",
            CONVERSATION,
            &identity,
            Some(&store),
            &marks,
        );
        store
            .add_brigade_member(
                identity.brigade_id.unwrap(),
                "worker-2",
                BrigadeRole::Worker,
                None,
            )
            .unwrap();
        let again = fire_with(
            "PreInvocation",
            CONVERSATION,
            &identity,
            Some(&store),
            &marks,
        );
        assert_eq!(again, json!({}));
    }

    #[test]
    fn a_relaunch_with_the_same_text_in_the_same_conversation_only_moves_the_time_on() {
        let (store, identity) = director_in_a_cell();
        let marks = Memory::default();
        fire_at(
            "PreInvocation",
            CONVERSATION,
            &identity,
            Some(&store),
            &marks,
            1_000,
            5_000,
        );
        // The pane is started again (a resume of the same conversation) and judged.
        let again = fire_at(
            "PreInvocation",
            CONVERSATION,
            &identity,
            Some(&store),
            &marks,
            8_000,
            9_000,
        );
        assert_eq!(again, json!({}), "the history already holds it");
        let kept = marks
            .marks
            .borrow()
            .get(&(identity.brigade_id.unwrap(), "director".to_string()))
            .cloned()
            .unwrap();
        assert_eq!(kept.briefed_at_ms, Some(9_000));
        // And it is judged: the same launch's next call writes nothing.
        let writes = marks.writes.get();
        fire_at(
            "PreInvocation",
            CONVERSATION,
            &identity,
            Some(&store),
            &marks,
            8_000,
            9_500,
        );
        assert_eq!(marks.writes.get(), writes);
    }

    #[test]
    fn a_relaunch_after_the_roster_changed_says_the_new_briefing() {
        let (mut store, identity) = director_in_a_cell();
        let marks = Memory::default();
        fire_at(
            "PreInvocation",
            CONVERSATION,
            &identity,
            Some(&store),
            &marks,
            1_000,
            5_000,
        );
        store
            .add_brigade_member(
                identity.brigade_id.unwrap(),
                "worker-2",
                BrigadeRole::Worker,
                None,
            )
            .unwrap();
        let again = fire_at(
            "PreInvocation",
            CONVERSATION,
            &identity,
            Some(&store),
            &marks,
            8_000,
            9_000,
        );
        let texts = said(&again);
        assert_eq!(texts.len(), 1, "{again}");
        assert!(texts[0].contains("worker-2"));
    }

    #[test]
    fn unread_mail_is_announced_once_by_the_line_and_never_by_its_text() {
        let (store, identity) = director_in_a_cell();
        let marks = Memory::default();
        fire_with(
            "PreInvocation",
            CONVERSATION,
            &identity,
            Some(&store),
            &marks,
        );
        mail_for_the_director(&store, &identity, "SECRET-BODY-OF-THE-REPORT");

        let pre = fire_with(
            "PreInvocation",
            CONVERSATION,
            &identity,
            Some(&store),
            &marks,
        );
        assert_eq!(said(&pre), [RELAY_NUDGE_LINE]);
        assert!(!pre.to_string().contains("SECRET-BODY"));
        // Said once for this bundle, by either hook: the Stop of the same turn
        // lets it end, and the model's next call is quiet.
        let pre_again = fire_with(
            "PreInvocation",
            CONVERSATION,
            &identity,
            Some(&store),
            &marks,
        );
        assert_eq!(pre_again, json!({}));
        let stop = fire_with("Stop", CONVERSATION, &identity, Some(&store), &marks);
        assert_eq!(stop, json!({}));
    }

    #[test]
    fn a_stop_that_finds_the_bundle_new_continues_with_the_line_only() {
        let (store, identity) = director_in_a_cell();
        let marks = Memory::default();
        fire_with(
            "PreInvocation",
            CONVERSATION,
            &identity,
            Some(&store),
            &marks,
        );
        mail_for_the_director(&store, &identity, "SECRET-BODY-OF-THE-REPORT");
        let stop = fire_with("Stop", CONVERSATION, &identity, Some(&store), &marks);
        assert_eq!(
            stop,
            json!({"decision": "continue", "reason": RELAY_NUDGE_LINE})
        );
        assert!(!stop.to_string().contains("SECRET-BODY"));
        // The invocation the continuation starts, and the next Stop, do not repeat it.
        assert_eq!(
            fire_with(
                "PreInvocation",
                CONVERSATION,
                &identity,
                Some(&store),
                &marks
            ),
            json!({})
        );
        assert_eq!(
            fire_with("Stop", CONVERSATION, &identity, Some(&store), &marks),
            json!({})
        );
        // The next report is a bundle of its own.
        mail_for_the_director(&store, &identity, "another");
        assert_eq!(
            fire_with("Stop", CONVERSATION, &identity, Some(&store), &marks)["decision"],
            "continue"
        );
    }

    #[test]
    fn a_sub_agent_is_neither_briefed_nor_told_of_mail_it_must_not_read() {
        let (store, identity) = director_in_a_cell();
        let marks = Memory::default();
        mail_for_the_director(&store, &identity, "report");
        for event in ["PreInvocation", "Stop"] {
            let output = fire_with(
                event,
                "a-sub-agents-own-conversation",
                &identity,
                Some(&store),
                &marks,
            );
            assert_eq!(output, json!({}), "{event}");
        }
        assert_eq!(marks.writes.get(), 0, "nothing was recorded");
    }

    #[test]
    fn what_is_not_a_supported_pane_in_a_database_is_left_alone() {
        let (store, identity) = director_in_a_cell();
        let marks = Memory::default();
        // A member row that is not in the database gets nothing, whatever its role.
        let stranger = HookIdentity {
            token: Some("worker-9".to_string()),
            role: Some(BrigadeRole::Worker),
            ..identity
        };
        assert_eq!(
            fire_with(
                "PreInvocation",
                CONVERSATION,
                &stranger,
                Some(&store),
                &marks
            ),
            json!({})
        );
        // No variables at all, an event banto has no hook for, no database.
        let nobody = HookIdentity {
            brigade_id: None,
            token: None,
            role: None,
        };
        assert_eq!(
            fire_with("PreInvocation", CONVERSATION, &nobody, Some(&store), &marks),
            json!({})
        );
        let (store, identity) = director_in_a_cell();
        assert_eq!(
            fire_with("PreToolUse", CONVERSATION, &identity, Some(&store), &marks),
            json!({})
        );
        assert_eq!(
            fire_with("PreInvocation", CONVERSATION, &identity, None, &marks),
            json!({})
        );
        // A pane that did not say when it was started.
        let unlaunched = fire(
            &stdin("PreInvocation", CONVERSATION),
            &identity,
            &PaneEnv {
                conversation: Some(CONVERSATION.to_string()),
                launched_at_ms: None,
            },
            &BriefingSource {
                config: &Config::default(),
                data_dir: None,
            },
            Some(&store),
            &marks,
            &no_waiting(UNIX_EPOCH),
        );
        assert_eq!(unlaunched, json!({}));
        assert_eq!(marks.writes.get(), 0);
    }

    #[test]
    fn marks_that_cannot_be_read_mean_nothing_is_said() {
        let (store, identity) = director_in_a_cell();
        mail_for_the_director(&store, &identity, "report");
        let marks = Memory {
            cannot_read: true,
            ..Memory::default()
        };
        for event in ["PreInvocation", "Stop"] {
            assert_eq!(
                fire_with(event, CONVERSATION, &identity, Some(&store), &marks),
                json!({}),
                "{event}"
            );
        }
    }

    #[test]
    fn a_record_that_cannot_be_kept_turns_the_answer_into_nothing() {
        // An answer given and not recorded would be given again on the next call.
        let (store, identity) = director_in_a_cell();
        mail_for_the_director(&store, &identity, "report");
        let marks = Memory {
            cannot_write: true,
            ..Memory::default()
        };
        for event in ["PreInvocation", "Stop"] {
            assert_eq!(
                fire_with(event, CONVERSATION, &identity, Some(&store), &marks),
                json!({}),
                "{event}"
            );
        }
    }

    #[test]
    fn the_marks_live_in_the_database_between_processes() {
        let (store, identity) = director_in_a_cell();
        let first = fire_with(
            "PreInvocation",
            CONVERSATION,
            &identity,
            Some(&store),
            &StoreMarks(&store),
        );
        assert_eq!(said(&first).len(), 1);
        // A second process is a second `StoreMarks` over the same database.
        let second = fire_with(
            "PreInvocation",
            CONVERSATION,
            &identity,
            Some(&store),
            &StoreMarks(&store),
        );
        assert_eq!(second, json!({}));
        let kept = store
            .hook_marks(identity.brigade_id.unwrap(), "director")
            .unwrap()
            .unwrap();
        assert_eq!(kept.briefed_at_ms, Some(5_000));
        assert_eq!(kept.conversation.as_deref(), Some(CONVERSATION));
        assert!(kept.briefing_hash.is_some());

        mail_for_the_director(&store, &identity, "report");
        let stop = fire_with(
            "Stop",
            CONVERSATION,
            &identity,
            Some(&store),
            &StoreMarks(&store),
        );
        assert_eq!(stop["decision"], "continue");
        // A member the database no longer has records nothing and says nothing.
        let gone = HookIdentity {
            token: Some("someone-else".to_string()),
            ..identity
        };
        assert_eq!(
            fire_with(
                "PreInvocation",
                CONVERSATION,
                &gone,
                Some(&store),
                &StoreMarks(&store)
            ),
            json!({})
        );
    }
    /// A `Stop` of a turn already continued `execution_num` times, held open for
    /// at most `polls` polls, with `between` run between two of them. The clock is
    /// a second per sleep, so `polls` seconds of deadline is `polls` laps.
    fn stop_held(
        execution_num: i64,
        identity: &HookIdentity,
        store: &Store,
        marks: &dyn MarkStore,
        polls: u64,
        between: &dyn Fn(),
    ) -> Value {
        let clock = Cell::new(Duration::ZERO);
        let lap = || {
            clock.set(clock.get() + Duration::from_secs(1));
            between();
        };
        stop_on_clock(
            execution_num,
            identity,
            store,
            marks,
            &Timing {
                now: UNIX_EPOCH + Duration::from_millis(5_000),
                deadline: Duration::from_secs(polls.saturating_sub(1)),
                elapsed: &|| clock.get(),
                between: &lap,
            },
        )
    }

    fn stop_on_clock(
        execution_num: i64,
        identity: &HookIdentity,
        store: &Store,
        marks: &dyn MarkStore,
        timing: &Timing<'_>,
    ) -> Value {
        fire(
            &json!({"hookEventName": "Stop", "conversationId": CONVERSATION,
                    "executionNum": execution_num}),
            identity,
            &pane_launched_at(1_000),
            &BriefingSource {
                config: &Config::default(),
                data_dir: None,
            },
            Some(store),
            marks,
            timing,
        )
    }

    fn armed(store: &Store, identity: &HookIdentity) -> bool {
        store
            .hold_armed(identity.brigade_id.unwrap(), "director")
            .unwrap()
    }

    #[test]
    fn a_stop_with_nothing_unread_arms_and_ends_with_the_line_when_mail_wakes_it() {
        let (store, identity) = director_in_a_cell();
        let br = identity.brigade_id.unwrap();
        let marks = Memory::default();
        let calls = Cell::new(0);
        let out = stop_held(0, &identity, &store, &marks, 100, &|| {
            calls.set(calls.get() + 1);
            // The waiter holds the turn open and the store says so.
            assert!(armed(&store, &identity));
            if calls.get() == 3 {
                let id = mail_for_the_director(&store, &identity, "report");
                assert!(id > 0);
                store.issue_wake(br, "director").unwrap();
            }
        });
        assert_eq!(
            out,
            json!({"decision": "continue", "reason": RELAY_NUDGE_LINE})
        );
        assert_eq!(calls.get(), 3, "ended on the poll after the wake");
        // Not armed any more, and the cursor moved so the continued turn's first
        // model call does not say the line a second time.
        assert!(!armed(&store, &identity));
        let newest = store
            .unseen_batch(br, "director", BrigadeRole::Director)
            .unwrap()
            .newest;
        assert_eq!(marks.read(br, "director").unwrap().nudged_id, Some(newest));
        let next = fire_with(
            "PreInvocation",
            CONVERSATION,
            &identity,
            Some(&store),
            &marks,
        );
        assert!(
            !said(&next).contains(&RELAY_NUDGE_LINE.to_string()),
            "{next}"
        );
    }

    #[test]
    fn a_stop_does_not_arm_with_mail_waiting_nobody_to_hear_from_or_the_cap_reached() {
        let must_not_wait: &dyn Fn() = &|| panic!("a Stop that should not wait polled");
        // Unread mail: the T4 continue, once.
        let (store, identity) = director_in_a_cell();
        mail_for_the_director(&store, &identity, "report");
        let marks = Memory::default();
        let out = stop_held(0, &identity, &store, &marks, 100, must_not_wait);
        assert_eq!(out["decision"], "continue");
        assert!(!armed(&store, &identity));
        // That unread mail, already said: neither a continue nor a wait.
        let out = stop_held(0, &identity, &store, &marks, 100, must_not_wait);
        assert_eq!(out, json!({}));
        assert!(!armed(&store, &identity));

        // A Brigade of the Director alone.
        let mut alone = Store::open_in_memory().unwrap();
        let br = alone.create_brigade("solo").unwrap();
        alone
            .add_brigade_member(br, "director", BrigadeRole::Director, None)
            .unwrap();
        let solo = HookIdentity {
            brigade_id: Some(br),
            token: Some("director".to_string()),
            role: Some(BrigadeRole::Director),
        };
        let out = stop_held(0, &solo, &alone, &Memory::default(), 100, must_not_wait);
        assert_eq!(out, json!({}));
        assert!(!armed(&alone, &solo));

        // The cap, and a count agy did not send.
        let (store, identity) = director_in_a_cell();
        for n in [10, 11] {
            let out = stop_held(n, &identity, &store, &Memory::default(), 100, must_not_wait);
            assert_eq!(out, json!({}), "{n}");
            assert!(!armed(&store, &identity), "{n}");
        }
        let no_count = fire_with(
            "Stop",
            CONVERSATION,
            &identity,
            Some(&store),
            &Memory::default(),
        );
        assert_eq!(no_count, json!({}));
        assert!(!armed(&store, &identity));
    }

    #[test]
    fn a_held_stop_ends_with_nothing_when_the_generation_moves() {
        // 1. The next model call of the conversation.
        let (store, identity) = director_in_a_cell();
        let marks = Memory::default();
        let calls = Cell::new(0);
        let out = stop_held(0, &identity, &store, &marks, 100, &|| {
            calls.set(calls.get() + 1);
            if calls.get() == 2 {
                let pre = fire_with(
                    "PreInvocation",
                    CONVERSATION,
                    &identity,
                    Some(&store),
                    &marks,
                );
                assert!(pre.is_object());
                assert!(!armed(&store, &identity), "the model call ended the hold");
            }
        });
        assert_eq!(out, json!({}));
        assert_eq!(calls.get(), 2, "ended on the next poll");

        // 2. The UI.
        let (store, identity) = director_in_a_cell();
        let br = identity.brigade_id.unwrap();
        let calls = Cell::new(0);
        let out = stop_held(0, &identity, &store, &Memory::default(), 100, &|| {
            calls.set(calls.get() + 1);
            if calls.get() == 4 {
                assert!(store.end_hold(br, "director").unwrap());
            }
        });
        assert_eq!(out, json!({}));
        assert_eq!(calls.get(), 4);

        // 3. A waiter of its own: a newer Stop, which is the older one's end.
        let (store, identity) = director_in_a_cell();
        let br = identity.brigade_id.unwrap();
        let out = stop_held(0, &identity, &store, &Memory::default(), 100, &|| {
            store.arm_hold(br, "director").unwrap();
        });
        assert_eq!(out, json!({}));

        // 4. Its own count: the last resort, and it leaves no hold behind.
        let (store, identity) = director_in_a_cell();
        let calls = Cell::new(0);
        let out = stop_held(0, &identity, &store, &Memory::default(), 5, &|| {
            calls.set(calls.get() + 1);
        });
        assert_eq!(out, json!({}));
        assert_eq!(calls.get(), 4, "five polls with four waits between them");
        assert!(!armed(&store, &identity));
    }

    #[test]
    fn the_wait_ends_by_the_clock_however_long_each_lap_takes() {
        let (store, identity) = director_in_a_cell();
        let clock = Cell::new(Duration::ZERO);
        let laps = Cell::new(0_u32);
        // Each lap is its 250 ms sleep and a little more: the poll, and the
        // scheduler.
        let lap_time = Duration::from_millis(250) + Duration::from_millis(5);
        let lap = || {
            clock.set(clock.get() + lap_time);
            laps.set(laps.get() + 1);
        };
        let deadline = Duration::from_secs(100);
        let out = stop_on_clock(
            0,
            &identity,
            &store,
            &Memory::default(),
            &Timing {
                now: UNIX_EPOCH + Duration::from_millis(5_000),
                deadline,
                elapsed: &|| clock.get(),
                between: &lap,
            },
        );
        assert_eq!(out, json!({}));
        assert!(clock.get() >= deadline, "not before its time");
        assert!(
            clock.get() < deadline + lap_time,
            "ends at the first look after the deadline, not a lap count's worth later: {:?}",
            clock.get()
        );
        // Counting the 400 laps that 100 s of 250 ms sleeps come to would have
        // gone on to 102 s.
        assert!(laps.get() < 400, "{} laps", laps.get());
        assert!(!armed(&store, &identity));
    }

    #[test]
    fn a_store_that_fails_to_poll_still_has_its_hold_ended() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("banto.db");
        let mut store = Store::open(&path).unwrap();
        let brigade_id = store.create_brigade("cell").unwrap();
        store
            .add_brigade_member(brigade_id, "director", BrigadeRole::Director, None)
            .unwrap();
        store
            .add_brigade_member(brigade_id, "worker-1", BrigadeRole::Worker, None)
            .unwrap();
        let identity = HookIdentity {
            brigade_id: Some(brigade_id),
            token: Some("director".to_string()),
            role: Some(BrigadeRole::Director),
        };
        let calls = Cell::new(0);
        let out = stop_held(0, &identity, &store, &Memory::default(), 100, &|| {
            calls.set(calls.get() + 1);
            assert!(armed(&store, &identity), "armed through the first laps");
            // Another process breaks what the poll reads and nothing else: the next
            // poll fails, and ending the hold still can.
            rusqlite::Connection::open(&path)
                .unwrap()
                .execute_batch("ALTER TABLE brigade_members RENAME COLUMN wake_received TO gone")
                .unwrap();
        });
        assert_eq!(out, json!({}));
        assert_eq!(calls.get(), 1, "it gave up at the first failed poll");
        assert!(!armed(&store, &identity), "and left no mark armed");
    }

    #[test]
    fn a_wake_for_mail_already_read_does_not_end_the_wait() {
        let (store, identity) = director_in_a_cell();
        let br = identity.brigade_id.unwrap();
        let calls = Cell::new(0);
        let out = stop_held(0, &identity, &store, &Memory::default(), 6, &|| {
            calls.set(calls.get() + 1);
            // A wake with nothing unread addressed to the Director.
            store.issue_wake(br, "director").unwrap();
        });
        assert_eq!(out, json!({}));
        assert_eq!(calls.get(), 5, "it polled to its own end");
    }

    #[test]
    fn a_model_call_with_no_hold_armed_writes_nothing() {
        let (store, identity) = director_in_a_cell();
        let br = identity.brigade_id.unwrap();
        let marks = Memory::default();
        fire_with(
            "PreInvocation",
            CONVERSATION,
            &identity,
            Some(&store),
            &marks,
        );
        // No generation was advanced: the next waiter is the first.
        assert_eq!(store.arm_hold(br, "director").unwrap(), Some(1));
    }

    /// A brigade with a Goinkyo and a Planner, as `briefing_for` reads its roster.
    fn a_cell_with_a_goinkyo_and_a_planner() -> (Store, BrigadeId) {
        let mut store = Store::open_in_memory().unwrap();
        let brigade_id = store.create_brigade("cell").unwrap();
        for (token, role) in [
            ("director", BrigadeRole::Director),
            ("goinkyo", BrigadeRole::Goinkyo),
            ("planner", BrigadeRole::Planner),
        ] {
            store
                .add_brigade_member(brigade_id, token, role, None)
                .unwrap();
        }
        (store, brigade_id)
    }

    fn identity_of(brigade_id: BrigadeId, token: &str, role: BrigadeRole) -> HookIdentity {
        HookIdentity {
            brigade_id: Some(brigade_id),
            token: Some(token.to_string()),
            role: Some(role),
        }
    }

    #[test]
    fn an_agy_goinkyo_is_told_the_request_file_the_data_directory_derives() {
        let (store, brigade_id) = a_cell_with_a_goinkyo_and_a_planner();
        let dir = DataDir::new(std::env::temp_dir().join("banto data"));
        let identity = identity_of(brigade_id, "goinkyo", BrigadeRole::Goinkyo);
        let briefing = briefing_for(
            &BriefingSource {
                config: &Config::default(),
                data_dir: Some(&dir),
            },
            &store,
            &identity,
            brigade_id,
            "goinkyo",
            BrigadeRole::Goinkyo,
        )
        .unwrap();
        let path = dir
            .goinkyo_request_path(brigade_id)
            .unwrap()
            .to_string_lossy()
            .into_owned();
        assert!(briefing.contains(&path), "{briefing}");
        assert!(!briefing.contains("{request}"), "{briefing}");
        assert!(briefing.ends_with(banto_io::codex_briefing::BRIEFING_LAST_SENTENCE));
    }

    #[test]
    fn an_agy_planners_briefing_names_its_request_file_and_never_the_goinkyos() {
        let (store, brigade_id) = a_cell_with_a_goinkyo_and_a_planner();
        let dir = DataDir::new(std::env::temp_dir().join("banto data"));
        let identity = identity_of(brigade_id, "planner", BrigadeRole::Planner);
        let briefing = briefing_for(
            &BriefingSource {
                config: &Config::default(),
                data_dir: Some(&dir),
            },
            &store,
            &identity,
            brigade_id,
            "planner",
            BrigadeRole::Planner,
        )
        .unwrap();
        // The paragraph writes the path with forward slashes.
        let path = dir
            .planner_request_path(brigade_id)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        assert!(
            briefing.contains(&format!("The operator's request is in the file {path}.")),
            "{briefing}"
        );
        let goinkyo = dir.goinkyo_request_path(brigade_id).unwrap();
        assert!(
            !briefing.contains(&*goinkyo.to_string_lossy().replace('\\', "/")),
            "{briefing}"
        );
    }

    /// What the hook says on a member's first call, with the data directory the
    /// request file derives from, in a pane launched after the row was made.
    fn first_call_with_a_data_directory(
        store: &Store,
        identity: &HookIdentity,
        dir: &DataDir,
    ) -> Value {
        fire(
            &stdin("PreInvocation", CONVERSATION),
            identity,
            &pane_launched_at(i64::MAX / 2),
            &BriefingSource {
                config: &Config::default(),
                data_dir: Some(dir),
            },
            Some(store),
            &Memory::default(),
            &no_waiting(UNIX_EPOCH + Duration::from_millis(5_000)),
        )
    }

    #[test]
    fn the_hook_of_a_goinkyo_or_a_planner_says_the_briefing_with_the_request_file_on_its_first_call()
     {
        let (store, brigade_id) = a_cell_with_a_goinkyo_and_a_planner();
        let dir = DataDir::new(std::env::temp_dir().join("banto data"));
        for (token, role, path) in [
            (
                "goinkyo",
                BrigadeRole::Goinkyo,
                dir.goinkyo_request_path(brigade_id).unwrap(),
            ),
            (
                "planner",
                BrigadeRole::Planner,
                dir.planner_request_path(brigade_id).unwrap(),
            ),
        ] {
            let identity = identity_of(brigade_id, token, role);
            let output = first_call_with_a_data_directory(&store, &identity, &dir);
            let said = said(&output);
            assert_eq!(said.len(), 1, "{token}: {output}");
            // Goinkyo's paragraph writes the path as it is, the Planner's with
            // forward slashes: either way the file this role reads is named.
            let path = path.to_string_lossy();
            assert!(
                said[0].contains(&*path) || said[0].contains(&path.replace('\\', "/")),
                "{token}: {}",
                said[0]
            );
            assert!(!said[0].contains("{request}"), "{token}: {}", said[0]);
            // The hook bound the pane's conversation on that call.
            assert_eq!(
                store
                    .agy_bindings(brigade_id)
                    .unwrap()
                    .into_iter()
                    .find(|(member, _)| member == token)
                    .map(|(_, binding)| binding.conversation_id),
                Some(CONVERSATION.to_string()),
                "{token}"
            );
        }
    }

    #[test]
    fn without_a_data_directory_an_agy_planner_still_gets_its_rules() {
        let (store, brigade_id) = a_cell_with_a_goinkyo_and_a_planner();
        let identity = identity_of(brigade_id, "planner", BrigadeRole::Planner);
        let briefing = briefing_for(
            &BriefingSource {
                config: &Config::default(),
                data_dir: None,
            },
            &store,
            &identity,
            brigade_id,
            "planner",
            BrigadeRole::Planner,
        )
        .expect("a Planner always has instructions");
        assert!(!briefing.contains("request is in the file"), "{briefing}");
        assert!(
            briefing.contains("Write the Plan with write_plan"),
            "{briefing}"
        );
    }
}
