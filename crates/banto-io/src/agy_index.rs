//! Reader for agy's conversation index, `conversation_summaries.db`
//! (`docs/requirements/agy-data-sources-observed-2026-12-08.md`).
//!
//! The file is a WAL database agy rewrites on every launch and keeps `-wal` /
//! `-shm` sidecars for while it runs, and on macOS sometimes after it has gone.
//! It is opened through [`crate::sqlite_ro::open_read_only`], as Codex's databases
//! are: `mode=ro` when a `-wal` exists, `immutable=1` when it does not. That
//! `mode=ro` open writes into the `-shm` (its contents; a file too, when only
//! the `-wal` was left), which is the named exception to "an agent's home is
//! read-only" that the module doc of `sqlite_ro` and `AGENTS.md` record. agy's
//! reader once refused a `-wal` with no `-shm` instead; it stopped when the
//! macOS measurements showed the residue agy leaves has both sidecars, and that
//! reading it writes the `-shm` all the same.
//!
//! A file whose schema is empty is read as an index with no conversation, not as
//! one that cannot be read: a new home's first agy leaves the file at 0 bytes or
//! one page, with nothing in `sqlite_master`, for a moment after it starts, and
//! then makes `conversation_summaries` before any other table
//! (`docs/requirements/the-agents-setting.md`, "Starting a new agy session").
//! So `sqlite_master` is read first, and one that holds other objects and not
//! this table is unreadable, at the schema step: a renamed table is heard, not
//! read as no conversations.
//!
//! No row is filtered. Sub-agent rows (a parent or a nesting depth) and rows
//! with no step are returned like the rest: the caller that needs "every id agy
//! knows" gets them all, and the caller that lists sessions applies its own
//! rule with [`AgyIndexRow::is_sub_agent`] and `step_count`. The one row dropped
//! is one with no readable id, which cannot be addressed by anything.

use std::io;
use std::path::{Path, PathBuf};

use banto_core::agy_bind::{AgyIndexClass, AgyIndexFailure, AgyIndexStage};
use rusqlite::types::ValueRef;
use rusqlite::{Connection, ErrorCode};

use crate::agy_home::AgyHome;
use crate::sqlite_ro::open_read_only;

/// Why the index could not be read. `Absent` is the ordinary case of a machine
/// where agy never ran; `Unreadable` means the file is there and banto could not
/// use it, which a caller may want to say out loud.
#[derive(Debug, thiserror::Error)]
pub enum AgyIndexError {
    /// There is no `conversation_summaries.db`.
    #[error("agy's conversation index is absent")]
    Absent,
    /// The file is there but could not be opened or queried: not a database,
    /// locked, a column this reader needs is missing, or a row failed to read.
    /// `failure` is what the core and the pane log are given; `message` is the
    /// error's own text, which can name a path, for the operator to read.
    #[error("agy's conversation index could not be read: {message}")]
    Unreadable {
        failure: AgyIndexFailure,
        message: String,
    },
}

/// One row of `conversation_summaries`, the columns banto reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgyIndexRow {
    pub conversation_id: String,
    /// `None` for an empty title.
    pub title: Option<String>,
    /// `None` for an empty preview.
    pub preview: Option<String>,
    pub step_count: i64,
    /// `last_modified_time` as Unix milliseconds. `None` when agy stored its
    /// "no input yet" value (`0001-01-01 ...`, before the epoch) or a text this
    /// reader cannot parse.
    pub last_modified_ms: Option<i64>,
    /// The strings of the `workspace_uris` JSON array, in order. Empty when the cell
    /// is not an array, and also when its first element is not a string: the first
    /// is the place, and [`AgyIndexRow::place`] must not fall through to a later one.
    pub workspace_uris: Vec<String>,
    /// `None` for an empty `parent_conversation_id`.
    pub parent_conversation_id: Option<String>,
    pub nesting_depth: i64,
}

impl AgyIndexRow {
    /// A row that agy created for a sub-agent: it names a parent or sits below
    /// depth 0. The index itself is unfiltered; this is the caller's predicate.
    pub fn is_sub_agent(&self) -> bool {
        self.parent_conversation_id.is_some() || self.nesting_depth > 0
    }

    /// The conversation's place: its first workspace URI as a path. `None` when
    /// there is no URI or the first one cannot be converted. Only the first is
    /// tried: the order is agy's, and the first is the one it opened the
    /// conversation in.
    pub fn place(&self) -> Option<PathBuf> {
        self.workspace_uris
            .first()
            .and_then(|uri| file_uri_to_path(uri))
    }
}

/// Every row of `home`'s index. See [`AgyIndexError`] for the two ways it can
/// fail to give any.
pub fn read_index(home: &AgyHome) -> Result<Vec<AgyIndexRow>, AgyIndexError> {
    read_index_at(&home.index_db_path())
}

/// [`read_index`] for a database path.
pub fn read_index_at(db_path: &Path) -> Result<Vec<AgyIndexRow>, AgyIndexError> {
    match std::fs::metadata(db_path) {
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Err(AgyIndexError::Absent),
        Err(error) => {
            let class = match error.kind() {
                io::ErrorKind::PermissionDenied => AgyIndexClass::Denied,
                _ => AgyIndexClass::Io,
            };
            return Err(AgyIndexError::Unreadable {
                failure: AgyIndexFailure {
                    stage: AgyIndexStage::Metadata,
                    class,
                    code: None,
                },
                message: error.to_string(),
            });
        }
    }
    let conn = open_read_only(db_path).map_err(|e| unreadable(AgyIndexStage::Open, e))?;
    match schema_of(&conn).map_err(|e| unreadable(AgyIndexStage::Schema, e))? {
        Schema::Empty => Ok(Vec::new()),
        Schema::WithTable => query_rows(&conn),
        Schema::WithoutTable => Err(AgyIndexError::Unreadable {
            failure: AgyIndexFailure {
                stage: AgyIndexStage::Schema,
                class: AgyIndexClass::NoTable,
                code: None,
            },
            message: "it holds other tables and no conversation_summaries".to_owned(),
        }),
    }
}

/// What `sqlite_master` holds, as far as this reader cares.
enum Schema {
    /// Nothing: agy has made the file and not yet its schema.
    Empty,
    WithTable,
    /// Other objects and not `conversation_summaries`, which agy makes first.
    WithoutTable,
}

fn schema_of(conn: &Connection) -> rusqlite::Result<Schema> {
    let (objects, with_table): (i64, bool) = conn.query_row(
        "SELECT count(*), coalesce(max(type = 'table' AND \
         name = 'conversation_summaries' COLLATE NOCASE), 0) FROM sqlite_master",
        [],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    Ok(match (objects, with_table) {
        (_, true) => Schema::WithTable,
        (0, false) => Schema::Empty,
        (_, false) => Schema::WithoutTable,
    })
}

/// What one file of the index's set looked like at a `stat`: its size and its
/// modification time in nanoseconds since the epoch. `None` for a file that is not
/// there (or whose time cannot be read, which says the same thing for a caller that
/// only compares).
type FileStamp = Option<(u64, u128)>;

/// The size and modification time of the index and of its `-wal`, read with `stat`
/// alone. Two stamps that differ say a commit happened between them. Taken because
/// the file watch cannot be relied on for this on macOS: FSEvents reports a write to
/// a file the writer holds open only when the writer closes it, so agy's commits to
/// its `-wal` reached the list about 30 s late, at the end of a turn
/// (`docs/requirements/agy-data-sources-observed-macos-2026-12-10.md`, "Watching the
/// directory"). A `stat` of the `-wal` saw each commit within 10 to 40 ms.
///
/// The `-shm` is not stamped, and need not be: banto's own `mode=ro` read writes
/// into it and changes neither of these two (measured on macOS: size and mtime of
/// both identical across banto's reads), so reading the index does not make the
/// stamp differ and ask for another read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IndexStamp {
    index: FileStamp,
    wal: FileStamp,
}

/// [`IndexStamp`] of `home`'s index now. Writes nothing.
pub fn index_stamp(home: &AgyHome) -> IndexStamp {
    let index = home.index_db_path();
    let mut wal = index.clone().into_os_string();
    wal.push("-wal");
    IndexStamp {
        index: file_stamp(&index),
        wal: file_stamp(Path::new(&wal)),
    }
}

fn file_stamp(path: &Path) -> FileStamp {
    let meta = std::fs::metadata(path).ok()?;
    let nanos = meta
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_nanos();
    Some((meta.len(), nanos))
}

fn unreadable(stage: AgyIndexStage, error: rusqlite::Error) -> AgyIndexError {
    let (class, code) = match &error {
        rusqlite::Error::SqliteFailure(failure, message) => (
            sqlite_class(failure.code, message.as_deref()),
            Some(failure.extended_code),
        ),
        rusqlite::Error::SqlInputError { error, msg, .. } => (
            sqlite_class(error.code, Some(msg)),
            Some(error.extended_code),
        ),
        _ => (AgyIndexClass::Other, None),
    };
    AgyIndexError::Unreadable {
        failure: AgyIndexFailure { stage, class, code },
        message: error.to_string(),
    }
}

/// SQLite's message is read only for the word the pane log gives a plain error:
/// a missing column and a missing table share one code. Nothing is decided on
/// it, and it goes no further than here.
fn sqlite_class(code: ErrorCode, message: Option<&str>) -> AgyIndexClass {
    match code {
        ErrorCode::DatabaseBusy => AgyIndexClass::Busy,
        ErrorCode::DatabaseLocked => AgyIndexClass::Locked,
        ErrorCode::NotADatabase => AgyIndexClass::NotADb,
        ErrorCode::DatabaseCorrupt => AgyIndexClass::Corrupt,
        ErrorCode::CannotOpen => AgyIndexClass::CantOpen,
        ErrorCode::PermissionDenied => AgyIndexClass::Denied,
        ErrorCode::SystemIoFailure => AgyIndexClass::Io,
        ErrorCode::Unknown => match message {
            Some(m) if m.starts_with("no such table") => AgyIndexClass::NoTable,
            Some(m) if m.starts_with("no such column") => AgyIndexClass::NoColumn,
            _ => AgyIndexClass::Other,
        },
        _ => AgyIndexClass::Other,
    }
}

fn query_rows(conn: &Connection) -> Result<Vec<AgyIndexRow>, AgyIndexError> {
    let query = |error| unreadable(AgyIndexStage::Query, error);
    let mut stmt = conn
        .prepare(
            "SELECT conversation_id, title, preview, step_count, last_modified_time, \
             workspace_uris, parent_conversation_id, nesting_depth \
             FROM conversation_summaries",
        )
        .map_err(query)?;
    let rows = stmt.query_map([], index_row).map_err(query)?;
    // A failing step is the database's, not one row's shape: returning the rows
    // before it would hand a caller that wants "every known id" a short list.
    let mut out = Vec::new();
    for row in rows {
        out.extend(row.map_err(|error| unreadable(AgyIndexStage::Row, error))?);
    }
    Ok(out)
}

/// `None` for a row with no readable id.
fn index_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Option<AgyIndexRow>> {
    let Some(conversation_id) = text(row.get_ref(0)?).filter(|id| !id.is_empty()) else {
        return Ok(None);
    };
    Ok(Some(AgyIndexRow {
        conversation_id,
        title: text(row.get_ref(1)?).filter(|s| !s.is_empty()),
        preview: text(row.get_ref(2)?).filter(|s| !s.is_empty()),
        step_count: integer(row.get_ref(3)?),
        last_modified_ms: text(row.get_ref(4)?).and_then(|s| parse_agy_time_ms(&s)),
        workspace_uris: text(row.get_ref(5)?)
            .map(|s| parse_uri_array(&s))
            .unwrap_or_default(),
        parent_conversation_id: text(row.get_ref(6)?).filter(|s| !s.is_empty()),
        nesting_depth: integer(row.get_ref(7)?),
    }))
}

/// A text cell, lossily; anything else is no text. A typed `get` would fail on
/// a value of another type and take the whole row with it.
fn text(value: ValueRef<'_>) -> Option<String> {
    match value {
        ValueRef::Text(bytes) => Some(String::from_utf8_lossy(bytes).into_owned()),
        _ => None,
    }
}

fn integer(value: ValueRef<'_>) -> i64 {
    match value {
        ValueRef::Integer(n) => n,
        _ => 0,
    }
}

/// The strings of the array. When its first element is not a string the result is
/// empty: the first element is the conversation's place, and a place that cannot
/// be read must not be replaced by the second one. Later non-strings are skipped.
fn parse_uri_array(cell: &str) -> Vec<String> {
    match serde_json::from_str::<serde_json::Value>(cell) {
        Ok(serde_json::Value::Array(items)) if items.first().is_some_and(|f| f.is_string()) => {
            items
                .into_iter()
                .filter_map(|item| match item {
                    serde_json::Value::String(s) => Some(s),
                    _ => None,
                })
                .collect()
        }
        _ => Vec::new(),
    }
}

/// A `file://` URI as the path it names, or `None` when it cannot be converted
/// here: another scheme, a host that is not empty or `localhost` (a network
/// share; not measured), a query or fragment, bad percent-encoding, a decoded
/// path that is not UTF-8 or holds a NUL, or no path at all.
///
/// Pure, and the same on every platform: a Windows drive path comes back with
/// forward slashes (`C:/Users/x`), which `Path` on Windows compares equal to the
/// backslash spelling, and the drive letter keeps the case it had.
pub fn file_uri_to_path(uri: &str) -> Option<PathBuf> {
    const SCHEME: &str = "file://";
    let head = uri.get(..SCHEME.len())?;
    if !head.eq_ignore_ascii_case(SCHEME) {
        return None;
    }
    let rest = &uri[SCHEME.len()..];
    if rest.contains(['?', '#']) {
        return None;
    }
    let path = match rest.find('/') {
        Some(0) => rest,
        Some(slash) => {
            if !rest[..slash].eq_ignore_ascii_case("localhost") {
                return None;
            }
            &rest[slash..]
        }
        None => return None,
    };
    let decoded = percent_decode(path)?;
    if decoded.contains('\0') {
        return None;
    }
    let bytes = decoded.as_bytes();
    let is_drive = bytes.len() >= 3
        && bytes[0] == b'/'
        && bytes[1].is_ascii_alphabetic()
        && bytes[2] == b':'
        && bytes.get(3).is_none_or(|b| *b == b'/');
    if !is_drive {
        return Some(PathBuf::from(decoded));
    }
    let drive_path = &decoded[1..];
    Some(PathBuf::from(if drive_path.len() == 2 {
        format!("{drive_path}/")
    } else {
        drive_path.to_owned()
    }))
}

fn percent_decode(s: &str) -> Option<String> {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = s.get(i + 1..i + 3)?;
            if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
                return None;
            }
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// The latest year [`parse_agy_time_ms`] accepts.
const MAX_YEAR: i64 = 9999;

/// agy's `last_modified_time` text (`YYYY-MM-DD HH:MM:SS.fffffff+00:00`, UTC) as
/// Unix milliseconds. `None` for text that is not that shape and for any time
/// before the epoch: agy writes `0001-01-01 00:00:00+00:00` for a conversation
/// that has had no input, and that is "no time", not a date. Also `None` for a
/// year past [`MAX_YEAR`], which only a damaged value has.
pub fn parse_agy_time_ms(raw: &str) -> Option<i64> {
    let (date, rest) = raw.trim().split_once([' ', 'T'])?;
    let mut parts = date.split('-');
    let year = digits(parts.next()?)?;
    let month = digits(parts.next()?)?;
    let day = digits(parts.next()?)?;
    // The cap keeps `days_from_civil` and the seconds-to-milliseconds multiplication
    // far from i64 overflow for any text a damaged database could hold (a year of
    // 9223372036854775807 parses as a digit run), and no real agy time is past it.
    if parts.next().is_some()
        || !(0..=MAX_YEAR).contains(&year)
        || !(1..=12).contains(&month)
        || !(1..=31).contains(&day)
    {
        return None;
    }

    let (clock, offset_secs) = split_offset(rest)?;
    let (hms, fraction) = match clock.split_once('.') {
        Some((hms, fraction)) => (hms, Some(fraction)),
        None => (clock, None),
    };
    let mut parts = hms.split(':');
    let hour = digits(parts.next()?)?;
    let minute = digits(parts.next()?)?;
    let second = digits(parts.next()?)?;
    if parts.next().is_some() || hour > 23 || minute > 59 || second > 59 {
        return None;
    }
    let millis = match fraction {
        None => 0,
        Some(f) if !f.is_empty() && f.bytes().all(|b| b.is_ascii_digit()) => {
            // Milliseconds are the first three digits, zero-padded.
            digits(&format!("{:0<3}", &f[..f.len().min(3)]))?
        }
        Some(_) => return None,
    };

    let seconds = days_from_civil(year, month, day) * 86_400 + hour * 3_600 + minute * 60 + second
        - offset_secs;
    (seconds >= 0).then(|| seconds * 1_000 + millis)
}

fn digits(s: &str) -> Option<i64> {
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    s.parse().ok()
}

/// The clock text without its zone, and the zone's offset from UTC in seconds.
fn split_offset(rest: &str) -> Option<(&str, i64)> {
    if let Some(clock) = rest.strip_suffix('Z') {
        return Some((clock, 0));
    }
    let Some(sign_at) = rest.rfind(['+', '-']) else {
        return Some((rest, 0));
    };
    let sign = if rest.as_bytes()[sign_at] == b'+' {
        1
    } else {
        -1
    };
    let (hours, minutes) = rest[sign_at + 1..].split_once(':')?;
    let (hours, minutes) = (digits(hours)?, digits(minutes)?);
    if hours > 23 || minutes > 59 {
        return None;
    }
    Some((&rest[..sign_at], sign * (hours * 3_600 + minutes * 60)))
}

/// Days since 1970-01-01 of a proleptic Gregorian date (Hinnant's
/// `days_from_civil`).
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year.rem_euclid(400);
    let day_of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;
    use tempfile::TempDir;

    /// The columns of the real table, by name and order (the CREATE statement
    /// is the schema, not data). Defaults are the real ones.
    const SCHEMA: &str = "CREATE TABLE `conversation_summaries` (\
        `conversation_id` text,`title` text NOT NULL DEFAULT \"\",\
        `preview` text NOT NULL DEFAULT \"\",`step_count` integer NOT NULL DEFAULT 0,\
        `last_modified_time` datetime NOT NULL,`workspace_uris` text NOT NULL,\
        `status` text NOT NULL DEFAULT \"\",`source` text NOT NULL DEFAULT \"\",\
        `project_id` text NOT NULL DEFAULT \"\",`agent_name` text NOT NULL DEFAULT \"\",\
        `parent_conversation_id` text NOT NULL DEFAULT \"\",\
        `nesting_depth` integer NOT NULL DEFAULT 0,`battle_id` text NOT NULL DEFAULT \"\",\
        `winning_conversation_id` text NOT NULL DEFAULT \"\",\
        `not_fully_idle` numeric NOT NULL DEFAULT false,`killed` numeric NOT NULL DEFAULT false,\
        `last_user_input_time` datetime NOT NULL,\
        `last_user_input_step_index` integer NOT NULL DEFAULT -1,\
        `app_data_dir` text NOT NULL DEFAULT \"\",`raw_summary` blob,\
        `group_id` text NOT NULL DEFAULT \"\",PRIMARY KEY (`conversation_id`))";

    fn wal_of(db: &Path) -> PathBuf {
        let mut wal = db.as_os_str().to_owned();
        wal.push("-wal");
        PathBuf::from(wal)
    }

    struct Fixture {
        dir: TempDir,
    }

    impl Fixture {
        fn new() -> Self {
            Self {
                dir: TempDir::new().unwrap(),
            }
        }

        fn db(&self) -> PathBuf {
            self.dir.path().join("conversation_summaries.db")
        }

        /// A database with the real schema in WAL mode (the real file's mode),
        /// cleanly closed: no sidecars remain.
        fn cold(&self, rows: &[Row]) {
            let conn = self.open_with_rows(rows);
            drop(conn);
        }

        fn open_with_rows(&self, rows: &[Row]) -> Connection {
            let conn = Connection::open(self.db()).unwrap();
            conn.pragma_update(None, "journal_mode", "WAL").unwrap();
            conn.execute_batch(SCHEMA).unwrap();
            for r in rows {
                insert(&conn, r);
            }
            conn
        }

        fn files(&self) -> BTreeSet<String> {
            std::fs::read_dir(self.dir.path())
                .unwrap()
                .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                .collect()
        }
    }

    fn insert(conn: &Connection, r: &Row) {
        conn.execute(
            "INSERT INTO conversation_summaries \
             (conversation_id, title, preview, step_count, last_modified_time, \
              workspace_uris, parent_conversation_id, nesting_depth, last_user_input_time) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?5)",
            rusqlite::params![
                r.id, r.title, r.preview, r.steps, r.time, r.uris, r.parent, r.depth
            ],
        )
        .unwrap();
    }

    struct Row {
        id: &'static str,
        title: &'static str,
        preview: &'static str,
        steps: i64,
        time: &'static str,
        uris: &'static str,
        parent: &'static str,
        depth: i64,
    }

    const MAIN: Row = Row {
        id: "11111111-synthetic-main",
        title: "Synthetic title",
        preview: "Synthetic preview",
        steps: 4,
        time: "2001-09-09 01:46:40.1234567+00:00",
        uris: "[\"file:///C:/synthetic/work\",\"file:///C:/synthetic/other\"]",
        parent: "",
        depth: 0,
    };
    const SUB: Row = Row {
        id: "22222222-synthetic-sub",
        title: "",
        preview: "",
        steps: 2,
        time: "2001-09-09 01:46:41+00:00",
        uris: "[]",
        parent: "11111111-synthetic-main",
        depth: 1,
    };
    const EMPTY: Row = Row {
        id: "33333333-synthetic-zero",
        title: "",
        preview: "",
        steps: 0,
        time: "0001-01-01 00:00:00+00:00",
        uris: "[\"file:///synthetic/unix\"]",
        parent: "",
        depth: 0,
    };

    #[test]
    fn an_absent_index_is_absent() {
        let fx = Fixture::new();
        assert!(matches!(
            read_index_at(&fx.db()),
            Err(AgyIndexError::Absent)
        ));
        let home = AgyHome::new(fx.dir.path().to_path_buf());
        assert!(matches!(read_index(&home), Err(AgyIndexError::Absent)));
    }

    #[test]
    fn every_row_is_returned_sub_agents_and_zero_step_rows_included() {
        let fx = Fixture::new();
        fx.cold(&[MAIN, SUB, EMPTY]);
        let rows = read_index_at(&fx.db()).unwrap();
        assert_eq!(rows.len(), 3);

        let main = rows.iter().find(|r| r.conversation_id == MAIN.id).unwrap();
        assert_eq!(main.title.as_deref(), Some("Synthetic title"));
        assert_eq!(main.preview.as_deref(), Some("Synthetic preview"));
        assert_eq!(main.step_count, 4);
        assert_eq!(main.last_modified_ms, Some(1_000_000_000_123));
        assert_eq!(main.workspace_uris.len(), 2);
        assert_eq!(main.parent_conversation_id, None);
        assert!(!main.is_sub_agent());
        assert_eq!(main.place(), Some(PathBuf::from("C:/synthetic/work")));

        let sub = rows.iter().find(|r| r.conversation_id == SUB.id).unwrap();
        assert_eq!(sub.title, None);
        assert_eq!(sub.parent_conversation_id.as_deref(), Some(MAIN.id));
        assert_eq!(sub.nesting_depth, 1);
        assert!(sub.is_sub_agent());
        assert_eq!(sub.place(), None);

        let zero = rows.iter().find(|r| r.conversation_id == EMPTY.id).unwrap();
        assert_eq!(zero.step_count, 0);
        assert_eq!(zero.last_modified_ms, None);
        assert_eq!(zero.place(), Some(PathBuf::from("/synthetic/unix")));
    }

    #[test]
    fn a_warm_database_with_its_sidecars_is_read_and_left_alone() {
        let fx = Fixture::new();
        let conn = fx.open_with_rows(&[MAIN]);
        let before = fx.files();
        assert!(
            before.iter().any(|f| f.ends_with("-wal"))
                && before.iter().any(|f| f.ends_with("-shm")),
            "the fixture should hold both sidecars: {before:?}"
        );
        let rows = read_index_at(&fx.db()).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(fx.files(), before);
        drop(conn);
    }

    #[test]
    fn a_row_only_the_wal_holds_is_read() {
        let fx = Fixture::new();
        let conn = fx.open_with_rows(&[MAIN]);
        let wal = wal_of(&fx.db());
        assert!(wal.exists(), "the row should still be in the -wal");
        // A copy of the main file and its `-wal` only, as a killed agy leaves
        // them when the `-shm` is gone: the row is in the `-wal` and nowhere else.
        let copy = Fixture::new();
        std::fs::copy(fx.db(), copy.db()).unwrap();
        std::fs::copy(&wal, wal_of(&copy.db())).unwrap();
        drop(conn);

        let rows = read_index_at(&copy.db()).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].conversation_id, MAIN.id);
        // The named exception: SQLite made its `-shm` from the `-wal`.
        assert!(copy.files().iter().any(|f| f.ends_with("-shm")));
    }

    #[test]
    fn a_table_without_the_columns_is_unreadable_not_absent() {
        let fx = Fixture::new();
        let conn = Connection::open(fx.db()).unwrap();
        conn.execute_batch(
            "CREATE TABLE conversation_summaries (conversation_id text, title text)",
        )
        .unwrap();
        drop(conn);
        assert_eq!(
            failure_of(read_index_at(&fx.db())),
            AgyIndexFailure {
                stage: AgyIndexStage::Query,
                class: AgyIndexClass::NoColumn,
                code: Some(1),
            }
        );
    }

    #[test]
    fn a_file_agy_has_not_made_its_schema_in_yet_is_an_empty_index() {
        // What a new home's first agy leaves a moment after it starts: the file,
        // empty or one page, and nothing in `sqlite_master`.
        let empty = Fixture::new();
        std::fs::write(empty.db(), b"").unwrap();
        let header = Fixture::new();
        let conn = Connection::open(header.db()).unwrap();
        conn.execute_batch("PRAGMA user_version = 1").unwrap();
        drop(conn);
        assert_eq!(std::fs::metadata(header.db()).unwrap().len(), 4096);
        for fx in [&empty, &header] {
            assert_eq!(read_index_at(&fx.db()).unwrap(), Vec::new());
            let home = AgyHome::new(fx.dir.path().to_path_buf());
            assert_eq!(read_index(&home).unwrap(), Vec::new());
        }
    }

    #[test]
    fn the_table_with_no_row_yet_is_an_empty_index() {
        let fx = Fixture::new();
        fx.cold(&[]);
        assert_eq!(read_index_at(&fx.db()).unwrap(), Vec::new());
    }

    #[test]
    fn a_database_with_other_tables_and_not_this_one_is_unreadable_at_the_schema() {
        // agy makes this table first, so this is not a schema still being made:
        // the table was renamed or dropped, and that must be heard.
        let fx = Fixture::new();
        let conn = Connection::open(fx.db()).unwrap();
        conn.execute_batch("CREATE TABLE conversations (conversation_id text)")
            .unwrap();
        drop(conn);
        let error = read_index_at(&fx.db()).unwrap_err();
        assert!(error.to_string().contains("could not be read"), "{error}");
        assert_eq!(
            failure_of(Err(error)),
            AgyIndexFailure {
                stage: AgyIndexStage::Schema,
                class: AgyIndexClass::NoTable,
                code: None,
            }
        );
    }

    #[test]
    fn a_file_that_is_not_a_database_is_unreadable() {
        let fx = Fixture::new();
        std::fs::write(fx.db(), vec![b'x'; 8192]).unwrap();
        let error = read_index_at(&fx.db()).unwrap_err();
        assert!(error.to_string().contains("could not be read"), "{error}");
        assert_eq!(
            failure_of(Err(error)),
            AgyIndexFailure {
                stage: AgyIndexStage::Schema,
                class: AgyIndexClass::NotADb,
                code: Some(26),
            }
        );
    }

    #[test]
    fn a_path_that_cannot_be_stat_ed_fails_at_the_metadata_with_no_sqlite_code() {
        assert_eq!(
            failure_of(read_index_at(Path::new("index\0.db"))),
            AgyIndexFailure {
                stage: AgyIndexStage::Metadata,
                class: AgyIndexClass::Io,
                code: None,
            }
        );
    }

    #[test]
    fn sqlite_codes_become_fixed_words_and_the_message_decides_only_a_plain_error() {
        use rusqlite::ffi;
        let sqlite = |code: i32, message: Option<&str>| {
            rusqlite::Error::SqliteFailure(ffi::Error::new(code), message.map(str::to_owned))
        };
        let cases = [
            (sqlite(5, None), AgyIndexClass::Busy, Some(5)),
            (sqlite(6, None), AgyIndexClass::Locked, Some(6)),
            (sqlite(26, None), AgyIndexClass::NotADb, Some(26)),
            (sqlite(11, None), AgyIndexClass::Corrupt, Some(11)),
            (sqlite(14, None), AgyIndexClass::CantOpen, Some(14)),
            (sqlite(3, None), AgyIndexClass::Denied, Some(3)),
            // SQLITE_IOERR_WRITE: the extended code is the one kept.
            (sqlite(10 | (3 << 8), None), AgyIndexClass::Io, Some(778)),
            (
                sqlite(1, Some("no such table: conversation_summaries")),
                AgyIndexClass::NoTable,
                Some(1),
            ),
            (
                sqlite(1, Some("no such column: preview")),
                AgyIndexClass::NoColumn,
                Some(1),
            ),
            (
                sqlite(1, Some("near \"x\": syntax error")),
                AgyIndexClass::Other,
                Some(1),
            ),
            (sqlite(1, None), AgyIndexClass::Other, Some(1)),
            // How rusqlite reports an error it can place in the query's text.
            (
                rusqlite::Error::SqlInputError {
                    error: ffi::Error::new(1),
                    msg: "no such table: conversation_summaries".to_owned(),
                    sql: "SELECT 1".to_owned(),
                    offset: 0,
                },
                AgyIndexClass::NoTable,
                Some(1),
            ),
            (rusqlite::Error::InvalidQuery, AgyIndexClass::Other, None),
        ];
        for (error, class, code) in cases {
            assert_eq!(
                failure_of(Err(unreadable(AgyIndexStage::Row, error))),
                AgyIndexFailure {
                    stage: AgyIndexStage::Row,
                    class,
                    code,
                }
            );
        }
    }

    fn failure_of(read: Result<Vec<AgyIndexRow>, AgyIndexError>) -> AgyIndexFailure {
        match read {
            Err(AgyIndexError::Unreadable { failure, .. }) => failure,
            other => panic!("expected an unreadable index, got {other:?}"),
        }
    }

    #[test]
    fn a_row_without_a_readable_id_is_the_only_one_dropped() {
        let fx = Fixture::new();
        let conn = fx.open_with_rows(&[MAIN]);
        conn.execute(
            "INSERT INTO conversation_summaries (conversation_id, last_modified_time, \
             workspace_uris, last_user_input_time) VALUES (NULL, '', '', '')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO conversation_summaries (conversation_id, last_modified_time, \
             workspace_uris, last_user_input_time) VALUES ('', '', 'not json', '')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO conversation_summaries (conversation_id, last_modified_time, \
             workspace_uris, last_user_input_time) VALUES ('44444444-synthetic-odd', 5, 'not json', '')",
            [],
        )
        .unwrap();
        let rows = read_index_at(&fx.db()).unwrap();
        let ids: Vec<_> = rows.iter().map(|r| r.conversation_id.as_str()).collect();
        assert_eq!(ids.len(), 2, "{ids:?}");
        let odd = rows
            .iter()
            .find(|r| r.conversation_id == "44444444-synthetic-odd")
            .unwrap();
        assert_eq!(odd.workspace_uris, Vec::<String>::new());
        assert_eq!(odd.last_modified_ms, None);
        drop(conn);
    }

    #[test]
    fn file_uris_become_paths() {
        let cases: &[(&str, Option<&str>)] = &[
            (
                "file:///C:/Users/synthetic/work",
                Some("C:/Users/synthetic/work"),
            ),
            ("file:///c:/Users/synthetic", Some("c:/Users/synthetic")),
            ("file:///c%3A/Users/synthetic", Some("c:/Users/synthetic")),
            ("file:///C%3a/Users", Some("C:/Users")),
            ("file:///C:", Some("C:/")),
            ("file:///C:/", Some("C:/")),
            ("FILE:///C:/Users", Some("C:/Users")),
            (
                "file:///C:/Users/%E3%83%86%E3%82%B9%E3%83%88/%E4%BD%9C%E6%A5%AD",
                Some("C:/Users/テスト/作業"),
            ),
            ("file:///C:/Users/テスト", Some("C:/Users/テスト")),
            ("file:///C:/with%20space/a%23b", Some("C:/with space/a#b")),
            ("file:///home/synthetic/work", Some("/home/synthetic/work")),
            // The Mac form agy 1.5.28 wrote for a folder with a space and
            // Japanese in its name under the temporary directory: the real path
            // (`/private/var`), a space as `%20`, UTF-8 in upper-case hex, `/` as is.
            (
                "file:///private/var/folders/xx/yyyy/T/agy%20mac%20%E8%A8%88%E6%B8%AC/ws1",
                Some("/private/var/folders/xx/yyyy/T/agy mac 計測/ws1"),
            ),
            // A kana with a voiced-sound mark, in the composed form (`ガ`) and in the
            // decomposed one (`カ` and a combining mark). The decoding keeps them
            // apart: whether two spellings are one folder is for the caller.
            ("file:///tmp/%E3%82%AC", Some("/tmp/\u{30AC}")),
            (
                "file:///tmp/%E3%82%AB%E3%82%99",
                Some("/tmp/\u{30AB}\u{3099}"),
            ),
            ("file://localhost/home/synthetic", Some("/home/synthetic")),
            ("file:///", Some("/")),
            ("file:///Cx/dir", Some("/Cx/dir")),
            ("", None),
            ("file://", None),
            ("file:", None),
            ("file:/C:/x", None),
            ("https://example.invalid/x", None),
            ("vscode-remote://ssh-remote/home/x", None),
            ("C:/Users/synthetic", None),
            ("file://server/share/x", None),
            ("file:///C:/x?y=1", None),
            ("file:///C:/x#frag", None),
            ("file:///C:/bad%zz", None),
            ("file:///C:/bad%4", None),
            ("file:///C:/%FF%FE", None),
            ("file:///C:/nul%00x", None),
            ("fil", None),
            ("日本語", None),
        ];
        for (uri, want) in cases {
            assert_eq!(
                file_uri_to_path(uri),
                want.map(PathBuf::from),
                "converting {uri:?}"
            );
        }
    }

    #[test]
    fn an_empty_array_has_no_place() {
        let row = AgyIndexRow {
            conversation_id: "x".into(),
            title: None,
            preview: None,
            step_count: 0,
            last_modified_ms: None,
            workspace_uris: Vec::new(),
            parent_conversation_id: None,
            nesting_depth: 0,
        };
        assert_eq!(row.place(), None);
        assert_eq!(parse_uri_array("[]"), Vec::<String>::new());
        assert_eq!(parse_uri_array("{\"a\":1}"), Vec::<String>::new());
        assert_eq!(parse_uri_array("[\"a\",3,\"b\"]"), vec!["a", "b"]);
    }

    #[test]
    fn a_first_element_that_is_not_text_leaves_no_place() {
        for cell in [
            "[null,\"file:///C:/other\"]",
            "[3,\"file:///C:/other\"]",
            "[[],\"file:///C:/other\"]",
        ] {
            assert_eq!(parse_uri_array(cell), Vec::<String>::new(), "{cell}");
        }
        let row = AgyIndexRow {
            conversation_id: "x".into(),
            title: None,
            preview: None,
            step_count: 0,
            last_modified_ms: None,
            workspace_uris: parse_uri_array("[null,\"file:///C:/other\"]"),
            parent_conversation_id: None,
            nesting_depth: 0,
        };
        assert_eq!(row.place(), None);
    }

    #[test]
    fn agy_times_become_unix_milliseconds() {
        let cases: &[(&str, Option<i64>)] = &[
            ("1970-01-01 00:00:00+00:00", Some(0)),
            ("2000-01-01 00:00:00+00:00", Some(946_684_800_000)),
            ("2001-09-09 01:46:40+00:00", Some(1_000_000_000_000)),
            ("2001-09-09 01:46:40.1234567+00:00", Some(1_000_000_000_123)),
            // Six digits as agy writes them on macOS and seven on Windows: the first
            // three are the milliseconds either way, and nothing is rounded up.
            ("2001-09-09 01:46:40.123456+00:00", Some(1_000_000_000_123)),
            ("2001-09-09 01:46:40.999999+00:00", Some(1_000_000_000_999)),
            ("2001-09-09 01:46:40.000001+00:00", Some(1_000_000_000_000)),
            ("2001-09-09 01:46:40.9999999+00:00", Some(1_000_000_000_999)),
            ("2001-09-09 01:46:40.12+00:00", Some(1_000_000_000_120)),
            ("2001-09-09 01:46:40.5+00:00", Some(1_000_000_000_500)),
            ("2001-09-09T01:46:40Z", Some(1_000_000_000_000)),
            ("2001-09-09 03:46:40+02:00", Some(1_000_000_000_000)),
            ("2001-09-08 20:46:40-05:00", Some(1_000_000_000_000)),
            ("2001-09-09 01:46:40", Some(1_000_000_000_000)),
            ("2024-02-29 12:00:00+00:00", Some(1_709_208_000_000)),
            ("0001-01-01 00:00:00+00:00", None),
            ("0001-01-01 00:00:00.0000000+00:00", None),
            ("1969-12-31 23:59:59+00:00", None),
            ("", None),
            ("yesterday", None),
            ("2001-13-09 01:46:40+00:00", None),
            ("2001-09-09 25:46:40+00:00", None),
            ("2001-09-09 01:46:40.+00:00", None),
            ("2001-09-09 01:46:40+0200", None),
            ("2001-09-09", None),
            ("9999-12-31 23:59:59+00:00", Some(253_402_300_799_000)),
            ("10000-01-01 00:00:00+00:00", None),
            ("9223372036854775807-01-01 00:00:00+00:00", None),
            ("9223372036854775807-12-31 23:59:59.999+99:99", None),
            ("2001-09-09 99999999999999999999:46:40+00:00", None),
        ];
        for (raw, want) in cases {
            assert_eq!(parse_agy_time_ms(raw), *want, "parsing {raw:?}");
        }
    }

    fn home_of(fx: &Fixture) -> AgyHome {
        AgyHome::new(fx.dir.path().to_path_buf())
    }

    #[test]
    fn the_stamp_of_files_that_are_not_there_is_the_same_each_time() {
        let fx = Fixture::new();
        let home = home_of(&fx);
        let first = index_stamp(&home);
        assert_eq!(first, index_stamp(&home));
        assert_eq!(first.index, None);
        assert_eq!(first.wal, None);
    }

    #[test]
    fn a_commit_to_a_database_its_writer_holds_open_changes_the_stamp() {
        let fx = Fixture::new();
        let conn = fx.open_with_rows(&[MAIN]);
        let home = home_of(&fx);
        let before = index_stamp(&home);
        assert!(before.wal.is_some(), "the commit is in the -wal");
        insert(&conn, &SUB);
        assert_ne!(index_stamp(&home), before);
        drop(conn);
    }

    #[test]
    fn banto_reading_the_index_does_not_change_the_stamp() {
        // The read writes into the -shm (the named exception), which is not
        // stamped; if it moved the stamp, every read would ask for another.
        let fx = Fixture::new();
        let conn = fx.open_with_rows(&[MAIN, SUB]);
        let home = home_of(&fx);
        let before = index_stamp(&home);
        for _ in 0..5 {
            read_index(&home).unwrap();
        }
        assert_eq!(index_stamp(&home), before);
        drop(conn);
    }

    #[test]
    fn a_wal_that_goes_away_changes_the_stamp() {
        let fx = Fixture::new();
        let conn = fx.open_with_rows(&[MAIN]);
        let home = home_of(&fx);
        let before = index_stamp(&home);
        // The last connection closing checkpoints into the main file and removes
        // the `-wal`, as agy's exit does.
        drop(conn);
        let after = index_stamp(&home);
        assert_eq!(after.wal, None);
        assert_ne!(after, before);
    }
}
