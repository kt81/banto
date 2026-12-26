use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;

use super::*;

type Poll = Result<Option<bool>, StoreError>;

/// Any variant does: the wait does not look at which.
fn busy() -> StoreError {
    StoreError::UnsupportedSchemaVersion(99)
}

struct Script {
    arms: RefCell<VecDeque<Result<Option<i64>, StoreError>>>,
    polls: RefCell<VecDeque<Poll>>,
    present: bool,
    /// Set by each poll, for a [`Clock`] that is signalled during one.
    polled: Rc<Cell<bool>>,
    given_back: RefCell<Vec<i64>>,
}

impl Script {
    fn polling(polls: impl IntoIterator<Item = Poll>) -> Self {
        Self {
            arms: RefCell::new(VecDeque::from([Ok(Some(4))])),
            polls: RefCell::new(polls.into_iter().collect()),
            present: true,
            polled: Rc::default(),
            given_back: RefCell::default(),
        }
    }
}

impl WakeStore for Script {
    fn arm(&self) -> Result<Option<i64>, StoreError> {
        self.arms.borrow_mut().pop_front().unwrap()
    }

    fn poll(&self, _generation: i64) -> Poll {
        self.polled.set(true);
        self.polls
            .borrow_mut()
            .pop_front()
            .expect("the wait polled more than the script")
    }

    fn has_member(&self) -> Result<bool, StoreError> {
        Ok(self.present)
    }

    fn give_back(&self, generation: i64) -> Result<(), StoreError> {
        self.given_back.borrow_mut().push(generation);
        Ok(())
    }
}

#[derive(Default)]
struct Clock {
    pauses: Cell<u32>,
    signal_after: Option<u32>,
    signal_during_poll: Option<Rc<Cell<bool>>>,
}

impl Around for Clock {
    fn pause(&self) {
        self.pauses.set(self.pauses.get() + 1);
        assert!(self.pauses.get() < 1000, "the wait never ended");
    }

    fn signalled(&self) -> bool {
        self.signal_after.is_some_and(|n| self.pauses.get() >= n)
            || self.signal_during_poll.as_ref().is_some_and(|p| p.get())
    }
}

/// The exit code and the lines' kinds with what follows the waiter's identity.
fn run_script(script: &Script, clock: &Clock) -> (i32, Vec<String>) {
    let dir = tempfile::tempdir().unwrap();
    let record = Record {
        logs: Some(dir.path().to_path_buf()),
        brigade_id: 3,
        token: "worker-1".to_string(),
    };
    let code = wait_on(script, &record, clock, HookInput::default);
    let text = std::fs::read_to_string(dir.path().join(log_file::FILE_NAME)).unwrap_or_default();
    let lines = text
        .lines()
        .map(|line| {
            let words: Vec<&str> = line.split(' ').collect();
            let rest = words[3..]
                .iter()
                .filter(|w| {
                    !["brigade=", "member=", "pid=", "generation="]
                        .iter()
                        .any(|p| w.starts_with(p))
                })
                .copied();
            std::iter::once(words[2])
                .chain(rest)
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect();
    (code, lines)
}

#[test]
fn a_failed_poll_is_tried_again_at_a_slower_pace_and_recorded_once() {
    let script = Script::polling([Err(busy()), Err(busy()), Ok(Some(true))]);
    let clock = Clock::default();
    let (code, lines) = run_script(&script, &clock);
    assert_eq!(code, 2);
    assert_eq!(clock.pauses.get(), 2 * PAUSES_AFTER_AN_ERROR);
    let error = busy().to_string();
    assert_eq!(
        lines,
        [
            "armed".to_string(),
            format!("poll_error error={error}"),
            "delivered failed_polls=2".to_string(),
        ]
    );
}

#[test]
fn each_way_a_wait_ends_is_recorded() {
    let superseded = Script::polling([Ok(Some(false)), Ok(None)]);
    assert_eq!(
        run_script(&superseded, &Clock::default()),
        (0, vec!["armed".into(), "superseded".into()])
    );

    let gone = Script {
        present: false,
        ..Script::polling([Ok(None)])
    };
    assert_eq!(
        run_script(&gone, &Clock::default()),
        (0, vec!["armed".into(), "member_gone".into()])
    );

    let signalled = Script::polling([Ok(Some(false))]);
    let clock = Clock {
        signal_after: Some(1),
        ..Clock::default()
    };
    assert_eq!(
        run_script(&signalled, &clock),
        (0, vec!["armed".into(), "signalled".into()])
    );
}

#[test]
fn a_member_that_is_not_there_to_arm_is_recorded_as_gone() {
    let script = Script {
        arms: RefCell::new(VecDeque::from([Ok(None)])),
        ..Script::polling([])
    };
    assert_eq!(
        run_script(&script, &Clock::default()),
        (0, vec!["member_gone".into()])
    );
}

#[test]
fn arming_is_tried_a_few_times_and_then_gives_up_with_exit_one() {
    let recovers = Script {
        arms: RefCell::new(VecDeque::from([Err(busy()), Ok(Some(4))])),
        ..Script::polling([Ok(Some(true))])
    };
    assert_eq!(run_script(&recovers, &Clock::default()).0, 2);

    let never = Script {
        arms: RefCell::new((0..ARM_ATTEMPTS).map(|_| Err(busy())).collect()),
        ..Script::polling([])
    };
    let (code, lines) = run_script(&never, &Clock::default());
    assert_eq!(code, 1);
    assert_eq!(lines, [format!("gave_up error={}", busy())]);
}

#[test]
fn a_waiter_signalled_while_it_took_a_wake_gives_it_back() {
    let script = Script::polling([Ok(Some(true))]);
    let clock = Clock {
        signal_during_poll: Some(script.polled.clone()),
        ..Clock::default()
    };
    assert_eq!(
        run_script(&script, &clock),
        (0, vec!["armed".into(), "signalled".into()])
    );
    assert_eq!(*script.given_back.borrow(), [4]);
}

#[test]
fn opening_is_tried_as_often_as_arming_but_not_for_another_schema() {
    let tries = |error: fn() -> StoreError| {
        let mut tries = 0;
        let result: Result<(), StoreError> = with_retries(&Clock::default(), || {
            tries += 1;
            Err(error())
        });
        assert!(result.is_err());
        tries
    };
    assert_eq!(tries(busy), ARM_ATTEMPTS);
    assert_eq!(tries(|| StoreError::SchemaMismatch { found: 1 }), 1);
}

#[test]
fn the_hook_arguments_are_read_past_unknown_words() {
    let args = parse(
        [
            "--new-thing",
            "--db-path",
            "/x/db",
            "--log-dir",
            "/x/logs",
            "--brigade",
            "3",
            "--member",
            "director",
        ]
        .into_iter()
        .map(OsString::from),
    );
    assert_eq!(
        args,
        Args {
            db_path: Some("/x/db".into()),
            log_dir: Some("/x/logs".into()),
            brigade: Some(3),
            member: Some("director".into()),
        }
    );
}

#[test]
fn waiter_panic_exits_zero_without_the_instruction() {
    const CHILD: &str = "BANTO_WAKE_PANIC_TEST_CHILD";
    if std::env::var_os(CHILD).is_some() {
        if let Some(code) = guarded(|| panic!("synthetic waiter failure")) {
            std::process::exit(code.max(2));
        }
        return;
    }
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "wake::tests::waiter_panic_exits_zero_without_the_instruction",
        ])
        .env(CHILD, "1")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(0));
    assert!(
        !String::from_utf8_lossy(&output.stderr).contains(banto_core::engine::RELAY_NUDGE_LINE)
    );
}
