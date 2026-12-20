//! banto's own record of its panes: `panes.log` in the sandbox's data directory.
//! The UI writes it whether or not anything asks (`banto_io::pane_log`): a line a
//! pane is opened or closed, a spawn that failed, and a Plan's review started,
//! reopened or stopped. A line is `<wall ms> panes +<ms since start>ms <Kind>`
//! and then `name=value` fields.

use crate::env::Sandbox;

/// The kind word of each line the log holds, in order. The file is not there until
/// the first line is written, which is the same as an empty log.
pub fn kinds(sandbox: &Sandbox) -> Vec<String> {
    lines(sandbox)
        .iter()
        .filter_map(|line| line.split_whitespace().nth(3))
        .map(str::to_string)
        .collect()
}

/// The lines whose kind is `kind`.
pub fn lines_of(sandbox: &Sandbox, kind: &str) -> Vec<String> {
    lines(sandbox)
        .into_iter()
        .filter(|line| line.split_whitespace().nth(3) == Some(kind))
        .collect()
}

/// Every line of the log, in order.
pub fn lines(sandbox: &Sandbox) -> Vec<String> {
    let path = sandbox.data().join("logs").join("panes.log");
    match std::fs::read_to_string(&path) {
        Ok(text) => text.lines().map(str::to_string).collect(),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(error) => panic!("cannot read {}: {error}", path.display()),
    }
}
