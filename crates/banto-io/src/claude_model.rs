//! The model and the reasoning effort a Claude member last answered with, read
//! from the member's own transcript (`<claude_home>/projects/<project>/<id>.jsonl`).
//!
//! Claude keeps neither in the live-state file, and what banto launched it with
//! is not what it runs with: a flagless resume does not restore the effort the
//! session was created with, and a launch flag can lose to `CLAUDE_CODE_EFFORT_LEVEL`.
//! The assistant records are the one place the value that was actually used is
//! written, so that is what this reads — and says when, because it is a past
//! value.
//!
//! The parsing is pure ([`parse_own_answer`], `newest_in`); the file
//! reads are the two functions at the bottom.

use std::fs;
use std::path::PathBuf;

use serde_json::Value;

use crate::claude_home::ClaudeHome;
use crate::codex_activity::{TailEnd, parse_timestamp_ms, tail_search};

/// What an assistant record says about the answer it holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnAnswer {
    /// `message.model`, as written.
    pub model: String,
    /// The record's top-level `effort`, as written. Not `perTurnEffort`: that is
    /// the turn's own setting, which a session-wide change leaves behind, and the
    /// two were measured to differ.
    pub effort: Option<String>,
    /// The record's `timestamp` in Unix milliseconds; `None` when missing or
    /// unreadable.
    pub at_ms: Option<u64>,
}

/// What reading a member's transcript came to. The two non-answers are kept
/// apart on purpose: "nothing has been said yet" is ordinary for a member that was
/// just created (it has no transcript yet, or one that holds only the first prompt
/// or a placeholder Claude wrote itself), while a projects directory that cannot be
/// read, an answer whose model cannot be read, or a search that gave up before the
/// start of the file is what a change in Claude's file format or place looks like,
/// and must not read the same.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TranscriptRead {
    /// The projects directory was read and has no transcript for the id, or all of
    /// the transcript was read and holds no answer of the member's own, whatever
    /// else it holds (a prompt, a placeholder, a sub-agent's record).
    NoTurn,
    /// The projects directory cannot be read, or the newest answer record of the
    /// member's own has no model that can be read, or the search stopped at its cap,
    /// or the file could not be read.
    NotFound,
    Found(OwnAnswer),
}

/// The compact and the spaced spelling of an assistant record's type. Only a cheap
/// test to skip lines before they are parsed: the transcript holds request blobs of
/// megabytes, and parsing each one for a tail scan would make a status call cost
/// seconds.
const ASSISTANT_TYPES: [&str; 2] = ["\"type\":\"assistant\"", "\"type\": \"assistant\""];

/// What one line is to this reader.
#[derive(Debug, PartialEq, Eq)]
enum Line {
    Answer(OwnAnswer),
    /// The member's own answer record, with no model that can be read.
    Unreadable,
    /// Anything else: another record type, a sidechain (a sub-agent's, written into the
    /// same file), an API error shown as a message, the placeholder Claude writes for a
    /// message it made up itself (`<synthetic>`), or a line that is not JSON.
    Other,
}

fn classify(line: &str) -> Line {
    if !ASSISTANT_TYPES
        .iter()
        .any(|spelling| line.contains(spelling))
    {
        return Line::Other;
    }
    let Ok(value) = serde_json::from_str::<Value>(line.trim()) else {
        return Line::Other;
    };
    if value.get("type").and_then(Value::as_str) != Some("assistant") {
        return Line::Other;
    }
    let is_true = |key: &str| value.get(key).and_then(Value::as_bool) == Some(true);
    if is_true("isSidechain") || is_true("isApiErrorMessage") {
        return Line::Other;
    }
    let Some(model) = value
        .get("message")
        .and_then(|message| message.get("model"))
        .and_then(Value::as_str)
    else {
        return Line::Unreadable;
    };
    if model == "<synthetic>" {
        return Line::Other;
    }
    Line::Answer(OwnAnswer {
        model: model.to_string(),
        effort: value
            .get("effort")
            .and_then(Value::as_str)
            .map(str::to_string),
        at_ms: value
            .get("timestamp")
            .and_then(Value::as_str)
            .and_then(parse_timestamp_ms),
    })
}

/// `line` as the answer it holds, or `None` when it is not Claude's own readable answer.
pub fn parse_own_answer(line: &str) -> Option<OwnAnswer> {
    match classify(line) {
        Line::Answer(answer) => Some(answer),
        Line::Unreadable | Line::Other => None,
    }
}

/// The newest answer record of the member's own, readable or not.
#[derive(Debug, PartialEq, Eq)]
enum Newest {
    Answer(OwnAnswer),
    Unreadable,
}

/// The newest own answer record in `buf`, a tail slice of a transcript. It is the
/// newest one that counts, not the newest readable one: an older answer would put
/// a model on the line that the record the member answered with last does not have.
/// With `leading_may_be_partial` the first line is dropped: the slice then starts
/// wherever the window did, and a cut line is not a record.
fn newest_in(buf: &[u8], leading_may_be_partial: bool) -> Option<Newest> {
    let text = String::from_utf8_lossy(buf);
    let mut lines: Vec<&str> = text.split('\n').collect();
    if leading_may_be_partial && !lines.is_empty() {
        lines.remove(0);
    }
    lines
        .into_iter()
        .rev()
        .find_map(|line| match classify(line) {
            Line::Answer(answer) => Some(Newest::Answer(answer)),
            Line::Unreadable => Some(Newest::Unreadable),
            Line::Other => None,
        })
}

/// Where a member's transcript is.
enum Transcript {
    At(PathBuf),
    /// The projects directory was read and none of its projects has the file.
    Absent,
    /// The projects directory could not be read.
    Unreadable,
}

/// `<id>.jsonl` in one of the project directories. Only the main transcript: a
/// sub-agent's lives a level further down, under `<id>/subagents/`. An id with a path
/// separator names no session, and is not joined to a path.
fn transcript_path(claude_home: &ClaudeHome, session_id: &str) -> Transcript {
    if session_id.is_empty() || session_id.contains(['/', '\\']) {
        return Transcript::Absent;
    }
    let file = format!("{session_id}.jsonl");
    let Ok(projects) = fs::read_dir(claude_home.projects_dir()) else {
        return Transcript::Unreadable;
    };
    projects
        .flatten()
        .map(|project| project.path().join(&file))
        .find(|path| path.is_file())
        .map_or(Transcript::Absent, Transcript::At)
}

/// The member's last own answer, searched from the end of its transcript in a
/// window that grows until it finds one, reaches the start of the file, or reaches
/// the cap ([`crate::codex_activity`] reads its rollouts the same way).
pub fn last_own_answer(claude_home: &ClaudeHome, session_id: &str) -> TranscriptRead {
    let path = match transcript_path(claude_home, session_id) {
        Transcript::At(path) => path,
        Transcript::Absent => return TranscriptRead::NoTurn,
        Transcript::Unreadable => return TranscriptRead::NotFound,
    };
    match tail_search(&path, newest_in) {
        TailEnd::Found(Newest::Answer(answer)) => TranscriptRead::Found(answer),
        TailEnd::Found(Newest::Unreadable) | TailEnd::Unread => TranscriptRead::NotFound,
        TailEnd::Exhausted => TranscriptRead::NoTurn,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::path::Path;
    use tempfile::TempDir;

    /// The readable newest answer of a window, or `None` for no answer or an unreadable one.
    fn answer_in(buf: &[u8], leading_may_be_partial: bool) -> Option<OwnAnswer> {
        match newest_in(buf, leading_may_be_partial) {
            Some(Newest::Answer(answer)) => Some(answer),
            Some(Newest::Unreadable) | None => None,
        }
    }

    fn answer_line(model: &str, effort: Option<&str>, timestamp: &str) -> String {
        let mut record = json!({
            "type": "assistant",
            "isSidechain": false,
            "timestamp": timestamp,
            "perTurnEffort": "low",
            "message": {"model": model, "role": "assistant", "content": []},
        });
        if let Some(effort) = effort {
            record["effort"] = json!(effort);
        }
        record.to_string()
    }

    fn user_line() -> String {
        json!({"type": "user", "message": {"role": "user", "content": "hello"}}).to_string()
    }

    /// A project directory holding `<id>.jsonl` with `lines`.
    fn home_with_transcript(dir: &TempDir, id: &str, lines: &[String]) -> ClaudeHome {
        let home = ClaudeHome::new(dir.path().to_path_buf());
        let project = home.projects_dir().join("-fixture-project");
        fs::create_dir_all(&project).unwrap();
        write_lines(&project.join(format!("{id}.jsonl")), lines);
        home
    }

    fn write_lines(path: &Path, lines: &[String]) {
        let mut text = lines.join("\n");
        text.push('\n');
        fs::write(path, text).unwrap();
    }

    #[test]
    fn the_last_answer_wins_and_its_fields_are_read_as_written() {
        let line_a = answer_line("model-a", Some("low"), "2026-12-05T00:00:00.000Z");
        let line_b = answer_line("model-b", Some("xhigh"), "2026-12-05T00:00:10.500Z");
        let buf = [line_a, user_line(), line_b].join("\n");
        assert_eq!(
            answer_in(buf.as_bytes(), false),
            Some(OwnAnswer {
                model: "model-b".to_string(),
                effort: Some("xhigh".to_string()),
                at_ms: parse_timestamp_ms("2026-12-05T00:00:10.500Z"),
            })
        );
    }

    #[test]
    fn the_effort_is_the_records_own_and_never_the_per_turn_one() {
        let line = answer_line("model-a", None, "2026-12-05T00:00:00.000Z");
        let answer = parse_own_answer(&line).unwrap();
        assert_eq!(answer.effort, None);
    }

    #[test]
    fn a_synthetic_message_is_not_an_answer_and_the_one_before_it_is_used() {
        let real = answer_line("model-a", Some("high"), "2026-12-05T00:00:00.000Z");
        let synthetic = answer_line("<synthetic>", Some("high"), "2026-12-05T00:00:05.000Z");
        let buf = [real, synthetic].join("\n");
        assert_eq!(answer_in(buf.as_bytes(), false).unwrap().model, "model-a");
    }

    #[test]
    fn a_sidechain_record_is_not_the_members_answer() {
        let real = answer_line("model-a", Some("high"), "2026-12-05T00:00:00.000Z");
        let mut side: Value = serde_json::from_str(&answer_line(
            "model-side",
            Some("low"),
            "2026-12-05T00:00:05.000Z",
        ))
        .unwrap();
        side["isSidechain"] = json!(true);
        let buf = [real, side.to_string()].join("\n");
        assert_eq!(answer_in(buf.as_bytes(), false).unwrap().model, "model-a");
    }

    #[test]
    fn an_api_error_shown_as_a_message_is_not_an_answer() {
        let real = answer_line("model-a", Some("high"), "2026-12-05T00:00:00.000Z");
        let mut failed: Value = serde_json::from_str(&answer_line(
            "model-err",
            Some("low"),
            "2026-12-05T00:00:05.000Z",
        ))
        .unwrap();
        failed["isApiErrorMessage"] = json!(true);
        let buf = [real, failed.to_string()].join("\n");
        assert_eq!(answer_in(buf.as_bytes(), false).unwrap().model, "model-a");
    }

    #[test]
    fn a_record_whose_model_is_missing_or_not_a_string_is_not_an_answer() {
        let no_model = json!({"type": "assistant", "message": {"role": "assistant"}}).to_string();
        let number = json!({"type": "assistant", "message": {"model": 5}}).to_string();
        let no_message = json!({"type": "assistant"}).to_string();
        for line in [no_model, number, no_message] {
            assert_eq!(parse_own_answer(&line), None, "{line}");
        }
    }

    #[test]
    fn an_unreadable_timestamp_is_an_answer_with_no_time() {
        let line = answer_line("model-a", Some("high"), "yesterday");
        let answer = parse_own_answer(&line).unwrap();
        assert_eq!(answer.at_ms, None);
        assert_eq!(answer.model, "model-a");
    }

    #[test]
    fn the_first_line_of_a_window_that_does_not_start_the_file_is_dropped() {
        let first = answer_line("model-first", Some("high"), "2026-12-05T00:00:00.000Z");
        let buf = [first, user_line()].join(
            "
",
        );
        assert_eq!(
            answer_in(buf.as_bytes(), false).unwrap().model,
            "model-first"
        );
        assert_eq!(answer_in(buf.as_bytes(), true), None);
    }

    #[test]
    fn the_search_spans_a_line_larger_than_the_first_windows() {
        let dir = TempDir::new().unwrap();
        let answer = answer_line("model-a", Some("high"), "2026-12-05T00:00:00.000Z");
        // Request blobs sit between the answer and the end; this one is far past
        // the 8 KiB first window and the three that follow, and it names
        // `assistant` as a role the way a real one does.
        let blob = json!({"type": "api-request", "params": {"messages": [
            {"role": "assistant", "content": "x".repeat(600 * 1024)}
        ]}})
        .to_string();
        let home = home_with_transcript(&dir, "sess", &[user_line(), answer, blob, user_line()]);
        match last_own_answer(&home, "sess") {
            TranscriptRead::Found(answer) => {
                assert_eq!(answer.model, "model-a");
                assert_eq!(answer.effort.as_deref(), Some("high"));
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn no_transcript_in_a_projects_directory_that_was_read_and_no_lines_are_both_no_turn() {
        let dir = TempDir::new().unwrap();
        let home = home_with_transcript(&dir, "other", &[user_line()]);
        assert_eq!(last_own_answer(&home, "sess"), TranscriptRead::NoTurn);
        let project = home.projects_dir().join("-fixture-project");
        fs::write(project.join("empty.jsonl"), "").unwrap();
        assert_eq!(last_own_answer(&home, "empty"), TranscriptRead::NoTurn);
    }

    #[test]
    fn a_projects_directory_that_cannot_be_read_is_not_found_and_not_no_turn() {
        let dir = TempDir::new().unwrap();
        // No projects directory at all.
        let home = ClaudeHome::new(dir.path().to_path_buf());
        assert_eq!(last_own_answer(&home, "sess"), TranscriptRead::NotFound);
        // A file where the directory should be.
        fs::write(home.projects_dir(), "x").unwrap();
        assert_eq!(last_own_answer(&home, "sess"), TranscriptRead::NotFound);
    }

    #[test]
    fn an_id_that_is_a_path_names_no_transcript() {
        let dir = TempDir::new().unwrap();
        let home = home_with_transcript(&dir, "sess", &[user_line()]);
        for id in ["", "../sess", "-fixture-project/sess", "..\\sess"] {
            assert_eq!(last_own_answer(&home, id), TranscriptRead::NoTurn, "{id:?}");
        }
    }

    #[test]
    fn a_prompt_and_records_that_are_skipped_make_no_turn_yet() {
        let dir = TempDir::new().unwrap();
        let synthetic = answer_line("<synthetic>", Some("high"), "2026-12-05T00:00:00.000Z");
        let mut side: Value = serde_json::from_str(&answer_line(
            "model-side",
            Some("low"),
            "2026-12-05T00:00:05.000Z",
        ))
        .unwrap();
        side["isSidechain"] = json!(true);
        let home = home_with_transcript(&dir, "sess", &[user_line(), synthetic, side.to_string()]);
        assert_eq!(last_own_answer(&home, "sess"), TranscriptRead::NoTurn);
    }

    #[test]
    fn an_answer_record_with_no_readable_model_is_not_found_and_not_no_turn() {
        let dir = TempDir::new().unwrap();
        let no_model = json!({"type": "assistant", "message": {"role": "assistant"}}).to_string();
        let number = json!({"type": "assistant", "message": {"model": 5}}).to_string();
        for bad in [no_model, number] {
            let home = home_with_transcript(&dir, "sess", &[user_line(), bad]);
            assert_eq!(last_own_answer(&home, "sess"), TranscriptRead::NotFound);
        }
    }

    #[test]
    fn a_newer_unreadable_record_is_not_hidden_by_an_older_readable_answer() {
        let dir = TempDir::new().unwrap();
        let answer = answer_line("model-a", Some("high"), "2026-12-05T00:00:00.000Z");
        let bad = json!({"type": "assistant", "message": {"model": 5}}).to_string();
        let home = home_with_transcript(&dir, "sess", &[answer.clone(), bad.clone(), user_line()]);
        assert_eq!(last_own_answer(&home, "sess"), TranscriptRead::NotFound);
        // The other way round, the newer answer is the one that is read.
        let home = home_with_transcript(&dir, "later", &[bad, answer, user_line()]);
        match last_own_answer(&home, "later") {
            TranscriptRead::Found(answer) => assert_eq!(answer.model, "model-a"),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn an_unreadable_record_beyond_the_first_window_still_counts() {
        let dir = TempDir::new().unwrap();
        // The bad record is read in the first window and again in each wider one, and the
        // blob after it holds no record, so the search reaches the start of the file.
        let bad = json!({"type": "assistant", "message": {"model": 5}}).to_string();
        let blob = json!({"type": "api-request", "pad": "x".repeat(100 * 1024)}).to_string();
        let home = home_with_transcript(&dir, "sess", &[blob.clone(), bad, blob]);
        assert_eq!(last_own_answer(&home, "sess"), TranscriptRead::NotFound);
        let home = home_with_transcript(&dir, "plain", &[user_line(), blob_only()]);
        assert_eq!(last_own_answer(&home, "plain"), TranscriptRead::NoTurn);
    }

    fn blob_only() -> String {
        json!({"type": "api-request", "pad": "x".repeat(100 * 1024)}).to_string()
    }

    #[test]
    fn a_record_written_with_a_space_after_the_colon_is_still_read() {
        let dir = TempDir::new().unwrap();
        let spaced = r#"{"type": "assistant", "effort": "high", "message": {"model": "model-a"}}"#;
        let home = home_with_transcript(&dir, "sess", &[user_line(), spaced.to_string()]);
        match last_own_answer(&home, "sess") {
            TranscriptRead::Found(answer) => assert_eq!(answer.model, "model-a"),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_sub_agents_transcript_is_not_the_members() {
        let dir = TempDir::new().unwrap();
        let home = home_with_transcript(&dir, "sess", &[user_line()]);
        let subagents = home
            .projects_dir()
            .join("-fixture-project")
            .join("sess")
            .join("subagents");
        fs::create_dir_all(&subagents).unwrap();
        write_lines(
            &subagents.join("agent-1.jsonl"),
            &[answer_line(
                "model-sub",
                Some("low"),
                "2026-12-05T00:00:00.000Z",
            )],
        );
        assert_eq!(last_own_answer(&home, "sess"), TranscriptRead::NoTurn);
    }

    #[test]
    fn the_search_stops_at_its_cap_and_says_not_found() {
        let dir = TempDir::new().unwrap();
        let answer = answer_line("model-a", Some("high"), "2026-12-05T00:00:00.000Z");
        // Past the cap of the window the answer is out of reach.
        let blob = format!(
            "{{\"type\":\"api-request\",\"pad\":\"{}\"}}",
            "x".repeat(5 * 1024 * 1024)
        );
        let home = home_with_transcript(&dir, "sess", &[answer, blob]);
        assert_eq!(last_own_answer(&home, "sess"), TranscriptRead::NotFound);
    }
}
