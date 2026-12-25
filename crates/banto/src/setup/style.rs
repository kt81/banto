//! The colours of `banto setup` (`docs/requirements/setup.md`, "Colour").
//! Every styled piece ends with a reset on its own line, so that a run which
//! stops half way leaves the terminal as it was, and so that what is typed is
//! never coloured.
//!
//! Apart from the agents' own colours these are the 16 ANSI colours, which
//! follow the terminal's theme.

use std::ffi::OsStr;

use banto_core::model::AgentKind;
use banto_core::setup::{Role, Span};
use ratatui::style::Color;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Style {
    Heading,
    Path,
    Good,
    Done,
    Warn,
    Question,
    Number,
    Word,
    Agent(AgentKind),
    About,
    Label,
    Default,
    Key,
    Old,
    New,
    Unset,
    Command,
    Error,
    TomlComment,
    TomlTable,
    TomlKey,
    TomlString,
    TomlOther,
}

impl Style {
    fn codes(self) -> String {
        let codes = match self {
            Self::Heading | Self::TomlTable => "1;35",
            Self::Path => "36",
            Self::Good | Self::New | Self::TomlString => "32",
            Self::Done => "1;32",
            Self::Warn | Self::TomlOther => "33",
            Self::Question => "1;94",
            Self::Number => "95",
            Self::Word => "1;32",
            Self::Agent(agent) => return agent_codes(agent),
            Self::About => "36",
            Self::Label | Self::Key => "1",
            Self::Default => "1;7;33",
            Self::Old => "31",
            Self::Unset => "3",
            Self::Command => "1;4;36",
            Self::Error => "1;31",
            Self::TomlComment => "3;36",
            Self::TomlKey => "94",
        };
        codes.to_string()
    }
}

/// The session list's colour for the agent, in bold.
fn agent_codes(agent: AgentKind) -> String {
    match banto_tui::view::agent_label_color(agent) {
        Color::Rgb(r, g, b) => format!("1;38;2;{r};{g};{b}"),
        _ => "1".to_string(),
    }
}

/// Whether to colour: not with `NO_COLOR` set to something, not on a `dumb`
/// terminal, and not where the console would print the escapes (`ansi`).
pub(crate) fn wanted(no_color: Option<&OsStr>, term: Option<&OsStr>, ansi: bool) -> bool {
    ansi && no_color.is_none_or(OsStr::is_empty) && term != Some(OsStr::new("dumb"))
}

/// Paints, or leaves the text as it is.
#[derive(Debug, Clone, Copy)]
pub(super) struct Paint(pub(super) bool);

impl Paint {
    pub(super) fn text(self, style: Style, text: &str) -> String {
        if !self.0 {
            return text.to_string();
        }
        let codes = style.codes();
        text.split('\n')
            .map(|line| {
                if line.is_empty() {
                    String::new()
                } else {
                    format!("\x1b[{codes}m{line}\x1b[0m")
                }
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// A question as `banto_core::setup` labels it.
    pub(super) fn question(self, spans: &[Span]) -> String {
        spans
            .iter()
            .map(|span| {
                let style = match span.role {
                    Role::Plain => return span.text.clone(),
                    Role::Note => Style::Warn,
                    Role::Question => Style::Question,
                    Role::Number => Style::Number,
                    Role::Word => Style::Word,
                    Role::Agent(agent) => Style::Agent(agent),
                    Role::About => Style::About,
                    Role::Label => Style::Label,
                    Role::Default => Style::Default,
                };
                self.text(style, &span.text)
            })
            .collect()
    }

    /// The text of a config file `banto setup` made. It writes one key or table
    /// header to a line and no comment after a value, which is all this reads.
    pub(super) fn toml(self, text: &str) -> String {
        text.split_inclusive('\n')
            .map(|whole| {
                let line = whole.trim_end_matches(['\r', '\n']);
                let end = &whole[line.len()..];
                let painted = if line.starts_with('#') {
                    self.text(Style::TomlComment, line)
                } else if line.starts_with('[') {
                    self.text(Style::TomlTable, line)
                } else if let Some((key, value)) = line.split_once(" = ") {
                    let style = if value.starts_with(['"', '\'']) {
                        Style::TomlString
                    } else {
                        Style::TomlOther
                    };
                    format!(
                        "{} = {}",
                        self.text(Style::TomlKey, key),
                        self.text(style, value)
                    )
                } else {
                    line.to_string()
                };
                painted + end
            })
            .collect()
    }
}
