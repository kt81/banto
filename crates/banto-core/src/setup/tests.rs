use super::*;

const SUPPORT: AgySupport = AgySupport {
    worker: true,
    goinkyo: true,
    planner: true,
};

fn facts(new_file: bool) -> Facts {
    Facts {
        found: AgentKind::ALL.to_vec(),
        crit_found: true,
        new_file,
        agy_listable: true,
        agy_support: SUPPORT,
    }
}

/// The questions shown and the outcome, `answer` giving the line for each.
fn walk(mut setup: Setup, mut answer: impl FnMut(&str) -> &'static str) -> (Vec<String>, Outcome) {
    let mut asked = Vec::new();
    while let Some(question) = setup.question() {
        assert!(question.is_ascii(), "{question}");
        for line in question.lines() {
            assert!(line.len() <= 90, "{line}");
        }
        let line = answer(&question);
        assert!(setup.answer(line), "{line:?} was refused by {question}");
        asked.push(question);
        assert!(asked.len() < 30, "the questions do not end");
    }
    let mut setup_notes = setup.take_notes();
    asked.append(&mut setup_notes);
    (asked, setup.finish())
}

fn count(asked: &[String]) -> usize {
    asked
        .iter()
        .filter(|text| text.ends_with(['[', ']', ' ']))
        .count()
}

fn keys(outcome: &Outcome) -> Vec<String> {
    outcome
        .settings
        .iter()
        .map(|setting| {
            let mut path = setting.table.clone();
            path.push(setting.key);
            path.join(".")
        })
        .collect()
}

fn asks(asked: &[String], part: &str) -> bool {
    asked.iter().any(|text| text.contains(part))
}

#[test]
fn enter_alone_is_asked_five_questions_and_four_without_crit() {
    let (asked, _) = walk(Setup::new(facts(true), Config::default()), |_| "");
    assert_eq!(count(&asked), 5, "{asked:#?}");

    let mut without = facts(true);
    without.crit_found = false;
    let (asked, _) = walk(Setup::new(without, Config::default()), |_| "");
    assert_eq!(count(&asked), 4, "{asked:#?}");

    let mut on = Config::default();
    on.memory.enabled = true;
    let (asked, _) = walk(Setup::new(facts(false), on), |_| "");
    assert_eq!(count(&asked), 5, "{asked:#?}");
}

#[test]
fn a_new_file_holds_the_choices_shown_and_nothing_that_was_not_typed() {
    let (_, outcome) = walk(Setup::new(facts(true), Config::default()), |_| "");
    assert_eq!(
        keys(&outcome),
        ["default_agent", "brigade.worker_agent", "memory.enabled"]
    );
    assert!(!outcome.expected.memory.enabled);
    assert_eq!(outcome.expected.default_agent, Some(AgentKind::ClaudeCode));
}

#[test]
fn enter_throughout_leaves_an_existing_file_as_it_is() {
    let (_, outcome) = walk(Setup::new(facts(false), Config::default()), |_| "");
    assert_eq!(outcome.settings, []);
    assert_eq!(outcome.expected, Config::default());
}

#[test]
fn an_answer_equal_to_what_is_in_force_is_not_written_to_an_existing_file() {
    let (_, outcome) = walk(Setup::new(facts(false), Config::default()), |question| {
        if question.contains("use most") {
            "claude"
        } else if question.contains("Worker be") {
            "inherit"
        } else if question.contains("shared memory?") {
            "n"
        } else {
            ""
        }
    });
    assert_eq!(outcome.settings, []);
}

#[test]
fn an_answer_that_differs_is_written_and_a_number_answers_like_its_word() {
    let (_, outcome) = walk(Setup::new(facts(false), Config::default()), |question| {
        if question.contains("use most") {
            "2"
        } else if question.contains("Worker be") {
            "SELECT"
        } else {
            ""
        }
    });
    assert_eq!(keys(&outcome), ["default_agent", "brigade.worker_agent"]);
    assert_eq!(outcome.expected.default_agent, Some(AgentKind::Codex));
    assert_eq!(
        outcome.expected.brigade.worker_agent,
        WorkerAgentSetting::Select
    );
}

#[test]
fn what_is_not_understood_is_refused_and_the_question_stands() {
    let mut setup = Setup::new(facts(true), Config::default());
    let first = setup.question();
    for line in ["0", "4", "gemini", "y"] {
        assert!(!setup.answer(line), "{line}");
    }
    assert_eq!(setup.question(), first);
}

#[test]
fn the_sync_question_says_its_four_points_and_enter_writes_no_repository() {
    let (asked, outcome) = walk(Setup::new(facts(true), Config::default()), |question| {
        if question.contains("shared memory?") {
            "y"
        } else {
            ""
        }
    });
    let sync = asked.iter().find(|text| text.contains("Git URL")).unwrap();
    for point in [
        "optional",
        "works on this machine without one",
        "share the notes with your other machines, give a private Git repository",
        "Press Enter to skip; you can set it later",
    ] {
        assert!(sync.contains(point), "{point}: {sync}");
    }
    assert!(!keys(&outcome).contains(&"memory.sync_repository".to_string()));
    assert!(outcome.expected.memory.enabled);
    assert!(keys(&outcome).contains(&"memory.enabled".to_string()));
}

#[test]
fn a_repository_is_asked_after_only_on_a_typed_y_and_shown_without_its_password() {
    let mut current = Config::default();
    current.memory.enabled = true;
    current.memory.sync_repository = Some("https://me:hunter2@example.com/notes.git".into());

    let (asked, outcome) = walk(Setup::new(facts(false), current.clone()), |_| "");
    assert!(!asks(&asked, "Git URL"));
    assert!(asks(&asked, "Sync repository: "));
    assert!(!asks(&asked, "hunter2"), "{asked:#?}");
    assert_eq!(outcome.settings, []);

    let (asked, outcome) = walk(Setup::new(facts(false), current.clone()), |question| {
        if question.contains("shared memory?") {
            "y"
        } else {
            ""
        }
    });
    assert!(asks(&asked, "Press Enter to keep it"));
    assert!(!asks(&asked, "hunter2"), "{asked:#?}");
    assert_eq!(outcome.settings, []);

    let (asked, outcome) = walk(Setup::new(facts(false), current), |question| {
        if question.contains("shared memory?") {
            "n"
        } else {
            ""
        }
    });
    assert!(!asks(&asked, "Sync repository"), "{asked:#?}");
    assert_eq!(keys(&outcome), ["memory.enabled"]);
}

#[test]
fn a_selected_worker_is_not_asked_for_a_model_or_effort() {
    let (asked, _) = walk(Setup::new(facts(true), Config::default()), |question| {
        if question.contains("Worker be") {
            "select"
        } else if question.contains("Worker, Goinkyo and Planner") {
            "y"
        } else {
            ""
        }
    });
    assert!(!asks(&asked, "Worker model"), "{asked:#?}");
    assert!(!asks(&asked, "Worker effort"), "{asked:#?}");
    assert!(asks(&asked, "Goinkyo model"), "{asked:#?}");
}

#[test]
fn models_go_to_the_table_of_the_product_named_in_the_question() {
    let (asked, outcome) = walk(Setup::new(facts(true), Config::default()), |question| {
        if question.contains("use most") {
            "codex"
        } else if question.contains("Worker, Goinkyo and Planner") {
            "y"
        } else if question.contains("Goinkyo (adviser) be") {
            "claude"
        } else if question.contains("Model [") || question.contains("Effort [") {
            "typed"
        } else {
            ""
        }
    });
    assert!(
        asks(
            &asked,
            "Worker model (Codex, used when the Director is Codex)"
        ),
        "{asked:#?}"
    );
    assert!(asks(&asked, "Goinkyo model (Claude Code)"), "{asked:#?}");
    let written = keys(&outcome);
    for key in [
        "brigade.codex.worker_model",
        "brigade.codex.worker_effort",
        "brigade.claude.goinkyo_model",
        "brigade.claude.goinkyo_effort",
        "brigade.codex.planner_model",
        "brigade.codex.planner_effort",
        "brigade.goinkyo_consult",
        "brigade.planner",
    ] {
        assert!(written.contains(&key.to_string()), "{key}: {written:?}");
    }
    assert_eq!(
        outcome.expected.brigade.codex.worker_model.as_deref(),
        Some("typed")
    );
}

#[test]
fn agy_is_asked_for_no_goinkyo_or_planner_effort() {
    let (asked, outcome) = walk(Setup::new(facts(true), Config::default()), |question| {
        if question.contains("use most") {
            "agy"
        } else if question.contains("Worker, Goinkyo and Planner") {
            "y"
        } else {
            ""
        }
    });
    assert!(asks(&asked, "Worker effort"), "{asked:#?}");
    assert!(!asks(&asked, "Goinkyo effort"), "{asked:#?}");
    assert!(!asks(&asked, "Planner effort"), "{asked:#?}");
    assert!(outcome.uses_agy);
}

#[test]
fn without_a_director_prompt_neither_consult_nor_planner_is_asked() {
    let mut current = Config::default();
    current.brigade.director_prompt = String::new();
    let (asked, outcome) = walk(Setup::new(facts(true), current), |question| {
        if question.contains("Worker, Goinkyo and Planner") {
            "y"
        } else {
            ""
        }
    });
    assert!(!asks(&asked, "consult the Goinkyo"), "{asked:#?}");
    assert!(!asks(&asked, "open a Planner"), "{asked:#?}");
    assert!(!keys(&outcome).iter().any(|key| key == "brigade.planner"));
}

#[test]
fn a_reviewer_already_set_is_said_and_not_asked_and_no_writes_nothing() {
    let mut current = Config::default();
    current.brigade.plan_reviewer = PlanReviewerSetting::Crit;
    let (asked, outcome) = walk(Setup::new(facts(true), current), |_| "");
    assert!(!asks(&asked, "Review plans with crit?"), "{asked:#?}");
    assert!(
        asks(&asked, "remove the `plan_reviewer` line"),
        "{asked:#?}"
    );
    assert!(
        !keys(&outcome)
            .iter()
            .any(|key| key == "brigade.plan_reviewer")
    );

    let (_, outcome) = walk(Setup::new(facts(true), Config::default()), |question| {
        if question.contains("crit?") { "y" } else { "" }
    });
    assert_eq!(
        outcome.expected.brigade.plan_reviewer,
        PlanReviewerSetting::Crit
    );
}

#[test]
fn one_agent_is_not_asked_about_and_only_a_new_file_names_it() {
    let mut one = facts(true);
    one.found = vec![AgentKind::Codex];
    let (asked, outcome) = walk(Setup::new(one.clone(), Config::default()), |_| "");
    assert!(!asks(&asked, "use most"), "{asked:#?}");
    assert!(
        asks(&asked, "Using Codex, the one agent found."),
        "{asked:#?}"
    );
    assert_eq!(outcome.expected.default_agent, Some(AgentKind::Codex));
}

#[test]
fn an_existing_file_is_given_the_agent_shown_where_the_screen_would_start_on_another() {
    for found in [
        vec![AgentKind::Codex, AgentKind::Agy],
        vec![AgentKind::Codex],
    ] {
        let mut there = facts(false);
        there.found = found;
        let (_, outcome) = walk(Setup::new(there, Config::default()), |_| "");
        assert_eq!(keys(&outcome), ["default_agent"]);
        assert_eq!(outcome.expected.default_agent, Some(AgentKind::Codex));
    }

    let mut there = facts(false);
    there.found = vec![AgentKind::ClaudeCode];
    let (_, outcome) = walk(Setup::new(there, Config::default()), |_| "");
    assert_eq!(outcome.settings, []);
}

#[test]
fn an_agent_turned_off_is_not_what_the_screen_starts_on() {
    let current = Config {
        default_agent: Some(AgentKind::ClaudeCode),
        agents: "codex,agy".to_string(),
        ..Config::default()
    };
    let mut there = facts(false);
    there.found = vec![AgentKind::Codex, AgentKind::Agy];
    let (asked, outcome) = walk(Setup::new(there, current), |_| "");
    assert!(asks(&asked, "Choice [codex]"), "{asked:#?}");
    assert!(!asks(&asked, "1) claude"), "{asked:#?}");
    assert_eq!(outcome.settings, []);
}

#[test]
fn a_configured_agent_that_is_not_found_stays_a_choice() {
    let mut there = facts(false);
    there.found = vec![AgentKind::Codex];
    let mut current = Config {
        default_agent: Some(AgentKind::ClaudeCode),
        ..Config::default()
    };
    current.brigade.worker_agent = WorkerAgentSetting::Agy;
    let (asked, outcome) = walk(Setup::new(there, current), |_| "");
    assert!(asks(&asked, "Choice [claude]"), "{asked:#?}");
    assert!(asks(&asked, "Choice [agy]"), "{asked:#?}");
    assert_eq!(outcome.settings, []);
    assert!(outcome.uses_agy);
}

#[test]
fn agy_is_not_offered_where_this_system_cannot_run_it() {
    let mut there = facts(true);
    there.agy_listable = false;
    there.agy_support = AgySupport {
        worker: false,
        goinkyo: false,
        planner: false,
    };
    let (asked, _) = walk(Setup::new(there, Config::default()), |question| {
        if question.contains("Worker, Goinkyo and Planner") {
            "y"
        } else {
            ""
        }
    });
    assert!(!asks(&asked, "agy"), "{asked:#?}");
}

#[test]
fn an_answer_with_control_characters_is_refused_free_text_included() {
    let mut setup = Setup::new(facts(true), Config::default());
    let first = setup.question();
    assert!(!setup.answer("\u{1b}[D"));
    assert!(!setup.answer("2\u{7f}"));
    assert_eq!(setup.question(), first);

    let mut setup = Setup::new(facts(true), Config::default());
    while let Some(question) = setup.question() {
        if question.contains("Model [") {
            assert!(!setup.answer("opus\u{1b}[D"), "{question}");
            return;
        }
        let line = if question.contains("Worker, Goinkyo and Planner") {
            "y"
        } else {
            ""
        };
        assert!(setup.answer(line));
    }
    panic!("no model question was asked");
}

#[test]
fn a_turned_off_agent_is_no_choice_and_enter_keeps_a_role_that_names_it() {
    let mut current = Config {
        agents: "codex".to_string(),
        default_agent: Some(AgentKind::ClaudeCode),
        ..Config::default()
    };
    current.brigade.worker_agent = WorkerAgentSetting::Claude;
    current.brigade.goinkyo_agent = GoinkyoAgentSetting::Claude;
    let mut there = facts(false);
    there.found = vec![AgentKind::Codex];
    let (asked, outcome) = walk(Setup::new(there, current), |question| {
        if question.contains("Worker, Goinkyo and Planner") {
            "y"
        } else {
            ""
        }
    });
    assert!(!asks(&asked, "use most"), "{asked:#?}");
    assert!(asks(&asked, "Using Codex"), "{asked:#?}");
    assert!(!asks(&asked, "always Claude Code"), "{asked:#?}");
    assert!(asks(&asked, "claude is turned off"), "{asked:#?}");
    assert!(asks(&asked, "Choice [claude]"), "{asked:#?}");
    assert_eq!(outcome.settings, []);
}
