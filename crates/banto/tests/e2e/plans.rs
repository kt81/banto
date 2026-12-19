//! Plan versions in the sandbox's database, written through banto's own store as
//! the Planner, the operator and the Planner again would write them. The first
//! draft is `seed::plan_draft`'s; what follows is here.

use banto_core::model::{BrigadeId, PLANNER_TOKEN};
use banto_core::plan::Approval;
use banto_io::store::{PlanApproval, PlanReleased, PlanWritten, Store};

/// The Plan's number, which the seeded brigade's first Plan has.
pub const PLAN: i64 = 1;

/// The operator's key on version `version`.
pub fn approve(store: &mut Store, brigade: BrigadeId, version: i64) {
    let approved = store
        .approve_plan(brigade, PLAN, version, None, Approval::Key)
        .expect("approve the version");
    assert!(
        matches!(approved, PlanApproval::Approved { .. }),
        "the version was not approved: {approved:?}"
    );
}

/// The Planner writes a new draft, and returns its version.
pub fn draft(store: &mut Store, brigade: BrigadeId, body: &str, summary: &str) -> i64 {
    match store
        .write_plan(brigade, PLANNER_TOKEN, body, summary, None)
        .expect("write the draft")
    {
        PlanWritten::Written { version, .. } => version,
        other => panic!("the draft was not written: {other:?}"),
    }
}

/// The Planner releases its newest draft, which the operator has not approved.
pub fn release(store: &mut Store, brigade: BrigadeId) {
    let released = store
        .release_plan(brigade, PLANNER_TOKEN)
        .expect("release the draft");
    assert!(
        matches!(released, PlanReleased::Released { .. }),
        "the draft was not released: {released:?}"
    );
}
