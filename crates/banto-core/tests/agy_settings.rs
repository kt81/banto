use banto_core::config::Config;
use banto_core::model::{AgentKind, AgySupport};

#[test]
fn agy_worker_settings_default_and_pass_values_through() {
    let defaults: Config = toml::from_str("").unwrap();
    assert_eq!(defaults.brigade.agy_worker_mode(), Some("auto"));
    assert_eq!(
        defaults.brigade.worker_model_for(AgentKind::Agy),
        Some("gemini-helium-high")
    );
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
    let empty: Config =
        toml::from_str("[brigade.agy]\nworker_mode = \"\"\nworker_model = \"\"\n").unwrap();
    assert_eq!(empty.brigade.agy_worker_mode(), None);
    assert_eq!(empty.brigade.worker_model_for(AgentKind::Agy), None);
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
        let support = AgySupport::worker_only(supported);
        assert_eq!(AgentKind::Agy.can_work_here(support), supported);
        assert_eq!(
            WorkerAgentSetting::Inherit.follow_here(AgentKind::Agy, None, support),
            supported.then_some(AgentKind::Agy)
        );
        assert_eq!(
            WorkerAgentSetting::Inherit.follow_here(
                AgentKind::Agy,
                Some(AgentKind::Codex),
                support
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
                support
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
                support
            ),
            if supported {
                None
            } else {
                Some(MemberRefusal::AgyWorkerUnsupportedHere)
            }
        );
    }
}

/// A machine that runs no agy Worker refuses one, and the core can say so with no
/// `cfg`: the fact is an argument. What it answers is the one sentence, in its words.
#[test]
fn a_machine_that_starts_no_agy_worker_says_where_one_can_be_started() {
    use banto_core::config::{AgyInstall, CodexHookFacts, MemberRefusal, member_refusal_here};
    use banto_core::model::BrigadeRole;
    let enabled: std::collections::BTreeSet<AgentKind> = AgentKind::ALL.into_iter().collect();
    let refusal = member_refusal_here(
        AgentKind::Agy,
        BrigadeRole::Worker,
        &enabled,
        true,
        CodexHookFacts::NOT_CODEX,
        AgyInstall::Ready,
        AgySupport::none(),
    )
    .unwrap();
    assert_eq!(refusal, MemberRefusal::AgyWorkerUnsupportedHere);
    assert_eq!(
        refusal.agy_sentence(),
        Some("agy can be a Brigade's Worker on Windows, macOS and Linux only for now")
    );
    assert_eq!(
        refusal.agy_sentence(),
        Some(AgentKind::AGY_WORKER_UNSUPPORTED_HERE)
    );
}
