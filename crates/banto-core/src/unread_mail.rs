//! When a member has mail that nothing is going to make it read, under an
//! automatic relay: its tile says `unread mail`, and `brigade_status` and
//! `send_to_peer` say so too.
//!
//! Defined as what is left once every way the mail still arrives is taken out,
//! not as a list of the ways it can be lost: a waiter that died, a wake not
//! taken, the attempts used up and a member the relay never gets to all end
//! here.

use std::time::Duration;

/// How long a member may stand unread, not busy and with nothing out for it
/// before that alone says nothing is coming. Above the longest wait the relay
/// puts between two wakes (its 60 s cooldown and the idle ticks before one).
pub const UNSERVED_STRETCH: Duration = Duration::from_secs(90);

/// How young a pane's process is not judged. A resumed session's waiter is armed
/// by a `SessionStart` hook, so a wake issued before it has run reads as not
/// taken until it does.
/// How long mail must have gone unserved before used-up attempts say it: on the
/// tick the last wake is received the member has not yet read as busy.
pub const SPENT_STRETCH: Duration = Duration::from_secs(10);

pub const ARMING_GRACE: Duration = Duration::from_secs(30);

/// What one tick knows of a hosted brigade member's mail and wake.
#[derive(Debug, Clone, Copy)]
pub struct MailFacts {
    pub relay_auto: bool,
    /// The brigade is being closed: its panes are ending on purpose.
    pub closing: bool,
    pub has_unseen: bool,
    /// Read as not idle: working, or waiting on a dialog or a prompt. A member
    /// that cannot be read is not busy.
    pub busy: bool,
    /// A wake is out and not yet judged.
    pub wake_out: bool,
    pub wake_held: bool,
    pub attempts_used_up: bool,
    /// The first prompt banto gave is still expected to start a turn, and has
    /// its own notice if it does not.
    pub first_turn_owed: bool,
    /// An agy member with no hold open for it: its tile's `no turn` says that
    /// nothing from outside starts it.
    pub agy_not_waiting: bool,
    pub process_age: Option<Duration>,
    /// How long [`is_unserved`] has held without a break.
    pub unserved_for: Duration,
}

/// Mail waits for a member that is free to read it, and nothing is out for it.
pub fn is_unserved(facts: &MailFacts) -> bool {
    facts.relay_auto
        && !facts.closing
        && facts.has_unseen
        && !facts.busy
        && !facts.wake_out
        && !facts.first_turn_owed
        && !facts.agy_not_waiting
}

/// [`is_unserved`], and nothing is going to change that by itself.
pub fn is_undeliverable(facts: &MailFacts) -> bool {
    is_unserved(facts)
        && facts.process_age.is_none_or(|age| age >= ARMING_GRACE)
        && (facts.wake_held
            || facts.attempts_used_up && facts.unserved_for >= SPENT_STRETCH
            || facts.unserved_for >= UNSERVED_STRETCH)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A held wake, old enough: the plain case the others change one thing of.
    fn held() -> MailFacts {
        MailFacts {
            relay_auto: true,
            closing: false,
            has_unseen: true,
            busy: false,
            wake_out: false,
            wake_held: true,
            attempts_used_up: false,
            first_turn_owed: false,
            agy_not_waiting: false,
            process_age: Some(ARMING_GRACE),
            unserved_for: Duration::ZERO,
        }
    }

    #[test]
    fn a_held_wake_or_used_up_attempts_or_a_long_stretch_each_say_it() {
        assert!(is_undeliverable(&held()));
        let nothing_issued = MailFacts {
            wake_held: false,
            ..held()
        };
        assert!(!is_undeliverable(&nothing_issued));
        let spent = MailFacts {
            attempts_used_up: true,
            unserved_for: SPENT_STRETCH,
            ..nothing_issued
        };
        assert!(is_undeliverable(&spent));
        assert!(!is_undeliverable(&MailFacts {
            unserved_for: SPENT_STRETCH - Duration::from_millis(1),
            ..spent
        }));
        assert!(!is_undeliverable(&MailFacts {
            unserved_for: UNSERVED_STRETCH - Duration::from_millis(1),
            ..nothing_issued
        }));
        assert!(is_undeliverable(&MailFacts {
            unserved_for: UNSERVED_STRETCH,
            ..nothing_issued
        }));
    }

    #[test]
    fn anything_that_still_delivers_or_is_said_elsewhere_keeps_it_quiet() {
        type Change = fn(&mut MailFacts);
        let changes: [(&str, Change); 7] = [
            ("manual relay", |f| f.relay_auto = false),
            ("closing", |f| f.closing = true),
            ("read", |f| f.has_unseen = false),
            ("busy", |f| f.busy = true),
            ("a wake out", |f| f.wake_out = true),
            ("first turn owed", |f| f.first_turn_owed = true),
            ("agy with no hold", |f| f.agy_not_waiting = true),
        ];
        for (what, change) in changes {
            let mut facts = held();
            change(&mut facts);
            assert!(!is_unserved(&facts), "{what}");
            assert!(!is_undeliverable(&facts), "{what}");
        }
    }

    #[test]
    fn a_young_pane_is_not_judged_and_one_with_no_recorded_start_is() {
        let young = MailFacts {
            process_age: Some(ARMING_GRACE - Duration::from_millis(1)),
            ..held()
        };
        assert!(!is_undeliverable(&young));
        assert!(is_undeliverable(&MailFacts {
            process_age: None,
            ..held()
        }));
    }
}
