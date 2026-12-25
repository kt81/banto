//! The questions of `banto setup` and what their answers change, with no I/O:
//! [`Setup::question`] gives the next text to print, [`Setup::answer`] takes the
//! line typed back, and [`Setup::finish`] gives the keys to write with the
//! `Config` the file has to load as afterwards. The behaviour is
//! `docs/requirements/setup.md`.
//!
//! All text is ASCII.

use std::collections::VecDeque;

use crate::app::new_session_agents;
use crate::config::{
    Config, GoinkyoAgentSetting, GoinkyoConsult, PlanReviewerSetting, PlannerAgentSetting,
    PlannerSetting, WorkerAgentSetting, resolve_agents, resolve_goinkyo_agent,
    resolve_planner_agent,
};
use crate::memory::sync::namespace::display_url;
use crate::model::{AgentKind, AgySupport, BrigadeRole};

/// One key to write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Setting {
    /// The table's path, empty for a top-level key: `["brigade", "claude"]`.
    pub table: Vec<&'static str>,
    pub key: &'static str,
    pub value: SettingValue,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettingValue {
    Text(String),
    Flag(bool),
}

/// What a piece of a question is, for whoever shows it to tell them apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// Punctuation, spacing and the lines under a question.
    Plain,
    Note,
    Question,
    /// A choice's number.
    Number,
    /// A choice's word, where it is not an agent.
    Word,
    /// An agent, by its word or its name.
    Agent(AgentKind),
    /// What a choice means.
    About,
    /// What the typed line is, ahead of the brackets.
    Label,
    /// The brackets: what Enter does.
    Default,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Span {
    pub role: Role,
    pub text: String,
}

fn span(role: Role, text: impl Into<String>) -> Span {
    Span {
        role,
        text: text.into(),
    }
}

/// A value out of the config file as it may be printed: a control character in
/// it would act on the terminal.
fn shown(value: &str) -> String {
    value.replace(char::is_control, "?")
}

/// What the shell found out before the first question.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Facts {
    /// The agents that `agents` leaves on and whose program is there.
    pub found: Vec<AgentKind>,
    pub crit_found: bool,
    /// There is no config file: every choice answered is written, the built-in
    /// ones included.
    pub new_file: bool,
    /// Whether the new-session screen can offer agy on this machine.
    pub agy_listable: bool,
    pub agy_support: AgySupport,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    Main,
    Worker,
    Customise,
    WorkerModel,
    WorkerEffort,
    GoinkyoAgent,
    GoinkyoModel,
    GoinkyoEffort,
    Consult,
    PlannerAgent,
    PlannerModel,
    PlannerEffort,
    PlannerMode,
    Memory,
    Sync,
    Crit,
    Done,
}

impl Step {
    fn next(self) -> Self {
        match self {
            Self::Main => Self::Worker,
            Self::Worker => Self::Customise,
            Self::Customise => Self::WorkerModel,
            Self::WorkerModel => Self::WorkerEffort,
            Self::WorkerEffort => Self::GoinkyoAgent,
            Self::GoinkyoAgent => Self::GoinkyoModel,
            Self::GoinkyoModel => Self::GoinkyoEffort,
            Self::GoinkyoEffort => Self::Consult,
            Self::Consult => Self::PlannerAgent,
            Self::PlannerAgent => Self::PlannerModel,
            Self::PlannerModel => Self::PlannerEffort,
            Self::PlannerEffort => Self::PlannerMode,
            Self::PlannerMode => Self::Memory,
            Self::Memory => Self::Sync,
            Self::Sync => Self::Crit,
            Self::Crit | Self::Done => Self::Done,
        }
    }
}

/// One choice of a numbered question: the word that answers it, and a line about
/// it.
type Choice = (&'static str, String);

enum Ask {
    /// A number or one of the words. `default` is what `[ ]` shows.
    Choose {
        intro: Vec<String>,
        /// A last line of the intro that warns.
        warning: Option<String>,
        choices: Vec<Choice>,
        default: String,
    },
    /// `y` or `n`.
    Confirm { intro: Vec<String>, default: bool },
    /// Anything; nothing is checked.
    Text {
        intro: Vec<String>,
        label: &'static str,
        default: String,
    },
}

/// What `Setup` came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    pub settings: Vec<Setting>,
    /// The config the file has to load as once `settings` are written.
    pub expected: Config,
    /// The answers, or what they leave as it was, put agy in some role.
    pub uses_agy: bool,
}

pub struct Setup {
    facts: Facts,
    current: Config,
    expected: Config,
    settings: Vec<Setting>,
    step: Step,
    /// The agent taken to be the Director's.
    main: AgentKind,
    /// The Worker setting as answered, or as it stands.
    worker: WorkerAgentSetting,
    customise: bool,
    memory_asked_for: bool,
    /// Lines to print ahead of the next question, or at the end.
    notes: VecDeque<String>,
}

fn word(agent: AgentKind) -> &'static str {
    agent.as_token()
}

fn name(agent: AgentKind) -> &'static str {
    match agent {
        AgentKind::ClaudeCode => "Claude Code",
        AgentKind::Codex => "Codex",
        AgentKind::Agy => "agy",
    }
}

fn worker_word(setting: WorkerAgentSetting) -> &'static str {
    match setting {
        WorkerAgentSetting::Inherit => "inherit",
        WorkerAgentSetting::Select => "select",
        WorkerAgentSetting::Claude => "claude",
        WorkerAgentSetting::Codex => "codex",
        WorkerAgentSetting::Agy => "agy",
    }
}

fn goinkyo_word(setting: GoinkyoAgentSetting) -> &'static str {
    match setting {
        GoinkyoAgentSetting::Inherit => "inherit",
        GoinkyoAgentSetting::Claude => "claude",
        GoinkyoAgentSetting::Codex => "codex",
        GoinkyoAgentSetting::Agy => "agy",
    }
}

fn planner_agent_word(setting: PlannerAgentSetting) -> &'static str {
    match setting {
        PlannerAgentSetting::Inherit => "inherit",
        PlannerAgentSetting::Claude => "claude",
        PlannerAgentSetting::Codex => "codex",
        PlannerAgentSetting::Agy => "agy",
    }
}

fn consult_word(level: Option<GoinkyoConsult>) -> &'static str {
    match level {
        Some(GoinkyoConsult::Off) => "off",
        Some(GoinkyoConsult::Disputes) => "disputes",
        Some(GoinkyoConsult::Design) => "design",
        Some(GoinkyoConsult::Decisions) => "decisions",
        None => "none",
    }
}

fn planner_word(setting: PlannerSetting) -> &'static str {
    match setting {
        PlannerSetting::Auto => "auto",
        PlannerSetting::Off => "off",
    }
}

/// Whether the file already says something a customising question asks about.
fn is_customised(config: &Config) -> bool {
    let now = &config.brigade;
    let built_in = Config::default().brigade;
    now.claude.worker_model.is_some()
        || now.claude.worker_effort.is_some()
        || now.claude.goinkyo_model.is_some()
        || now.claude.goinkyo_effort.is_some()
        || now.claude.planner_model.is_some()
        || now.claude.planner_effort.is_some()
        || now.codex.worker_model.is_some()
        || now.codex.worker_effort.is_some()
        || now.codex.goinkyo_model.is_some()
        || now.codex.goinkyo_effort.is_some()
        || now.codex.planner_model.is_some()
        || now.codex.planner_effort.is_some()
        || now.agy.worker_model != built_in.agy.worker_model
        || now.agy.worker_effort != built_in.agy.worker_effort
        || now.agy.goinkyo_model != built_in.agy.goinkyo_model
        || now.agy.planner_model != built_in.agy.planner_model
        || now.worker_model != built_in.worker_model
        || now.worker_effort != built_in.worker_effort
        || now.worker_model_codex != built_in.worker_model_codex
        || now.worker_effort_codex != built_in.worker_effort_codex
        || now.goinkyo_model != built_in.goinkyo_model
        || now.goinkyo_effort != built_in.goinkyo_effort
        || now.goinkyo_agent != built_in.goinkyo_agent
        || now.planner_agent != built_in.planner_agent
        || now.goinkyo_consult != built_in.goinkyo_consult
        || now.planner != built_in.planner
}

/// The agents the first question offers: of those the new-session screen can
/// offer, the ones found and the one configured, found or not. Empty means there
/// is nothing to set up.
pub fn main_agents(facts: &Facts, config: &Config) -> Vec<AgentKind> {
    let enabled = resolve_agents(&config.agents).enabled;
    AgentKind::ALL
        .into_iter()
        .filter(|agent| {
            enabled.contains(agent)
                && (*agent != AgentKind::Agy || facts.agy_listable)
                && (config.default_agent == Some(*agent) || facts.found.contains(agent))
        })
        .collect()
}

impl Setup {
    /// `current` is the file as banto loads it now, or the defaults without one.
    /// [`main_agents`] must not be empty.
    pub fn new(facts: Facts, current: Config) -> Self {
        let offered = main_agents(&facts, &current);
        let main = current
            .default_agent
            .filter(|agent| offered.contains(agent))
            .or_else(|| offered.first().copied())
            .unwrap_or(AgentKind::ClaudeCode);
        Self {
            expected: current.clone(),
            worker: current.brigade.worker_agent,
            facts,
            current,
            settings: Vec::new(),
            step: Step::Main,
            main,
            customise: false,
            memory_asked_for: false,
            notes: VecDeque::new(),
        }
    }

    /// The text of the next question, its prompt last with no newline after it,
    /// or `None` once there is nothing left to ask. Asking again without an
    /// answer gives the same question, without the lines that went ahead of it.
    pub fn question(&mut self) -> Option<String> {
        self.question_spans()
            .map(|spans| spans.into_iter().map(|span| span.text).collect())
    }

    /// [`question`](Self::question) in labelled pieces, which join to that text.
    pub fn question_spans(&mut self) -> Option<Vec<Span>> {
        loop {
            if self.step == Step::Done {
                return None;
            }
            match self.ask() {
                Some(ask) => {
                    let mut spans = Vec::new();
                    for note in self.notes.drain(..) {
                        spans.push(span(Role::Plain, "\n"));
                        spans.push(span(Role::Note, note));
                        spans.push(span(Role::Plain, "\n"));
                    }
                    spans.push(span(Role::Plain, "\n"));
                    spans.extend(render(&ask));
                    return Some(spans);
                }
                None => {
                    self.skipped();
                    self.step = self.step.next();
                }
            }
        }
    }

    /// Lines that belong to no question still ahead. Call after the last one.
    pub fn take_notes(&mut self) -> Vec<String> {
        self.notes.drain(..).collect()
    }

    /// Takes the line typed back. `false`: it was not understood, and the same
    /// question stands.
    pub fn answer(&mut self, line: &str) -> bool {
        let Some(ask) = self.ask() else {
            return false;
        };
        let typed = line.trim();
        // No part of an answer, and a path goes into the config file as typed. The
        // Windows console's line editing can leave one in a line.
        if typed.chars().any(char::is_control) {
            return false;
        }
        match ask {
            Ask::Choose { choices, .. } => {
                if typed.is_empty() {
                    self.kept();
                } else {
                    let picked = typed
                        .parse::<usize>()
                        .ok()
                        .and_then(|number| number.checked_sub(1))
                        .and_then(|index| choices.get(index))
                        .or_else(|| {
                            choices
                                .iter()
                                .find(|(word, _)| word.eq_ignore_ascii_case(typed))
                        });
                    let Some((word, _)) = picked else {
                        return false;
                    };
                    self.chose(word);
                }
            }
            Ask::Confirm { default, .. } => {
                let yes = match typed.to_ascii_lowercase().as_str() {
                    "" => None,
                    "y" | "yes" => Some(true),
                    "n" | "no" => Some(false),
                    _ => return false,
                };
                self.confirmed(yes, default);
            }
            Ask::Text { .. } => {
                if !typed.is_empty() {
                    self.typed(typed);
                }
            }
        }
        self.step = self.step.next();
        true
    }

    pub fn finish(self) -> Outcome {
        let brigade = &self.expected.brigade;
        let uses_agy = self.main == AgentKind::Agy
            || brigade.worker_agent == WorkerAgentSetting::Agy
            || brigade.goinkyo_agent == GoinkyoAgentSetting::Agy
            || brigade.planner_agent == PlannerAgentSetting::Agy;
        Outcome {
            uses_agy,
            settings: self.settings,
            expected: self.expected,
        }
    }

    /// The agent the new-session screen starts on with the file as it is.
    fn preselected(&self) -> AgentKind {
        let offered = new_session_agents(
            &resolve_agents(&self.current.agents).enabled,
            self.facts.agy_listable,
        );
        self.current
            .default_agent
            .filter(|agent| offered.contains(agent))
            .unwrap_or(offered[0])
    }

    /// Takes `agent` as the Director's. `default_agent` is written to a new file,
    /// and to an existing one where the screen would start on another: the value
    /// shown is not always the one in force.
    fn take_main(&mut self, agent: AgentKind) {
        let in_force = Some(agent) == self.current.default_agent || agent == self.preselected();
        if self.facts.new_file || !in_force {
            self.expected.default_agent = Some(agent);
            self.record_text(&[], "default_agent", word(agent));
        }
        self.main = agent;
    }

    fn record(&mut self, table: &[&'static str], key: &'static str, value: SettingValue) {
        self.settings.push(Setting {
            table: table.to_vec(),
            key,
            value,
        });
    }

    fn record_text(&mut self, table: &[&'static str], key: &'static str, value: &str) {
        self.record(table, key, SettingValue::Text(value.to_string()));
    }

    /// The products a role question offers after its own words. One that `agents`
    /// turns off is left out even when configured: banto refuses to start it.
    fn role_agents(&self, role: BrigadeRole, configured: &str) -> Vec<Choice> {
        let enabled = resolve_agents(&self.current.agents).enabled;
        AgentKind::ALL
            .into_iter()
            .filter(|agent| {
                enabled.contains(agent)
                    && (word(*agent) == configured
                        || (self.facts.found.contains(agent)
                            && agent.can_run_here(role, self.facts.agy_support)))
            })
            .map(|agent| (word(agent), format!("always {}", name(agent))))
            .collect()
    }

    fn worker_product(&self) -> Option<AgentKind> {
        if self.worker == WorkerAgentSetting::Select {
            return None;
        }
        self.worker
            .follow_here(self.main, None, self.facts.agy_support)
    }

    fn goinkyo_product(&self) -> AgentKind {
        resolve_goinkyo_agent(
            self.expected.brigade.goinkyo_agent,
            self.main,
            self.facts.agy_support,
        )
    }

    fn planner_product(&self) -> AgentKind {
        resolve_planner_agent(
            self.expected.brigade.planner_agent,
            Some(self.main),
            self.facts.agy_support,
        )
    }

    /// A line saying why the value in brackets is not among the choices.
    fn turned_off(&self, configured: &str) -> Option<String> {
        let agent = AgentKind::from_token(configured)?;
        (!resolve_agents(&self.current.agents)
            .enabled
            .contains(&agent))
        .then(|| format!("{configured} is turned off by `agents` in config.toml; Enter keeps it."))
    }

    /// The product named for a model or effort question, with the Director it
    /// depends on where the role follows the Director.
    fn about(&self, product: AgentKind, inherits: bool) -> String {
        if inherits {
            format!(
                "{}, used when the Director is {}",
                name(product),
                name(self.main)
            )
        } else {
            name(product).to_string()
        }
    }

    fn model_question(&self, role: &str, about: String, now: Option<&str>) -> Ask {
        Ask::Text {
            intro: vec![
                format!("{role} model ({about})."),
                "Passed to the agent as typed; Enter keeps it.".to_string(),
            ],
            label: "Model",
            default: shown(now.unwrap_or("the agent's own")),
        }
    }

    fn effort_question(&self, role: &str, about: String, now: Option<&str>) -> Ask {
        Ask::Text {
            intro: vec![
                format!("{role} effort ({about})."),
                "Passed to the agent as typed; Enter keeps it.".to_string(),
            ],
            label: "Effort",
            default: shown(now.unwrap_or("the agent's own")),
        }
    }

    /// The question of the step, or `None` where it is not asked.
    fn ask(&self) -> Option<Ask> {
        let brigade = &self.expected.brigade;
        let director_briefed = self
            .current
            .brigade
            .prompt_for(BrigadeRole::Director)
            .is_some();
        match self.step {
            Step::Main => {
                let agents = main_agents(&self.facts, &self.current);
                (agents.len() > 1).then(|| Ask::Choose {
                    warning: None,
                    intro: vec![
                        "Which agent do you use most?".to_string(),
                        "A new session (the `n` key) starts on it.".to_string(),
                    ],
                    choices: agents
                        .into_iter()
                        .map(|agent| (word(agent), name(agent).to_string()))
                        .collect(),
                    default: word(self.main).to_string(),
                })
            }
            Step::Worker => {
                let now = worker_word(self.current.brigade.worker_agent);
                let mut choices = vec![
                    ("inherit", "the same agent as the Director".to_string()),
                    ("select", "ask each time Workers are added".to_string()),
                ];
                choices.extend(self.role_agents(BrigadeRole::Worker, now));
                let intro = vec![
                    "Which agent should a Worker be?".to_string(),
                    "A Director is the session you talk to; Workers do tasks for it.".to_string(),
                ];
                Some(Ask::Choose {
                    intro,
                    warning: self.turned_off(now),
                    choices,
                    default: now.to_string(),
                })
            }
            Step::Customise => Some(Ask::Confirm {
                intro: vec![
                    if is_customised(&self.current) {
                        "Change the settings of the Worker, Goinkyo and Planner?"
                    } else {
                        "Customize the Worker, Goinkyo and Planner?"
                    }
                    .to_string(),
                    "A Goinkyo advises the Director. A Planner writes the plan with you."
                        .to_string(),
                ],
                default: false,
            }),
            Step::WorkerModel | Step::WorkerEffort => {
                let product = self.worker_product().filter(|_| self.customise)?;
                let about = self.about(product, self.worker == WorkerAgentSetting::Inherit);
                Some(if self.step == Step::WorkerModel {
                    self.model_question("Worker", about, brigade.worker_model_for(product))
                } else {
                    self.effort_question("Worker", about, brigade.worker_effort_for(product))
                })
            }
            Step::GoinkyoAgent | Step::PlannerAgent => {
                if !self.customise {
                    return None;
                }
                let (role, now, title) = if self.step == Step::GoinkyoAgent {
                    (
                        BrigadeRole::Goinkyo,
                        goinkyo_word(brigade.goinkyo_agent),
                        "Which agent should the Goinkyo (adviser) be?",
                    )
                } else {
                    (
                        BrigadeRole::Planner,
                        planner_agent_word(brigade.planner_agent),
                        "Which agent should the Planner be?",
                    )
                };
                let mut choices = vec![("inherit", "the same agent as the Director".to_string())];
                choices.extend(self.role_agents(role, now));
                Some(Ask::Choose {
                    intro: vec![title.to_string()],
                    warning: self.turned_off(now),
                    choices,
                    default: now.to_string(),
                })
            }
            Step::GoinkyoModel | Step::GoinkyoEffort => {
                if !self.customise {
                    return None;
                }
                let product = self.goinkyo_product();
                let about = self.about(
                    product,
                    brigade.goinkyo_agent == GoinkyoAgentSetting::Inherit,
                );
                if self.step == Step::GoinkyoModel {
                    Some(self.model_question("Goinkyo", about, brigade.goinkyo_model_for(product)))
                } else {
                    (product != AgentKind::Agy).then(|| {
                        self.effort_question("Goinkyo", about, brigade.goinkyo_effort_for(product))
                    })
                }
            }
            Step::PlannerModel | Step::PlannerEffort => {
                if !self.customise {
                    return None;
                }
                let product = self.planner_product();
                let about = self.about(
                    product,
                    brigade.planner_agent == PlannerAgentSetting::Inherit,
                );
                if self.step == Step::PlannerModel {
                    Some(self.model_question("Planner", about, brigade.planner_model_for(product)))
                } else {
                    (product != AgentKind::Agy).then(|| {
                        self.effort_question("Planner", about, brigade.planner_effort_for(product))
                    })
                }
            }
            Step::Consult => (self.customise && director_briefed).then(|| Ask::Choose {
                warning: None,
                intro: vec![
                    "When should the Director consult the Goinkyo on its own?".to_string(),
                    "You can ask for it at any level.".to_string(),
                ],
                choices: vec![
                    ("off", "never".to_string()),
                    (
                        "disputes",
                        "when it is stuck or disagrees with a Worker".to_string(),
                    ),
                    (
                        "design",
                        "that, and before building something new".to_string(),
                    ),
                    (
                        "decisions",
                        "that, and before settling on a course".to_string(),
                    ),
                ],
                default: consult_word(brigade.goinkyo_consult()).to_string(),
            }),
            Step::PlannerMode => (self.customise && director_briefed).then(|| Ask::Choose {
                warning: None,
                intro: vec![
                    "Should the Director open a Planner on its own?".to_string(),
                    "You can ask for one either way.".to_string(),
                ],
                choices: vec![
                    ("auto", "yes, for work that needs a plan".to_string()),
                    ("off", "only when you ask".to_string()),
                ],
                default: planner_word(brigade.planner).to_string(),
            }),
            Step::Memory => Some(Ask::Confirm {
                intro: vec![
                    "Use shared memory?".to_string(),
                    "Sessions of one project share notes through banto, apart from each"
                        .to_string(),
                    "agent's own memory.".to_string(),
                ],
                default: self.current.memory.enabled,
            }),
            Step::Sync => {
                if !self.memory_asked_for {
                    return None;
                }
                let now = self.current.memory.sync_repository.as_deref();
                Some(Ask::Text {
                    intro: vec![
                        "Sync repository (optional). Shared memory works on this machine without one."
                            .to_string(),
                        "To share the notes with your other machines, give a private Git repository."
                            .to_string(),
                        match now {
                            None => "Press Enter to skip; you can set it later.",
                            Some(_) => "Press Enter to keep it; you can change it later.",
                        }
                        .to_string(),
                    ],
                    label: "Git URL",
                    default: now.map_or_else(|| "none".to_string(), |url| shown(&display_url(url))),
                })
            }
            Step::Crit => (self.facts.crit_found
                && self.current.brigade.plan_reviewer == PlanReviewerSetting::None)
                .then(|| Ask::Confirm {
                    intro: vec![
                        "Review plans with crit?".to_string(),
                        "The `o` key on the reading screen (F5) opens a plan in it.".to_string(),
                    ],
                    default: false,
                }),
            Step::Done => None,
        }
    }

    /// What there is to say about a step that is not asked.
    fn skipped(&mut self) {
        match self.step {
            Step::Main => {
                if let [only] = main_agents(&self.facts, &self.current)[..] {
                    self.notes
                        .push_back(format!("Using {}, the one agent found.", name(only)));
                    self.take_main(only);
                }
            }
            Step::Sync if self.current.memory.enabled && self.expected.memory.enabled => {
                let now = self.current.memory.sync_repository.as_deref();
                self.notes.push_back(format!(
                    "Sync repository: {}. To change it, run `banto setup` again and\n\
                     answer y to shared memory, or edit config.toml.",
                    now.map_or_else(|| "none".to_string(), |url| shown(&display_url(url)))
                ));
            }
            Step::Crit if self.current.brigade.plan_reviewer.is_crit() => {
                self.notes.push_back(
                    "Plans are reviewed with crit. To stop, remove the `plan_reviewer` line\n\
                     from config.toml."
                        .to_string(),
                );
            }
            _ => {}
        }
    }

    /// Enter on a numbered question: a new file takes what is shown, and so does
    /// `default_agent` anywhere.
    fn kept(&mut self) {
        let Some(Ask::Choose {
            default, choices, ..
        }) = self.ask()
        else {
            return;
        };
        if !self.facts.new_file && self.step != Step::Main {
            return;
        }
        if let Some((word, _)) = choices.iter().find(|(word, _)| *word == default) {
            self.chose(word);
        }
    }

    /// A choice of the step's question. Written to a new file whatever it is,
    /// and to an existing one where it differs from what is in force.
    fn chose(&mut self, chosen: &'static str) {
        let new_file = self.facts.new_file;
        match self.step {
            Step::Main => {
                if let Some(agent) = AgentKind::from_token(chosen) {
                    self.take_main(agent);
                }
            }
            Step::Worker => {
                let Some(setting) = WorkerAgentSetting::parse(chosen) else {
                    return;
                };
                if new_file || setting != self.current.brigade.worker_agent {
                    self.expected.brigade.worker_agent = setting;
                    self.record_text(&["brigade"], "worker_agent", chosen);
                }
                self.worker = setting;
            }
            Step::GoinkyoAgent => {
                let Some(setting) = GoinkyoAgentSetting::parse(chosen) else {
                    return;
                };
                if new_file || setting != self.current.brigade.goinkyo_agent {
                    self.expected.brigade.goinkyo_agent = setting;
                    self.record_text(&["brigade"], "goinkyo_agent", chosen);
                }
            }
            Step::PlannerAgent => {
                let Some(setting) = PlannerAgentSetting::parse(chosen) else {
                    return;
                };
                if new_file || setting != self.current.brigade.planner_agent {
                    self.expected.brigade.planner_agent = setting;
                    self.record_text(&["brigade"], "planner_agent", chosen);
                }
            }
            Step::Consult => {
                if new_file || chosen != consult_word(self.current.brigade.goinkyo_consult()) {
                    self.expected.brigade.goinkyo_consult = chosen.to_string();
                    self.record_text(&["brigade"], "goinkyo_consult", chosen);
                }
            }
            Step::PlannerMode => {
                let Some(setting) = PlannerSetting::parse(chosen) else {
                    return;
                };
                if new_file || setting != self.current.brigade.planner {
                    self.expected.brigade.planner = setting;
                    self.record_text(&["brigade"], "planner", chosen);
                }
            }
            _ => {}
        }
    }

    /// `yes` is `None` for Enter.
    fn confirmed(&mut self, yes: Option<bool>, default: bool) {
        let answer = yes.unwrap_or(default);
        match self.step {
            Step::Customise => self.customise = answer,
            Step::Memory => {
                self.memory_asked_for = yes == Some(true);
                if self.facts.new_file || answer != self.current.memory.enabled {
                    self.expected.memory.enabled = answer;
                    self.record(&["memory"], "enabled", SettingValue::Flag(answer));
                }
            }
            Step::Crit if answer => {
                self.expected.brigade.plan_reviewer = PlanReviewerSetting::Crit;
                self.record_text(&["brigade"], "plan_reviewer", "crit");
            }
            _ => {}
        }
    }

    /// Free text that is not empty.
    fn typed(&mut self, text: &str) {
        let brigade = &self.expected.brigade;
        let (product, now, key) = match self.step {
            Step::Sync => {
                if self.current.memory.sync_repository.as_deref() != Some(text) {
                    self.expected.memory.sync_repository = Some(text.to_string());
                    self.record_text(&["memory"], "sync_repository", text);
                }
                return;
            }
            Step::WorkerModel | Step::WorkerEffort => {
                let Some(product) = self.worker_product() else {
                    return;
                };
                if self.step == Step::WorkerModel {
                    (product, brigade.worker_model_for(product), "worker_model")
                } else {
                    (product, brigade.worker_effort_for(product), "worker_effort")
                }
            }
            Step::GoinkyoModel => {
                let product = self.goinkyo_product();
                (product, brigade.goinkyo_model_for(product), "goinkyo_model")
            }
            Step::GoinkyoEffort => {
                let product = self.goinkyo_product();
                (
                    product,
                    brigade.goinkyo_effort_for(product),
                    "goinkyo_effort",
                )
            }
            Step::PlannerModel => {
                let product = self.planner_product();
                (product, brigade.planner_model_for(product), "planner_model")
            }
            Step::PlannerEffort => {
                let product = self.planner_product();
                (
                    product,
                    brigade.planner_effort_for(product),
                    "planner_effort",
                )
            }
            _ => return,
        };
        if !self.facts.new_file && now == Some(text) {
            return;
        }
        self.set_product_key(product, key, text);
        self.record_text(&["brigade", word(product)], key, text);
    }

    fn set_product_key(&mut self, product: AgentKind, key: &str, text: &str) {
        let brigade = &mut self.expected.brigade;
        let value = Some(text.to_string());
        match product {
            AgentKind::ClaudeCode => {
                let table = &mut brigade.claude;
                match key {
                    "worker_model" => table.worker_model = value,
                    "worker_effort" => table.worker_effort = value,
                    "goinkyo_model" => table.goinkyo_model = value,
                    "goinkyo_effort" => table.goinkyo_effort = value,
                    "planner_model" => table.planner_model = value,
                    "planner_effort" => table.planner_effort = value,
                    _ => {}
                }
            }
            AgentKind::Codex => {
                let table = &mut brigade.codex;
                match key {
                    "worker_model" => table.worker_model = value,
                    "worker_effort" => table.worker_effort = value,
                    "goinkyo_model" => table.goinkyo_model = value,
                    "goinkyo_effort" => table.goinkyo_effort = value,
                    "planner_model" => table.planner_model = value,
                    "planner_effort" => table.planner_effort = value,
                    _ => {}
                }
            }
            AgentKind::Agy => {
                let table = &mut brigade.agy;
                let text = text.to_string();
                match key {
                    "worker_model" => table.worker_model = text,
                    "worker_effort" => table.worker_effort = text,
                    "goinkyo_model" => table.goinkyo_model = text,
                    "planner_model" => table.planner_model = text,
                    _ => {}
                }
            }
        }
    }
}

fn render(ask: &Ask) -> Vec<Span> {
    let mut spans = Vec::new();
    match ask {
        Ask::Choose {
            intro,
            warning,
            choices,
            default,
        } => {
            render_intro(&mut spans, intro);
            if let Some(warning) = warning {
                spans.push(span(Role::Note, warning.as_str()));
                spans.push(span(Role::Plain, "\n"));
            }
            let width = choices
                .iter()
                .map(|(word, _)| word.len())
                .max()
                .unwrap_or(0);
            for (number, (word, about)) in choices.iter().enumerate() {
                let agent = AgentKind::from_token(word);
                spans.push(span(Role::Plain, "  "));
                spans.push(span(Role::Number, format!("{})", number + 1)));
                spans.push(span(Role::Plain, " "));
                spans.push(span(agent.map_or(Role::Word, Role::Agent), *word));
                let padding = width - word.len() + 2;
                spans.push(span(Role::Plain, " ".repeat(padding)));
                match agent.and_then(|agent| Some((agent, about.strip_suffix(name(agent))?))) {
                    Some((agent, ahead)) => {
                        spans.push(span(Role::About, ahead));
                        spans.push(span(Role::Agent(agent), name(agent)));
                    }
                    None => spans.push(span(Role::About, about.as_str())),
                }
                spans.push(span(Role::Plain, "\n"));
            }
            spans.push(span(Role::Label, "Choice "));
            spans.push(span(Role::Default, format!("[{default}]")));
            spans.push(span(Role::Plain, ": "));
        }
        Ask::Confirm { intro, default } => {
            render_intro(&mut spans, intro);
            let brackets = if *default { "[Y/n]" } else { "[y/N]" };
            spans.push(span(Role::Default, brackets));
            spans.push(span(Role::Plain, " "));
        }
        Ask::Text {
            intro,
            label,
            default,
        } => {
            render_intro(&mut spans, intro);
            spans.push(span(Role::Label, format!("{label} ")));
            spans.push(span(Role::Default, format!("[{default}]")));
            spans.push(span(Role::Plain, ": "));
        }
    }
    spans
}

/// The question, with the agents it names told apart, then what explains it.
fn render_intro(spans: &mut Vec<Span>, intro: &[String]) {
    for (index, line) in intro.iter().enumerate() {
        if index == 0 {
            let mut rest = line.as_str();
            // The first line is this module's own words and `name`'s.
            while let Some((at, agent)) = AgentKind::ALL
                .into_iter()
                .filter_map(|agent| Some((rest.find(name(agent))?, agent)))
                .min_by_key(|(at, _)| *at)
            {
                spans.push(span(Role::Question, &rest[..at]));
                spans.push(span(Role::Agent(agent), name(agent)));
                rest = &rest[at + name(agent).len()..];
            }
            spans.push(span(Role::Question, rest));
        } else {
            spans.push(span(Role::Plain, line.as_str()));
        }
        spans.push(span(Role::Plain, "\n"));
    }
}

#[cfg(test)]
mod tests;
