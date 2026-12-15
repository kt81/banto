use banto_core::config::Config;
use banto_core::model::AgentKind;

#[test]
fn agy_worker_settings_default_and_pass_values_through() {
    let defaults: Config = toml::from_str("").unwrap();
    assert_eq!(defaults.brigade.agy_worker_mode(), Some("auto"));
    assert_eq!(defaults.brigade.worker_model_for(AgentKind::Agy), None);
    assert_eq!(defaults.brigade.worker_effort_for(AgentKind::Agy), None);
    let parsed: Config = toml::from_str("[brigade.agy]\nworker_model = \"custom-model\"\nworker_effort = \"custom-effort\"\nworker_mode = \"experimental\"\n").unwrap();
    assert_eq!(
        parsed.brigade.worker_model_for(AgentKind::Agy),
        Some("custom-model")
    );
    assert_eq!(
        parsed.brigade.worker_effort_for(AgentKind::Agy),
        Some("custom-effort")
    );
    assert_eq!(parsed.brigade.agy_worker_mode(), Some("experimental"));
    let empty: Config = toml::from_str("[brigade.agy]\nworker_mode = \"\"\n").unwrap();
    assert_eq!(empty.brigade.agy_worker_mode(), None);
}

#[test]
fn agy_word_and_machine_availability_are_separate() {
    use banto_core::config::{
        AgyInstall, CodexHookFacts, MemberRefusal, WorkerAgentSetting, member_refusal_here,
    };
    use banto_core::model::{BrigadeRole, newest_worker_product_here};
    use std::collections::BTreeSet;
    let parsed: Config = toml::from_str(
        "[brigade]\nworker_agent = \"agy\"\n[brigade.worker_profiles.fast]\nagent = \"agy\"\n",
    )
    .unwrap();
    assert_eq!(parsed.brigade.worker_agent, WorkerAgentSetting::Agy);
    assert_eq!(parsed.brigade.worker_profiles["fast"].agent, AgentKind::Agy);
    assert!(AgentKind::Agy.can_be(BrigadeRole::Worker));
    let enabled = BTreeSet::from([AgentKind::Agy]);
    for supported in [false, true] {
        assert_eq!(AgentKind::Agy.can_work_here(supported), supported);
        assert_eq!(
            WorkerAgentSetting::Inherit.follow_here(AgentKind::Agy, None, supported),
            supported.then_some(AgentKind::Agy)
        );
        assert_eq!(
            WorkerAgentSetting::Inherit.follow_here(
                AgentKind::Agy,
                Some(AgentKind::Codex),
                supported
            ),
            Some(if supported {
                AgentKind::Agy
            } else {
                AgentKind::Codex
            })
        );
        assert_eq!(
            newest_worker_product_here(
                [
                    (BrigadeRole::Worker, Some(AgentKind::Codex)),
                    (BrigadeRole::Worker, Some(AgentKind::Agy))
                ],
                supported
            ),
            Some(if supported {
                AgentKind::Agy
            } else {
                AgentKind::Codex
            })
        );
        assert_eq!(
            member_refusal_here(
                AgentKind::Agy,
                BrigadeRole::Worker,
                &enabled,
                true,
                CodexHookFacts::NOT_CODEX,
                AgyInstall::Ready,
                supported
            ),
            if supported {
                None
            } else {
                Some(MemberRefusal::AgyWorkerUnsupportedHere)
            }
        );
    }
}
