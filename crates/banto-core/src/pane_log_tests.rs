//! Tests for the pane lifecycle log's pure lines. Every fixture is synthetic.

use std::path::PathBuf;

use super::*;
use crate::engine::{
    Cmd, GoinkyoGuardFacts, GoinkyoLook, GoinkyoObservation, GoinkyoRow, GoinkyoSpawnCandidate,
    MemoryUnavailable, SpawnRefusal, StoreIntent, decide_goinkyo,
};
use crate::input::InputEvent;
use crate::model::{BrigadeRole, PtyExitReason, Quiescence, SessionToOpen, StoredLayout};

/// Text that must never reach a line. It is token-shaped on purpose: a text field
/// passed through `token()` or `id()` by mistake would let it through, and this
/// test is what catches that. Identifiers that the log does write (member tokens,
/// session ids) are given ordinary values below, so the marker can only come
/// from a field the log must not print.
const MARKER: &str = "zqxmarker";

fn marker_pathbuf() -> PathBuf {
    PathBuf::from(MARKER)
}

fn written_text(lines: &[Line]) -> String {
    lines
        .iter()
        .map(|line| line.render(1_000, 5))
        .collect::<Vec<_>>()
        .join("\n")
}

fn assert_no_marker(text: &str) {
    assert!(!text.contains(MARKER), "a line leaked the marker: {text}");
}

#[test]
fn every_text_carrying_variant_leaves_its_marker_out() {
    let key = SessionKey::from_id("sess-1");
    let facts = PaneFacts {
        asked: true,
        member: Some((9, "worker-a".to_string())),
        pid: Some(4321),
        was: Some(Quiescence::NotIdle),
        input_ago_ms: Some(1234),
    };
    let text_events = vec![
        Event::Input(InputEvent::Paste(MARKER.to_string())),
        Event::PtyOutput {
            key: key.clone(),
            chunk: MARKER.as_bytes().to_vec(),
        },
        Event::PtyExited {
            key: key.clone(),
            reason: Some(PtyExitReason::Signal("SIGTERM".to_string())),
        },
        Event::PtyOutputLost { key: key.clone() },
        Event::PtyWriteDropped { key: key.clone() },
        Event::Spawned {
            key: key.clone(),
            agent: Some(AgentKind::Codex),
        },
        Event::SpawnFailed {
            key: key.clone(),
            error: MARKER.to_string(),
            refusal: SpawnRefusal::PtyOpen,
            os_error: Some(2),
        },
        Event::SharedMemoryUnavailable {
            key: key.clone(),
            reason: MemoryUnavailable::ProjectLookupFailed,
        },
        Event::DiscoveryResult {
            key: key.clone(),
            session_id: "sess-1".to_string(),
            member: Some((9, "worker-a".to_string())),
        },
        Event::MemberSessionForked {
            brigade_id: 9,
            token: "worker-a".to_string(),
            old_id: "sess-1".to_string(),
            new_id: "sess-2".to_string(),
            held_by_row: false,
        },
        Event::PaneSessionMoved {
            old_id: "sess-1".to_string(),
            new_id: "sess-2".to_string(),
            held_by_row: false,
        },
        Event::MembershipResolved {
            session_id: "sess-1".to_string(),
            membership: Some((9, "worker-a".to_string(), BrigadeRole::Worker)),
            members: Some(vec![(
                "worker-a".to_string(),
                BrigadeRole::Worker,
                Some("sess-1".to_string()),
            )]),
            layout: None,
            names: vec![(MARKER.to_string(), MARKER.to_string())],
            worker_rows: Vec::new(),
        },
        Event::BrigadeFormed {
            director_row_id: MARKER.to_string(),
            name: MARKER.to_string(),
            cwd: marker_pathbuf(),
            worker_agent: AgentKind::Codex,
            worker_model: MARKER.to_string(),
            worker_effort: MARKER.to_string(),
            result: Err(MARKER.to_string()),
        },
        Event::WorkerAdded {
            brigade_id: 9,
            cwd: marker_pathbuf(),
            worker_agent: AgentKind::ClaudeCode,
            worker_model: MARKER.to_string(),
            worker_effort: MARKER.to_string(),
            result: Err(MARKER.to_string()),
        },
        Event::Disbanded {
            brigade_id: 9,
            result: Err(MARKER.to_string()),
        },
        Event::WorkerDismissed {
            brigade_id: 9,
            result: Err(MARKER.to_string()),
        },
        Event::ExitedWorkerDismissed {
            brigade_id: 9,
            token: "worker-a".to_string(),
            repeated: false,
            result: Err(MARKER.to_string()),
        },
        Event::StartupNotices {
            notices: vec![MARKER.to_string()],
        },
        // crit's stderr is its own text, and the shell's reason is an error message.
        Event::CritClientEnded {
            brigade_id: 9,
            generation: 2,
            result: Ok(crate::crit::CritExit {
                code: Some(0),
                stderr: format!("approved: true\n{MARKER}"),
            }),
        },
        Event::CritClientEnded {
            brigade_id: 9,
            generation: 3,
            result: Err(MARKER.to_string()),
        },
        // A conversation's id is the product's own text.
        Event::AgyIndexRead {
            panes: vec![SessionKey::from_id(MARKER)],
            rows: vec![crate::agy_bind::AgySeen {
                id: MARKER.to_string(),
                open: true,
                panes: vec![SessionKey::from_id(MARKER)],
            }],
            ids: vec![MARKER.to_string()],
        },
        Event::AgyIndexUnreadable {
            panes: vec![SessionKey::from_id(MARKER)],
            failure: Some(crate::agy_bind::AgyIndexFailure {
                stage: crate::agy_bind::AgyIndexStage::Query,
                class: crate::agy_bind::AgyIndexClass::NoTable,
                code: Some(1),
            }),
        },
        // A reason can carry a path or an error message of the product's own.
        Event::ProductsUnreadable {
            unreadable: vec![crate::model::ProductUnreadable {
                agent: AgentKind::Agy,
                reason: MARKER.to_string(),
            }],
        },
    ];
    let mut written = Vec::new();
    for ev in &text_events {
        written.extend(event_lines(ev, &facts));
    }
    assert_no_marker(&written_text(&written));

    let open = Cmd::OpenEmbedded {
        key: key.clone(),
        target: SessionToOpen {
            id: "sess-1".to_string(),
            agent: AgentKind::ClaudeCode,
            title: MARKER.to_string(),
            cwd: marker_pathbuf(),
        },
        brigade: Some((9, "worker-a".to_string(), BrigadeRole::Worker)),
        model: Some(MARKER.to_string()),
        effort: Some(MARKER.to_string()),
        permission_mode: Some(MARKER.to_string()),
        disallowed_tools: Some(MARKER.to_string()),
        autocompact: Some(MARKER.to_string()),
        first_prompt: None,
    };
    let cmds = vec![
        open,
        Cmd::HangUpPty { key: key.clone() },
        Cmd::Store(StoreIntent::RecordInterruptOutcome {
            brigade_id: 9,
            token: "worker-a".to_string(),
            message_id: 4,
            outcome: crate::model::InterruptOutcome::NoPane,
            why: Some(crate::model::InterruptWhy::Starting),
        }),
        Cmd::KillPty { key: key.clone() },
        // The Plan's text goes to crit and not to a line.
        Cmd::StartCrit {
            brigade_id: 9,
            number: 3,
            version: 2,
            generation: 4,
            body: MARKER.to_string(),
            no_open: false,
        },
        Cmd::OpenCodexTrustPane { key: key.clone() },
        Cmd::RekeyPty {
            from: key.clone(),
            to: SessionKey::from_id("sess-2"),
        },
        Cmd::WritePty {
            key: key.clone(),
            bytes: MARKER.as_bytes().to_vec(),
        },
        Cmd::ForwardClipboardToHost {
            bytes: MARKER.as_bytes().to_vec(),
        },
        Cmd::ReadCodexCatalog { round: 1 },
        Cmd::Store(StoreIntent::FormBrigade {
            director_row_id: MARKER.to_string(),
            director_agent: AgentKind::Codex,
            name: MARKER.to_string(),
            cwd: marker_pathbuf(),
            worker_count: 2,
            worker_agent: AgentKind::Codex,
            worker_model: MARKER.to_string(),
            worker_effort: MARKER.to_string(),
        }),
        Cmd::Store(StoreIntent::AddWorker {
            brigade_id: 9,
            cwd: marker_pathbuf(),
            worker_agent: AgentKind::Codex,
            worker_model: MARKER.to_string(),
            worker_effort: MARKER.to_string(),
        }),
        Cmd::Store(StoreIntent::Disband { brigade_id: 9 }),
        Cmd::Store(StoreIntent::DismissWorker {
            brigade_id: 9,
            token: "worker-a".to_string(),
        }),
        Cmd::Store(StoreIntent::DismissExitedWorker {
            brigade_id: 9,
            token: "worker-a".to_string(),
            repeated: true,
        }),
        Cmd::Store(StoreIntent::SetMemberSession {
            brigade_id: 9,
            token: "worker-a".to_string(),
            session_id: "sess-1".to_string(),
        }),
        Cmd::Store(StoreIntent::ClearMemberSession {
            brigade_id: 9,
            token: "worker-a".to_string(),
        }),
        Cmd::Store(StoreIntent::SetPin {
            id: MARKER.to_string(),
            pinned: true,
        }),
        Cmd::Store(StoreIntent::Archive {
            id: MARKER.to_string(),
            title: MARKER.to_string(),
        }),
        Cmd::Store(StoreIntent::Unarchive {
            id: MARKER.to_string(),
            title: MARKER.to_string(),
        }),
        Cmd::Store(StoreIntent::JoinGroup {
            session_id: MARKER.to_string(),
            target: crate::engine::GroupJoinTargetData::New(MARKER.to_string()),
        }),
        Cmd::Store(StoreIntent::RenameGroup {
            group_id: 3,
            old_name: MARKER.to_string(),
            new_name: MARKER.to_string(),
        }),
        Cmd::Store(StoreIntent::DeleteGroup {
            group_id: 3,
            name: MARKER.to_string(),
        }),
        Cmd::Store(StoreIntent::ResolveMembership {
            session_id: MARKER.to_string(),
        }),
        Cmd::Store(StoreIntent::SaveBrigadeLayout {
            brigade_id: 9,
            layout: StoredLayout::default(),
        }),
        Cmd::Store(StoreIntent::SaveSidebarWidth { width: 30 }),
        Cmd::Store(StoreIntent::SaveBellWhenFocused { on: true }),
        Cmd::Store(StoreIntent::ClearRequest {
            brigade_id: 9,
            seq: 1,
        }),
        Cmd::Store(StoreIntent::SaveLastWorkerAgent {
            agent: AgentKind::Codex,
        }),
    ];
    let cmd_facts = CmdFacts {
        handle_present: true,
        replaced: true,
        pid: Some(77),
    };
    let lines: Vec<Line> = cmds
        .iter()
        .filter_map(|cmd| cmd_line(cmd, "PtyExited", cmd_facts))
        .collect();
    assert_no_marker(&written_text(&lines));
}

#[test]
fn start_line_has_the_fixed_fields_in_order() {
    let line = start_line("0.1.0", "0123456789ab", "yes", 23, 4242);
    assert_eq!(
        line.render(1_000, 5),
        "1000 panes +5ms start version=0.1.0 commit=0123456789ab dirty=yes schema=23 pid=4242"
    );
}

#[test]
fn pty_exit_line_names_the_pane_its_member_and_the_reason() {
    let ev = Event::PtyExited {
        key: SessionKey::from_id("sess-1"),
        reason: Some(PtyExitReason::Code(0)),
    };
    let facts = PaneFacts {
        asked: false,
        member: Some((7, "worker-a".to_string())),
        pid: Some(4321),
        was: Some(Quiescence::Idle),
        input_ago_ms: Some(2500),
    };
    let lines = event_lines(&ev, &facts);
    assert_eq!(lines.len(), 1);
    assert_eq!(
        lines[0].render(1_000, 5),
        "1000 panes +5ms PtyExited key=sess-1 pid=4321 brigade=7 member=worker-a asked=no was=idle input_ago_ms=2500 exit=code code=0"
    );
}

#[test]
fn agy_index_unreadable_line_says_where_the_read_failed_in_fixed_words() {
    use crate::agy_bind::{AgyIndexClass, AgyIndexFailure, AgyIndexStage};
    let panes = vec![SessionKey::from_id("sess-1"), SessionKey::from_id("sess-2")];
    let line = |failure| {
        let ev = Event::AgyIndexUnreadable {
            panes: panes.clone(),
            failure,
        };
        let lines = event_lines(&ev, &PaneFacts::default());
        assert_eq!(lines.len(), 1);
        lines[0].render(1_000, 5)
    };
    assert_eq!(
        line(Some(AgyIndexFailure {
            stage: AgyIndexStage::Query,
            class: AgyIndexClass::NoTable,
            code: Some(1),
        })),
        "1000 panes +5ms AgyIndexUnreadable panes=2 stage=query class=no_table code=1"
    );
    assert_eq!(
        line(Some(AgyIndexFailure {
            stage: AgyIndexStage::Metadata,
            class: AgyIndexClass::Io,
            code: None,
        })),
        "1000 panes +5ms AgyIndexUnreadable panes=2 stage=metadata class=io code=none"
    );
    // A stream recorded before failures were classified.
    assert_eq!(
        line(None),
        "1000 panes +5ms AgyIndexUnreadable panes=2 stage=none class=none code=none"
    );
}

#[test]
fn pty_exit_line_says_what_the_pane_was_doing_in_one_fixed_word() {
    let ev = Event::PtyExited {
        key: SessionKey::from_id("sess-1"),
        reason: None,
    };
    let body = |was, input_ago_ms| {
        let facts = PaneFacts {
            was,
            input_ago_ms,
            ..PaneFacts::default()
        };
        event_lines(&ev, &facts)[0].body()
    };
    for (was, word) in [
        (Some(Quiescence::Idle), "idle"),
        (Some(Quiescence::NotIdle), "not_idle"),
        (Some(Quiescence::Background), "background"),
        (Some(Quiescence::Unknown), "unknown"),
        (None, "unknown"),
    ] {
        assert!(
            body(was, None).contains(&format!(" was={word} input_ago_ms=none ")),
            "{was:?}: {}",
            body(was, None)
        );
    }
    assert!(body(None, Some(0)).contains(" input_ago_ms=0 "));
}

#[test]
fn spawn_failure_line_carries_the_refusal_word_and_os_error_number() {
    let ev = Event::SpawnFailed {
        key: SessionKey::from_id("sess-2"),
        error: "already running elsewhere".to_string(),
        refusal: SpawnRefusal::AlreadyRunning,
        os_error: None,
    };
    let lines = event_lines(&ev, &PaneFacts::default());
    assert_eq!(
        lines[0].body(),
        "SpawnFailed key=sess-2 refusal=already_running os_error=none"
    );
}

#[test]
fn a_crit_review_leaves_its_start_reopen_stop_and_how_the_client_ended_and_an_ignored_key_its_reason()
 {
    let start = Cmd::StartCrit {
        brigade_id: 1,
        number: 2,
        version: 3,
        generation: 4,
        body: "text".to_string(),
        no_open: false,
    };
    assert_eq!(
        cmd_line(&start, "Input", CmdFacts::default())
            .unwrap()
            .body(),
        "CritStart by=Input brigade=1 plan=2 version=3 generation=4"
    );
    let followed = Cmd::StartCrit {
        brigade_id: 1,
        number: 2,
        version: 3,
        generation: 5,
        body: "text".to_string(),
        no_open: true,
    };
    assert_eq!(
        cmd_line(&followed, "CritDraftRead", CmdFacts::default())
            .unwrap()
            .body(),
        "CritStart by=CritDraftRead brigade=1 plan=2 version=3 generation=5 follow=yes"
    );
    let overtaken = Cmd::NoteCritSuperseded {
        brigade_id: 1,
        number: 2,
        shown: 3,
        draft: 4,
    };
    assert!(is_logged_cmd(&overtaken));
    assert_eq!(
        cmd_line(&overtaken, "Tick", CmdFacts::default())
            .unwrap()
            .body(),
        "CritSuperseded by=Tick brigade=1 plan=2 shown=3 draft=4"
    );
    let stop = Cmd::StopCrit {
        brigade_id: 1,
        number: 2,
        reason: crate::crit::CritStopReason::PlanGone,
    };
    assert_eq!(
        cmd_line(&stop, "PlannerObserved", CmdFacts::default())
            .unwrap()
            .body(),
        "CritStop by=PlannerObserved brigade=1 plan=2 reason=plan_gone"
    );
    let reopen = Cmd::OpenCritBrowser {
        brigade_id: 1,
        number: 2,
    };
    assert_eq!(
        cmd_line(&reopen, "Input", CmdFacts::default())
            .unwrap()
            .body(),
        "CritReopen by=Input brigade=1 plan=2"
    );
    for (reason, word) in [
        (crate::crit::CritKeyIgnored::NotConfigured, "not_configured"),
        (
            crate::crit::CritKeyIgnored::NothingToRead,
            "nothing_to_read",
        ),
    ] {
        assert_eq!(
            cmd_line(
                &Cmd::NoteCritKeyIgnored { reason },
                "Input",
                CmdFacts::default()
            )
            .unwrap()
            .body(),
            format!("CritKeyIgnored by=Input reason={word}")
        );
    }
    let ended = |result| {
        event_lines(
            &Event::CritClientEnded {
                brigade_id: 1,
                generation: 4,
                result,
            },
            &PaneFacts::default(),
        )
        .iter()
        .map(Line::body)
        .collect::<Vec<_>>()
    };
    let exit = |code, stderr: &str| {
        Ok(crate::crit::CritExit {
            code,
            stderr: stderr.to_string(),
        })
    };
    assert_eq!(
        ended(exit(Some(0), "approved: true\n")),
        ["CritClientEnded brigade=1 generation=4 exit=code code=0 verdict=approved"]
    );
    assert_eq!(
        ended(exit(Some(0), "approved: false\n")),
        ["CritClientEnded brigade=1 generation=4 exit=code code=0 verdict=rejected"]
    );
    assert_eq!(
        ended(exit(Some(1), "")),
        ["CritClientEnded brigade=1 generation=4 exit=code code=1 verdict=none"]
    );
    assert_eq!(
        ended(exit(None, "")),
        ["CritClientEnded brigade=1 generation=4 exit=no_code verdict=none"]
    );
    assert_eq!(
        ended(Err("could not run crit".to_string())),
        ["CritClientEnded brigade=1 generation=4 exit=error verdict=none"]
    );

    // The listener's reports carry the verdict and a short word, never what crit sent.
    let heard = |heard| {
        event_lines(
            &Event::CritListened {
                brigade_id: 1,
                generation: 5,
                heard,
            },
            &PaneFacts::default(),
        )
        .iter()
        .map(Line::body)
        .collect::<Vec<_>>()
    };
    use crate::crit::{Listened, Verdict};
    assert_eq!(
        heard(Listened::Attached),
        ["CritListening brigade=1 generation=5"]
    );
    assert_eq!(
        heard(Listened::Heard(Verdict::Approved)),
        ["CritFinishHeard brigade=1 generation=5 via=listener approved=yes"]
    );
    assert_eq!(
        heard(Listened::Heard(Verdict::Rejected)),
        ["CritFinishHeard brigade=1 generation=5 via=listener approved=no"]
    );
    assert_eq!(
        heard(Listened::CannotListen("api_version_2".to_string())),
        ["CritCannotListen brigade=1 generation=5 why=api_version_2"]
    );
    assert_eq!(
        heard(Listened::CannotListen(
            "a reply with the operator's words".to_string()
        )),
        ["CritCannotListen brigade=1 generation=5 why=?"],
        "a reason that is not a plain word is not written"
    );
    assert_eq!(
        heard(Listened::Silent("no_answer".to_string())),
        ["CritDaemonSilent brigade=1 generation=5 why=no_answer"]
    );
    assert_eq!(
        heard(Listened::Gone),
        ["CritDaemonGone brigade=1 generation=5"]
    );
    let listen = Cmd::ListenCrit {
        brigade_id: 1,
        number: 2,
        version: 3,
        generation: 5,
    };
    assert_eq!(
        cmd_line(&listen, "Input", CmdFacts::default())
            .unwrap()
            .body(),
        "CritListen by=Input brigade=1 plan=2 version=3 generation=5"
    );
    for (reason, word) in [
        (crate::crit::CritStopReason::CannotListen, "cannot_listen"),
        (
            crate::crit::CritStopReason::ReplacedBeforeFinish,
            "replaced_before_finish",
        ),
    ] {
        let stop = Cmd::StopCrit {
            brigade_id: 1,
            number: 2,
            reason,
        };
        assert_eq!(
            cmd_line(&stop, "Input", CmdFacts::default())
                .unwrap()
                .body(),
            format!("CritStop by=Input brigade=1 plan=2 reason={word}")
        );
    }
}

#[test]
fn a_membership_resolution_is_one_line_per_roster_entry() {
    let ev = Event::MembershipResolved {
        session_id: "dir-1".to_string(),
        membership: Some((3, "worker-a".to_string(), BrigadeRole::Worker)),
        members: Some(vec![
            (
                "director".to_string(),
                BrigadeRole::Director,
                Some("dir-1".to_string()),
            ),
            ("worker-a".to_string(), BrigadeRole::Worker, None),
        ]),
        layout: None,
        names: Vec::new(),
        worker_rows: Vec::new(),
    };
    let lines = event_lines(&ev, &PaneFacts::default());
    let bodies: Vec<String> = lines.iter().map(Line::body).collect();
    assert_eq!(
        bodies,
        vec![
            "MembershipResolved session=dir-1 brigade=3 member=worker-a role=worker roster=2",
            "MembershipRoster member=director role=director brigade=3 member_session=dir-1",
            "MembershipRoster member=worker-a role=worker brigade=3 member_session=none",
        ]
    );
}

#[test]
fn a_store_intent_that_is_not_about_a_member_writes_nothing() {
    let archive = Cmd::Store(StoreIntent::Archive {
        id: "s".to_string(),
        title: "t".to_string(),
    });
    assert!(cmd_line(&archive, "Tick", CmdFacts::default()).is_none());
    assert!(cmd_line(&Cmd::Reload, "Tick", CmdFacts::default()).is_none());
    assert!(
        cmd_line(
            &Cmd::WritePty {
                key: SessionKey::from_id("s"),
                bytes: Vec::new(),
            },
            "Input",
            CmdFacts::default()
        )
        .is_none()
    );
}

#[test]
fn every_written_cmd_line_carries_the_event_that_produced_it() {
    let kill = cmd_line(
        &Cmd::KillPty {
            key: SessionKey::from_id("sess-3"),
        },
        "Tick",
        CmdFacts {
            handle_present: true,
            replaced: false,
            pid: None,
        },
    )
    .expect("KillPty is written");
    assert_eq!(kill.body(), "KillPty key=sess-3 by=Tick handle=yes");
    let hangup = cmd_line(
        &Cmd::HangUpPty {
            key: SessionKey::from_id("sess-3"),
        },
        "Input",
        CmdFacts {
            handle_present: true,
            replaced: false,
            pid: None,
        },
    )
    .expect("HangUpPty is written");
    assert_eq!(hangup.body(), "HangUpPty key=sess-3 by=Input handle=yes");
    let decided = |why| {
        cmd_line(
            &Cmd::Store(StoreIntent::RecordInterruptOutcome {
                brigade_id: 5,
                token: "worker-2".to_string(),
                message_id: 11,
                outcome: crate::model::InterruptOutcome::NoPane,
                why,
            }),
            "Tick",
            CmdFacts::default(),
        )
        .expect("a decided interrupt is written")
        .body()
    };
    assert_eq!(
        decided(Some(crate::model::InterruptWhy::NotRunning)),
        "Store intent=RecordInterruptOutcome by=Tick brigade=5 member=worker-2 message=11 \
         outcome=no-pane why=not-running"
    );
    assert_eq!(
        decided(None),
        "Store intent=RecordInterruptOutcome by=Tick brigade=5 member=worker-2 message=11 \
         outcome=no-pane"
    );
    let disband = cmd_line(
        &Cmd::Store(StoreIntent::Disband { brigade_id: 5 }),
        "ExitedWorkerDismissed",
        CmdFacts::default(),
    )
    .expect("Disband is written");
    assert_eq!(
        disband.body(),
        "Store intent=Disband by=ExitedWorkerDismissed brigade=5"
    );
}

#[test]
fn is_logged_cmd_agrees_with_the_line_cmd_line_writes() {
    let cmds = [
        Cmd::HangUpPty {
            key: SessionKey::from_id("s"),
        },
        Cmd::KillPty {
            key: SessionKey::from_id("s"),
        },
        Cmd::Store(StoreIntent::RecordInterruptOutcome {
            brigade_id: 1,
            token: "worker-1".to_string(),
            message_id: 2,
            outcome: crate::model::InterruptOutcome::Armed,
            why: None,
        }),
        Cmd::Store(StoreIntent::Disband { brigade_id: 5 }),
        Cmd::Store(StoreIntent::Archive {
            id: "s".to_string(),
            title: "t".to_string(),
        }),
        Cmd::StartCrit {
            brigade_id: 1,
            number: 2,
            version: 3,
            generation: 4,
            body: String::new(),
            no_open: false,
        },
        Cmd::StopCrit {
            brigade_id: 1,
            number: 2,
            reason: crate::crit::CritStopReason::PlanGone,
        },
        Cmd::ListenCrit {
            brigade_id: 1,
            number: 2,
            version: 3,
            generation: 4,
        },
        Cmd::OpenCritBrowser {
            brigade_id: 1,
            number: 2,
        },
        Cmd::NoteCritKeyIgnored {
            reason: crate::crit::CritKeyIgnored::NothingToRead,
        },
        Cmd::Reload,
        Cmd::WritePty {
            key: SessionKey::from_id("s"),
            bytes: Vec::new(),
        },
    ];
    for cmd in &cmds {
        assert_eq!(
            is_logged_cmd(cmd),
            cmd_line(cmd, "Tick", CmdFacts::default()).is_some(),
            "{cmd:?}"
        );
    }
}

#[test]
fn an_unwritten_event_has_no_line() {
    assert!(
        event_lines(
            &Event::Tick {
                relay: Vec::new(),
                brigades: Vec::new(),
            },
            &PaneFacts::default()
        )
        .is_empty()
    );
    assert!(
        event_lines(
            &Event::WindowFocusChanged { focused: true },
            &PaneFacts::default()
        )
        .is_empty()
    );
}

#[test]
fn the_pane_facts_are_read_for_an_exit_or_a_spawn_only() {
    let key = SessionKey::from_id("sess-7");
    assert_eq!(
        pane_facts_key(&Event::PtyOutputLost { key: key.clone() }),
        Some(&key)
    );
    assert!(
        pane_facts_key(&Event::Tick {
            relay: Vec::new(),
            brigades: Vec::new(),
        })
        .is_none()
    );
}

#[test]
fn a_token_is_kept_only_when_it_is_plain() {
    assert_eq!(token("worker-a.1_b"), "worker-a.1_b");
    assert_eq!(token("two words"), UNKNOWN);
    assert_eq!(token(""), UNKNOWN);
    assert_eq!(token(&"a".repeat(41)), UNKNOWN);
    assert_eq!(token(&"a".repeat(40)).len(), 40);
}

#[test]
fn an_id_may_carry_the_placeholder_colons_and_nothing_else() {
    assert_eq!(id("new-worker::1::goinkyo"), "new-worker::1::goinkyo");
    assert_eq!(id("a/b"), UNKNOWN);
    assert_eq!(id(&"a".repeat(65)), UNKNOWN);
}

#[test]
fn a_line_longer_than_the_limit_is_cut_to_it() {
    let mut line = Line::new("x");
    for _ in 0..20 {
        line = line.token("member", &"a".repeat(40));
    }
    assert!(line.render(1_000, 5).len() <= MAX_LINE_BYTES);
}

#[test]
fn a_line_over_the_limit_loses_trailing_fields_and_keeps_its_key_and_by() {
    let key = SessionKey::from_id(&"k".repeat(64));
    let mut line = Line::new("OpenEmbedded")
        .key("key", &key)
        .word("by", "ExitedWorkerDismissed");
    for _ in 0..20 {
        line = line.token("member", &"a".repeat(40));
    }
    let text = line.render(1_000, 5);
    assert!(text.len() <= MAX_LINE_BYTES, "{} bytes", text.len());
    assert!(
        text.starts_with(&format!(
            "1000 panes +5ms OpenEmbedded key={} by=ExitedWorkerDismissed member=",
            "k".repeat(64)
        )),
        "{text}"
    );
}

#[test]
fn goinkyo_line_names_its_fields_in_the_fixed_order() {
    let look = GoinkyoLook {
        brigade_id: 3,
        roster_read: true,
        row: GoinkyoRow::NoSession,
        director_hosted: true,
        guard: GoinkyoGuardFacts {
            guard: Some(SessionKey::from_id("new-worker::3::goinkyo")),
            pane: false,
            opening: true,
        },
        cwd: PathBuf::from("."),
        roster: Vec::new(),
        agent: None,
        director_agent: None,
    };
    assert_eq!(
        goinkyo_line(&look).body(),
        "goinkyo brigade=3 row=no_session director=hosted roster=read guard=placeholder pane=no opening=yes"
    );
    let unread = GoinkyoLook {
        row: GoinkyoRow::Session("sess-9".to_string()),
        roster_read: false,
        guard: GoinkyoGuardFacts {
            guard: None,
            pane: false,
            opening: false,
        },
        director_hosted: false,
        ..look
    };
    assert_eq!(
        goinkyo_line(&unread).body(),
        "goinkyo brigade=3 row=unread director=unknown roster=unreadable guard=none pane=no opening=no"
    );
}

/// The decision the gather made before it was a value: the branches of the
/// old loop body, written out, against which [`decide_goinkyo`] is checked for
/// every combination of its inputs.
fn old_gather_decision(look: &GoinkyoLook) -> Option<GoinkyoObservation> {
    if !look.roster_read {
        return None;
    }
    let row_has_session = matches!(look.row, GoinkyoRow::Session(_));
    let row_present = !matches!(look.row, GoinkyoRow::Absent);
    if !row_present {
        if look.director_hosted || look.guard.guard.is_some() {
            return Some(GoinkyoObservation::NoGoinkyo {
                brigade_id: look.brigade_id,
            });
        }
        return None;
    }
    if row_has_session || !look.director_hosted {
        return None;
    }
    Some(GoinkyoObservation::AwaitingSpawn(GoinkyoSpawnCandidate {
        brigade_id: look.brigade_id,
        cwd: look.cwd.clone(),
        roster: look.roster.clone(),
        agent: look.agent,
        director_agent: look.director_agent,
    }))
}

#[test]
fn decide_goinkyo_matches_the_gather_branches_it_replaces() {
    let rows = [
        GoinkyoRow::Absent,
        GoinkyoRow::NoSession,
        GoinkyoRow::Session("sess-9".to_string()),
    ];
    let mut checked = 0;
    for row in &rows {
        for director_hosted in [false, true] {
            for has_guard in [false, true] {
                for roster_read in [false, true] {
                    let look = GoinkyoLook {
                        brigade_id: 4,
                        roster_read,
                        row: row.clone(),
                        director_hosted,
                        guard: GoinkyoGuardFacts {
                            guard: has_guard.then(|| SessionKey::from_id("new-worker::4::goinkyo")),
                            pane: false,
                            opening: false,
                        },
                        cwd: PathBuf::from("/synthetic/cwd"),
                        roster: vec!["director".to_string(), "goinkyo".to_string()],
                        agent: None,
                        director_agent: None,
                    };
                    assert_eq!(
                        decide_goinkyo(&look),
                        old_gather_decision(&look),
                        "differs for {look:?}"
                    );
                    checked += 1;
                }
            }
        }
    }
    assert_eq!(checked, 24);
}

#[test]
fn changed_only_reports_a_change_and_not_a_repeat() {
    let mut seen: ChangedOnly<i64> = ChangedOnly::default();
    assert!(seen.changed(&1, "a"));
    seen.remember(1, "a");
    assert!(!seen.changed(&1, "a"));
    assert!(seen.changed(&1, "b"));
    assert!(seen.changed(&2, "a"));
}

#[test]
fn a_change_that_was_never_remembered_is_still_a_change() {
    // What the rate limit does to a state line it drops: the next tick must
    // see the same change again, not a repeat of a line nobody wrote.
    let seen: ChangedOnly<i64> = ChangedOnly::default();
    assert!(seen.changed(&1, "a"));
    assert!(seen.changed(&1, "a"));
}

#[test]
fn rate_limit_admits_a_window_then_counts_the_rest() {
    let mut rate = RateLimit::default();
    for _ in 0..RATE_LIMIT_PER_MINUTE {
        assert_eq!(rate.admit(0), Admission::Write { suppressed: 0 });
    }
    for _ in 0..5 {
        assert_eq!(rate.admit(0), Admission::Drop);
    }
    assert_eq!(
        rate.admit(60_000),
        Admission::Write { suppressed: 5 },
        "the first line of the next window reports what was dropped"
    );
    assert_eq!(rate.admit(60_000), Admission::Write { suppressed: 0 });
}

#[test]
fn rate_limit_window_starts_at_its_first_line() {
    let mut rate = RateLimit::default();
    for _ in 0..RATE_LIMIT_PER_MINUTE {
        rate.admit(10_000);
    }
    assert_eq!(rate.admit(69_999), Admission::Drop);
    assert_eq!(rate.admit(70_000), Admission::Write { suppressed: 1 });
}

#[test]
fn suppressed_line_names_the_count() {
    assert_eq!(suppressed_line(12).body(), "suppressed count=12");
}

#[test]
fn an_input_burst_is_written_from_its_minimum_size_and_fits_a_line_whole() {
    let small = InputBurstCounts {
        pastes: 1,
        paste_chars: INPUT_BURST_MIN_PASTED - 1,
        absorbed: INPUT_BURST_MIN_PASTED - 1,
        ..InputBurstCounts::default()
    };
    assert_eq!(input_burst_line(&small), None);
    // Typing short of the key minimum, and a pointer moving over the window
    // however long it goes on.
    let typing = InputBurstCounts {
        events: 100_000,
        absorbed: INPUT_BURST_MIN_KEYS - 1,
        lone_keys: INPUT_BURST_MIN_KEYS - 1,
        other: 100_000 - (INPUT_BURST_MIN_KEYS - 1),
        ..InputBurstCounts::default()
    };
    assert_eq!(input_burst_line(&typing), None);
    let pasted = InputBurstCounts {
        pastes: 2,
        paste_chars: INPUT_BURST_MIN_PASTED,
        absorbed: INPUT_BURST_MIN_PASTED - 1,
        flushing: 1,
        ..InputBurstCounts::default()
    };
    assert!(input_burst_line(&pasted).is_some());
    // A paste split down to single keys: nothing pasted, every key out alone,
    // the keys that flushed a gap counted with the rest.
    let singles = InputBurstCounts {
        absorbed: INPUT_BURST_MIN_KEYS / 2,
        flushing: INPUT_BURST_MIN_KEYS / 2,
        lone_keys: INPUT_BURST_MIN_KEYS,
        ..InputBurstCounts::default()
    };
    assert!(input_burst_line(&singles).is_some());

    // Every field at a large paste's size, so a cut would show.
    let large = InputBurstCounts {
        events: 400_000,
        absorbed: 200_000,
        releases: 200_000,
        out_of_scope: 100_000,
        gaps: 100_000,
        max_gap_ms: 100_000,
        pastes: 100_000,
        paste_chars: 200_000,
        lone_keys: 100_000,
        flushing: 100_000,
        unbound: 100_000,
        other: 100_000,
        iterations: 400_000,
        span_ms: 1_000_000,
        max_wait_ms: 1_000_000,
    };
    let line = input_burst_line(&large).expect("over the minimum");
    assert_eq!(
        line.body(),
        "InputBurst events=400000 absorbed=200000 releases=200000 out_of_scope=100000 \
         gaps=100000 max_gap_ms=100000 pastes=100000 paste_chars=200000 lone_keys=100000 \
         flushing=100000 unbound=100000 other=100000 iterations=400000 span_ms=1000000 \
         max_wait_ms=1000000"
    );
    let rendered = line.render(1_766_000_000_000, 86_400_000);
    assert!(rendered.ends_with("max_wait_ms=1000000"), "{rendered}");
}

#[test]
fn reaped_line_names_its_pane_and_the_pid_it_held() {
    let key = SessionKey::from_id("abc");
    assert_eq!(reaped_line(&key, Some(42)).body(), "Reaped key=abc pid=42");
    assert_eq!(reaped_line(&key, None).body(), "Reaped key=abc pid=none");
}

#[test]
fn open_codex_trust_pane_line_names_its_key_replacement_and_pid() {
    let cmd = Cmd::OpenCodexTrustPane {
        key: SessionKey::from_id("sess-5"),
    };
    let facts = CmdFacts {
        handle_present: true,
        replaced: true,
        pid: Some(77),
    };
    assert_eq!(
        cmd_line(&cmd, "Tick", facts).expect("written").body(),
        "OpenCodexTrustPane key=sess-5 by=Tick replaced=yes pid=77"
    );
}
