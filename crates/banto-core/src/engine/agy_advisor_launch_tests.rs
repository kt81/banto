//! An agy Goinkyo or Planner whose first turn binds no conversation. It is started
//! once: the notice says so after [`FIRST_TURN_NOTICE_AFTER`], and nothing hangs up
//! the pane or creates it again (an agy Worker's launch is the one that is retried,
//! because only its creation is stamped, [`EmporiumState::agy_creations`]).
//! Driven through real `Event`s with the stack fixture.

use std::path::PathBuf;
use std::time::Duration;

use crate::model::{AgySupport, BrigadeRole, GOINKYO_TOKEN, PLANNER_TOKEN};

use super::stack_order_tests::{Arrival, GOINKYO, Scene};
use super::*;

const PLANNER_NEW: (&str, BrigadeRole, Option<&str>) = ("planner", BrigadeRole::Planner, None);

/// The Director's brigade is staged and the advisor's row has no session id; the
/// tick has launched its agy pane.
fn launched(role: BrigadeRole) -> (Scene, SessionKey) {
    let mut scene = Scene::two_brigades(true);
    // The machine runs every role, so the launch guard lets the pane open.
    scene.state.set_agy_support(AgySupport {
        worker: true,
        goinkyo: true,
        planner: true,
    });
    scene.stage_one();
    let roster = |scene: &Scene| {
        scene
            .roster(1)
            .into_iter()
            .map(|(token, ..)| token)
            .collect()
    };
    let cmds = match role {
        BrigadeRole::Goinkyo => {
            scene.join(1, GOINKYO);
            let roster = roster(&scene);
            scene.feed(Event::GoinkyoAwaitingSpawn {
                observation: GoinkyoObservation::AwaitingSpawn(GoinkyoSpawnCandidate {
                    brigade_id: 1,
                    cwd: PathBuf::from("/work/alpha"),
                    roster,
                    agent: Some(AgentKind::Agy),
                    director_agent: Some(AgentKind::Agy),
                }),
            })
        }
        _ => {
            scene.join(1, PLANNER_NEW);
            let roster = roster(&scene);
            scene.feed(Event::PlannerObserved {
                observation: PlannerObservation::AwaitingSpawn(PlannerSpawnCandidate {
                    brigade_id: 1,
                    cwd: PathBuf::from("/work/alpha"),
                    roster,
                    agent: Some(AgentKind::Agy),
                }),
            })
        }
    };
    let token = if role == BrigadeRole::Goinkyo {
        GOINKYO_TOKEN
    } else {
        PLANNER_TOKEN
    };
    scene.settle(cmds, Arrival::InOrder);
    (scene, SessionKey::new_worker(1, token))
}

fn hangs_up(cmds: &[Cmd]) -> bool {
    cmds.iter().any(|cmd| matches!(cmd, Cmd::HangUpPty { .. }))
}

fn opens(cmds: &[Cmd]) -> usize {
    cmds.iter()
        .filter(|cmd| matches!(cmd, Cmd::OpenEmbedded { .. }))
        .count()
}

#[test]
fn an_agy_goinkyo_or_planner_that_binds_nothing_is_told_once_and_neither_hung_up_nor_created_again()
{
    for role in [BrigadeRole::Goinkyo, BrigadeRole::Planner] {
        let (mut scene, key) = launched(role);
        // The pane is watched for its first turn as any member's is, and is not
        // among the launches the core can ask the shell about.
        assert_eq!(
            scene.state.first_turn_watch.get(&key).map(|w| w.agent),
            Some(AgentKind::Agy),
            "{role:?}"
        );
        assert!(!scene.state.agy_creations.contains_key(&key), "{role:?}");

        scene.state.status = None;
        scene.now += Duration::from_secs(5);
        let cmds = scene.tick();
        assert!(
            scene.state.status.is_none() && !hangs_up(&cmds),
            "{role:?}: nothing before the allowance"
        );

        scene.now += FIRST_TURN_NOTICE_AFTER;
        let cmds = scene.tick();
        let said = scene.state.status.clone().unwrap_or_default();
        assert!(
            said.contains("agy bound no conversation 15s after launch")
                && said.contains("type its first line yourself"),
            "{role:?}: {said:?}"
        );
        assert!(!said.contains("closing the pane"), "{role:?}: {said:?}");
        assert!(!hangs_up(&cmds), "{role:?}: {cmds:?}");
        assert_eq!(opens(&cmds), 0, "{role:?}: {cmds:?}");
        assert!(scene.state.agy_restart_hangups.is_empty(), "{role:?}");
        assert!(scene.state.agy_creations.is_empty(), "{role:?}");

        // Said once: later ticks neither say it again nor do anything to the pane.
        for _ in 0..3 {
            scene.state.status = None;
            scene.now += Duration::from_secs(20);
            let cmds = scene.tick();
            assert!(scene.state.status.is_none(), "{role:?}");
            assert!(!hangs_up(&cmds) && opens(&cmds) == 0, "{role:?}: {cmds:?}");
        }
        assert!(
            scene.state.screens.contains_key(&key),
            "{role:?}: the pane stays"
        );
    }
}
