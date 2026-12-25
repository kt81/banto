//! Writing keys into a `config.toml`: a new file, or an edit of one somebody
//! wrote by hand that leaves every other line as it was.
//!
//! [`prepare`] works out the text and [`Edit::write`] writes it, in two steps
//! because a caller shows the change and asks in between. Before anything is
//! offered for writing, the exact text goes through two checks:
//!
//! 1. banto's own load of it gives the `Config` the caller expects, so no key
//!    landed in another table and nothing else changed;
//! 2. every line of the old file, except those of a value that changed, is
//!    still there in the same order. The first check cannot see comments or
//!    layout.
//!
//! A file that fails either, or has a shape this does not edit (a table on the
//! way to a key written inline), is not written: the caller gets the lines to
//! add by hand.
//!
//! Refusing a path inside an agent's home is the caller's
//! (`startup::inside_an_agent_home`).

use std::fs;
use std::io;
use std::ops::Range;
use std::path::{Path, PathBuf};

use banto_core::config::Config;
pub use banto_core::setup::{Setting, SettingValue};
use toml_edit::{Document, DocumentMut, Item, Table, Value};

use crate::config::{ConfigError, parse};
use crate::memory::write_file_atomic_with;

/// How many symlinks in a row are followed to the file that is written.
const LINK_HOPS: usize = 40;

const BOM: char = '\u{feff}';

fn to_toml(setting: &SettingValue) -> Value {
    match setting {
        SettingValue::Text(text) => text.as_str().into(),
        SettingValue::Flag(flag) => (*flag).into(),
    }
}

fn is_written_as(setting: &SettingValue, value: &Value) -> bool {
    match setting {
        SettingValue::Text(text) => value.as_str() == Some(text),
        SettingValue::Flag(flag) => value.as_bool() == Some(*flag),
    }
}

/// What [`prepare`] found to do.
#[derive(Debug)]
pub enum Prepared {
    /// The file already writes every key with that value.
    Unchanged,
    Write(Edit),
}

/// One key an [`Edit`] writes. `before` and `after` are TOML values as written,
/// quotes included.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    pub table: Vec<&'static str>,
    pub key: &'static str,
    /// `None`: the file does not write the key.
    pub before: Option<String>,
    pub after: String,
}

/// A checked text that has not been written yet.
#[derive(Debug)]
pub struct Edit {
    path: PathBuf,
    target: PathBuf,
    original: Option<String>,
    text: String,
    changes: Vec<Change>,
}

/// Why nothing can be written, and what to add to the file by hand instead.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ByHand {
    pub why: String,
    /// The settings as TOML, under their table headings.
    pub lines: String,
}

#[derive(Debug, thiserror::Error)]
pub enum PrepareError {
    /// The file is there and banto cannot load it: the error startup stops on.
    #[error(transparent)]
    Config(#[from] ConfigError),
    #[error("{}", .0.why)]
    ByHand(ByHand),
}

#[derive(Debug, thiserror::Error)]
pub enum WriteError {
    /// The file is not what [`prepare`] read.
    #[error("the file changed while waiting")]
    Changed,
    #[error(transparent)]
    Io(#[from] io::Error),
}

impl Edit {
    /// The path as it was given.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The file that is written: `path`, or where its symlinks lead.
    pub fn target(&self) -> &Path {
        &self.target
    }

    pub fn is_new(&self) -> bool {
        self.original.is_none()
    }

    /// The whole text the file will hold.
    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn changes(&self) -> &[Change] {
        &self.changes
    }

    /// Writes the text, unless the file is no longer what was read. A change
    /// made between that look and the rename is not seen.
    pub fn write(&self) -> Result<(), WriteError> {
        if read(&self.target)? != self.original.as_deref().map(str::as_bytes).map(Vec::from) {
            return Err(WriteError::Changed);
        }
        // Unix only: all Windows has here is the read-only flag, which the
        // rename itself refuses, and a new file takes its directory's ACL.
        #[cfg(unix)]
        let permissions = match fs::metadata(&self.target) {
            Ok(metadata) => Some(metadata.permissions()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => return Err(error.into()),
        };
        #[cfg(not(unix))]
        let permissions = None;
        write_file_atomic_with(&self.target, self.text.as_bytes(), permissions)?;
        Ok(())
    }
}

/// Works out the text that writes `settings` into the file at `path`.
///
/// `expected` is what that file has to load as afterwards: what it loads as now,
/// or `Config::default()` for a missing one, with the settings applied. A
/// setting the file already writes with the same value is left alone; one that
/// only repeats a built-in the file does not write is added, so a caller that
/// wants an untouched file leaves it out.
///
/// `header` is written as comment lines at the top of a new file, and ignored
/// for a file that is there, an empty one included.
pub fn prepare(
    path: &Path,
    settings: &[Setting],
    expected: &Config,
    header: &str,
) -> Result<Prepared, PrepareError> {
    let by_hand = |why: String| {
        PrepareError::ByHand(ByHand {
            why,
            lines: lines_to_add(settings),
        })
    };
    let read_error = |source| ConfigError::Read {
        path: path.to_path_buf(),
        source,
    };
    let target = follow_links(path).map_err(read_error)?;
    let original = match read(&target).map_err(read_error)? {
        Some(bytes) => Some(String::from_utf8(bytes).map_err(|_| {
            read_error(io::Error::new(
                io::ErrorKind::InvalidData,
                "stream did not contain valid UTF-8",
            ))
        })?),
        None => None,
    };

    let (text, changes) = match &original {
        None => {
            let (body, changes) = edit("", settings).map_err(by_hand)?;
            (under_header(header, &body), changes)
        }
        Some(original) => {
            parse(path, original)?;
            // A BOM and CRLF are put back afterwards: `toml_edit` keeps neither.
            let (bom, rest) = match original.strip_prefix(BOM) {
                Some(rest) => (true, rest),
                None => (false, original.as_str()),
            };
            let crlf = rest.contains("\r\n");
            let (mut body, changes) =
                edit(&rest.replace("\r\n", "\n"), settings).map_err(by_hand)?;
            if changes.is_empty() {
                return Ok(Prepared::Unchanged);
            }
            if crlf {
                body = body.replace('\n', "\r\n");
            }
            let replaced = replaced_lines(rest, &changes).map_err(by_hand)?;
            // Without the BOM: a line inserted above the first one takes it over.
            if !keeps_lines(rest, &body, &replaced) {
                return Err(by_hand(
                    "editing the file would change lines that are not being set".to_string(),
                ));
            }
            if bom {
                body.insert(0, BOM);
            }
            (body, changes)
        }
    };

    match parse(path, &text) {
        Ok(config) if config == *expected => {}
        _ => {
            return Err(by_hand(
                "the edited file would not load as the settings chosen".to_string(),
            ));
        }
    }
    Ok(Prepared::Write(Edit {
        path: path.to_path_buf(),
        target,
        original,
        text,
        changes,
    }))
}

fn read(path: &Path) -> io::Result<Option<Vec<u8>>> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

/// The file a write to `path` has to replace so that a symlink stays one. A
/// link to a file that is not there yet leads to where it will be.
pub fn follow_links(path: &Path) -> io::Result<PathBuf> {
    let mut current = path.to_path_buf();
    for _ in 0..LINK_HOPS {
        match fs::symlink_metadata(&current) {
            Ok(metadata) if metadata.file_type().is_symlink() => {
                let link = fs::read_link(&current)?;
                current = match current.parent() {
                    Some(parent) => parent.join(link),
                    None => link,
                };
            }
            Ok(_) => return Ok(current),
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(current),
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::other("too many levels of symbolic links"))
}

/// `original`, which has LF line endings, with `settings` written into it.
///
/// A key of a table the file already has goes where `toml_edit` puts it, at the
/// end of that table's keys. A table the file has no heading for is appended at
/// the end of the file instead: inserted between two tables, it would take over
/// whatever comments are written above the second.
fn edit(original: &str, settings: &[Setting]) -> Result<(String, Vec<Change>), String> {
    let mut document: DocumentMut = original
        .parse()
        .map_err(|error: toml_edit::TomlError| error.to_string())?;
    let mut appended = DocumentMut::new();
    let mut changes = Vec::new();
    // With no top-level key to follow, `toml_edit` writes a new one above the
    // file's leading comments, so those lines are placed here instead.
    let has_top_keys = document
        .iter()
        .any(|(_, item)| item.is_value() || item.as_table().is_some_and(Table::is_dotted));
    let mut top_lines = String::new();
    for setting in settings {
        if setting.table.is_empty() && !has_top_keys {
            let after = to_toml(&setting.value).to_string().trim().to_string();
            top_lines.push_str(&format!("{} = {after}\n", setting.key));
            changes.push(Change {
                table: Vec::new(),
                key: setting.key,
                before: None,
                after,
            });
            continue;
        }
        let table = match written_table(document.as_table_mut(), &setting.table)? {
            Some(table) => table,
            None => new_table(appended.as_table_mut(), &setting.table)?,
        };
        let mut value = to_toml(&setting.value);
        let after = value.to_string().trim().to_string();
        let before = match table.get_mut(setting.key) {
            None => {
                table.insert(setting.key, Item::Value(value));
                None
            }
            Some(Item::Value(old)) if is_written_as(&setting.value, old) => continue,
            Some(Item::Value(old)) => {
                let before = old.clone().decorated("", "").to_string();
                *value.decor_mut() = old.decor().clone();
                *old = value;
                Some(before)
            }
            Some(_) => return Err(format!("`{}` is a table in the file", setting.key)),
        };
        changes.push(Change {
            table: setting.table.clone(),
            key: setting.key,
            before,
            after,
        });
    }
    let mut text = document.to_string();
    if !top_lines.is_empty() {
        text = under_leading_comments(&text, &top_lines);
    }
    let appended = appended.to_string();
    let appended = appended.trim_start_matches('\n');
    if !appended.is_empty() {
        if !text.is_empty() {
            if !text.ends_with('\n') {
                text.push('\n');
            }
            if !text.ends_with("\n\n") {
                text.push('\n');
            }
        }
        text.push_str(appended);
    }
    Ok((text, changes))
}

/// `text`, which has no top-level key, with `lines` placed after its leading
/// comments. A comment with no blank line between it and the first table belongs
/// to that table and stays above it.
fn under_leading_comments(text: &str, lines: &str) -> String {
    let mut at = 0;
    let mut cut = 0;
    for line in text.split_inclusive('\n') {
        let line_start = line.trim_start();
        if !line_start.is_empty() && !line_start.starts_with('#') {
            break;
        }
        at += line.len();
        if line_start.is_empty() {
            cut = at;
        }
    }
    // Comments and blank lines only: the keys go at the end.
    if at == text.len() {
        cut = at;
    }
    let (above, below) = text.split_at(cut);
    let mut out = above.to_string();
    if !out.is_empty() {
        if !out.ends_with('\n') {
            out.push('\n');
        }
        if !out.ends_with("\n\n") {
            out.push('\n');
        }
    }
    out.push_str(lines);
    if !below.is_empty() {
        out.push('\n');
    }
    out.push_str(below);
    out
}

/// The table at `path`, if a key can be added to it where it is written: the
/// root, a table with a heading, or one made by dotted keys.
fn written_table<'a>(
    root: &'a mut Table,
    path: &[&'static str],
) -> Result<Option<&'a mut Table>, String> {
    let mut table = root;
    for name in path {
        table = match table.get_mut(name) {
            None => return Ok(None),
            Some(Item::Table(next)) => next,
            Some(_) => return Err(not_a_table(name)),
        };
    }
    // Implicit and not dotted: only named on the way to a table below it.
    if !path.is_empty() && table.is_implicit() && !table.is_dotted() {
        return Ok(None);
    }
    Ok(Some(table))
}

fn new_table<'a>(root: &'a mut Table, path: &[&'static str]) -> Result<&'a mut Table, String> {
    let mut table = root;
    for name in path {
        let item = table.entry(name).or_insert_with(|| {
            let mut next = Table::new();
            next.set_implicit(true);
            Item::Table(next)
        });
        table = item.as_table_mut().ok_or_else(|| not_a_table(name))?;
    }
    Ok(table)
}

fn not_a_table(name: &str) -> String {
    format!("`{name}` is not written as a table with its own lines")
}

/// The line numbers of `original` that hold a value `changes` replaces.
fn replaced_lines(original: &str, changes: &[Change]) -> Result<Vec<Range<usize>>, String> {
    // Spans are kept by the read-only document alone.
    let document = Document::parse(original).map_err(|error| error.to_string())?;
    let line_of = |at: usize| original[..at].matches('\n').count();
    let mut lines = Vec::new();
    for change in changes.iter().filter(|change| change.before.is_some()) {
        let mut item = document.as_item();
        for name in change.table.iter().chain([&change.key]) {
            item = item
                .get(name)
                .ok_or_else(|| format!("`{name}` could not be found again"))?;
        }
        let span = item
            .span()
            .ok_or_else(|| format!("`{}` has no place in the file", change.key))?;
        lines.push(line_of(span.start)..line_of(span.end) + 1);
    }
    Ok(lines)
}

/// Whether every line of `old` outside `replaced` is in `new`, in order, with
/// its line ending. An unterminated last line may gain one.
fn keeps_lines(old: &str, new: &str, replaced: &[Range<usize>]) -> bool {
    let mut new = new.split_inclusive('\n');
    old.split_inclusive('\n')
        .enumerate()
        .filter(|(number, _)| !replaced.iter().any(|range| range.contains(number)))
        .all(|(_, line)| {
            new.any(|candidate| {
                candidate == line
                    || (!line.ends_with('\n') && candidate.trim_end_matches(['\r', '\n']) == line)
            })
        })
}

fn under_header(header: &str, body: &str) -> String {
    let mut text = String::new();
    for line in header.lines() {
        text.push_str(if line.is_empty() { "#" } else { "# " });
        text.push_str(line);
        text.push('\n');
    }
    if !text.is_empty() && !body.is_empty() {
        text.push('\n');
    }
    text.push_str(body);
    text
}

/// `settings` as TOML to paste into the file, with where each part goes: pasted
/// at the end, a top-level key would fall into the last table, and a second
/// heading for a table the file has is an error.
fn lines_to_add(settings: &[Setting]) -> String {
    let (top, tables): (Vec<Setting>, Vec<Setting>) = settings
        .iter()
        .cloned()
        .partition(|setting| setting.table.is_empty());
    let mut lines = String::new();
    for (part, where_to) in [
        (top, "# Above the first [table] of the file:\n"),
        (
            tables,
            "# Where the file has the table already, put the keys in it, not under a\n\
             # second heading:\n",
        ),
    ] {
        if part.is_empty() {
            continue;
        }
        if !lines.is_empty() {
            lines.push('\n');
        }
        lines.push_str(where_to);
        lines.push_str(&edit("", &part).map(|(text, _)| text).unwrap_or_default());
    }
    lines
}

#[cfg(test)]
mod tests;
