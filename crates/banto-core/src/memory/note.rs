//! A memory file: TOML front matter between two `+++` lines, then Markdown.
//! People may write these by hand, so reading is lenient and the limits apply
//! to what banto saves.

use serde::{Deserialize, Serialize};

use super::MemoryError;
use super::id::{compute_revision, validate_id};

pub const MAX_TITLE_CHARS: usize = 200;
pub const MAX_DESCRIPTION_CHARS: usize = 500;
pub const MAX_TAGS: usize = 20;
pub const MAX_TAG_CHARS: usize = 50;
pub const MAX_CONTENT_BYTES: usize = 24_000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FrontMatter {
    pub id: String,
    pub title: String,
    pub description: String,
    pub created_at: String,
    pub updated_at: String,
    #[serde(default)]
    pub tags: Vec<String>,
    /// Must not leave this machine: sync never sends it. It means that and nothing
    /// else, so a memory that is only *about* the machine or the user is not marked.
    #[serde(default)]
    pub local_only: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Memory {
    pub front: FrontMatter,
    pub body: String,
    /// Of the whole file as it was read, not of anything parsed from it.
    pub revision: String,
}

/// Why a file is not a memory. Listing and search skip such a file and count it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NoteError {
    InvalidStem,
    NotUtf8,
    NoFrontMatter,
    Toml(String),
    /// The front matter names another id than the file does.
    IdMismatch,
}

/// The memory in the file `<file_stem>.md`. The stem must be the name as the
/// directory holds it: on a case-insensitive volume a file opens under a
/// spelling it does not have, and the ids are compared case and all.
pub fn parse_memory(file_stem: &str, raw: &[u8]) -> Result<Memory, NoteError> {
    validate_id(file_stem).map_err(|_| NoteError::InvalidStem)?;
    let text = std::str::from_utf8(raw).map_err(|_| NoteError::NotUtf8)?;
    let (front, body) = split_front_matter(text).ok_or(NoteError::NoFrontMatter)?;
    let front: FrontMatter =
        toml::from_str(front).map_err(|error| NoteError::Toml(error.to_string()))?;
    if front.id != file_stem {
        return Err(NoteError::IdMismatch);
    }
    Ok(Memory {
        front,
        body: body.to_string(),
        revision: compute_revision(raw),
    })
}

pub(crate) fn split_front_matter(text: &str) -> Option<(&str, &str)> {
    // Some Windows editors put a byte order mark first.
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut lines = text.split_inclusive('\n');
    let opening = lines.next().filter(|line| is_delimiter(line))?;
    let mut at = opening.len();
    for line in lines {
        if is_delimiter(line) {
            return Some((&text[opening.len()..at], &text[at + line.len()..]));
        }
        at += line.len();
    }
    None
}

fn is_delimiter(line: &str) -> bool {
    let line = line.strip_suffix('\n').unwrap_or(line);
    line.strip_suffix('\r').unwrap_or(line) == "+++"
}

/// The file's text. A control character in a field is refused: TOML would
/// write a value with a newline over several lines, and one of them could be
/// `+++`, which ends the front matter early.
pub fn format_memory(front: &FrontMatter, body: &str) -> Result<String, MemoryError> {
    let fields = [
        &front.id,
        &front.title,
        &front.description,
        &front.created_at,
        &front.updated_at,
    ];
    if fields
        .into_iter()
        .chain(&front.tags)
        .any(|field| field.chars().any(char::is_control))
    {
        return Err(MemoryError::InvalidInput(
            "front matter fields must not contain control characters".to_string(),
        ));
    }
    let front = toml::to_string(front)
        .map_err(|error| MemoryError::InvalidInput(format!("cannot write as TOML: {error}")))?;
    Ok(format!("+++\n{front}+++\n{body}"))
}

/// A title, description or tag as it is saved: trimmed, on one line, within
/// `max` characters.
pub fn validate_line(field: &str, value: &str, max: usize) -> Result<String, MemoryError> {
    // Before trimming, which would drop a newline at either end unsaid.
    if value.chars().any(char::is_control) {
        return Err(MemoryError::InvalidInput(format!(
            "{field} must not contain newlines or other control characters"
        )));
    }
    let value = value.trim();
    if value.is_empty() || value.chars().count() > max {
        return Err(MemoryError::InvalidInput(format!(
            "{field} must be 1 to {max} characters"
        )));
    }
    Ok(value.to_string())
}

/// Tags as they are saved: each as [`validate_line`] reads it, and one of each
/// ignoring ASCII case, spelled as it first appeared.
pub fn validate_tags(tags: &[String]) -> Result<Vec<String>, MemoryError> {
    let mut kept: Vec<String> = Vec::new();
    for tag in tags {
        let tag = validate_line("a tag", tag, MAX_TAG_CHARS)?;
        if !kept.iter().any(|other| other.eq_ignore_ascii_case(&tag)) {
            kept.push(tag);
        }
        if kept.len() > MAX_TAGS {
            return Err(MemoryError::InvalidInput(format!(
                "at most {MAX_TAGS} tags"
            )));
        }
    }
    Ok(kept)
}

pub fn validate_content(content: &str) -> Result<(), MemoryError> {
    if content.is_empty() || content.len() > MAX_CONTENT_BYTES {
        return Err(MemoryError::InvalidInput(format!(
            "content must be 1 to {MAX_CONTENT_BYTES} bytes of UTF-8 (got {})",
            content.len()
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn front(id: &str) -> FrontMatter {
        FrontMatter {
            id: id.to_string(),
            title: "Title".to_string(),
            description: "What it is".to_string(),
            created_at: "2026-12-22T10:00:00.000Z".to_string(),
            updated_at: "2026-12-22T10:00:00.000Z".to_string(),
            tags: vec!["a".to_string()],
            local_only: false,
        }
    }

    const MINIMAL: &str = "id = \"n1\"\ntitle = \"T\"\ndescription = \"D\"\n\
                           created_at = \"x\"\nupdated_at = \"y\"\n";

    #[test]
    fn what_is_formatted_parses_back() {
        let mut front = front("n1");
        front.title = r#"quotes " ' """ ''' and \ and +++ 日本語"#.to_string();
        front.tags = vec!["+++".to_string(), "t\"".to_string()];
        front.local_only = true;
        let body = "# Body\r\n\n+++\nnot a delimiter any more\n";
        let text = format_memory(&front, body).unwrap();
        assert_eq!(
            text.lines()
                .take_while(|line| *line != "# Body")
                .filter(|line| *line == "+++")
                .count(),
            2,
            "{text}"
        );
        let memory = parse_memory("n1", text.as_bytes()).unwrap();
        assert_eq!(memory.front, front);
        assert_eq!(memory.body, body);
        assert_eq!(memory.revision, compute_revision(text.as_bytes()));
    }

    #[test]
    fn reads_a_hand_written_file_with_crlf_and_unknown_keys() {
        let text = format!("+++\r\n{MINIMAL}mood = \"fine\"\r\n[extra]\r\na = 1\r\n+++\r\nbody");
        let memory = parse_memory("n1", text.as_bytes()).unwrap();
        assert_eq!(memory.front.tags, Vec::<String>::new());
        assert!(!memory.front.local_only);
        assert_eq!(memory.body, "body");
        let with_mark = format!("\u{feff}+++\n{MINIMAL}+++\n");
        assert_eq!(parse_memory("n1", with_mark.as_bytes()).unwrap().body, "");
    }

    #[test]
    fn says_why_a_file_is_not_a_memory() {
        let good = format!("+++\n{MINIMAL}+++\n");
        let parse = |stem: &str, text: &str| parse_memory(stem, text.as_bytes()).unwrap_err();
        assert_eq!(parse("N1", &good), NoteError::IdMismatch);
        assert_eq!(parse("a.b", &good), NoteError::InvalidStem);
        assert_eq!(parse("n1", "# no front matter"), NoteError::NoFrontMatter);
        assert_eq!(
            parse("n1", &format!("+++\n{MINIMAL}")),
            NoteError::NoFrontMatter
        );
        assert_eq!(parse("n1", "++++\n+++\n"), NoteError::NoFrontMatter);
        assert!(matches!(
            parse("n1", "+++\nid = \"n1\"\n+++\n"),
            NoteError::Toml(_)
        ));
        assert_eq!(
            parse_memory("n1", b"+++\n\xff").unwrap_err(),
            NoteError::NotUtf8
        );
    }

    #[test]
    fn a_field_cannot_inject_a_delimiter() {
        let attack = "x\n+++\nbody";
        assert!(validate_line("title", attack, MAX_TITLE_CHARS).is_err());
        assert!(validate_line("description", attack, MAX_DESCRIPTION_CHARS).is_err());
        assert!(validate_tags(&[attack.to_string()]).is_err());
        for set in [
            (|f: &mut FrontMatter, v: &str| f.description = v.to_string())
                as fn(&mut FrontMatter, &str),
            |f, v| f.created_at = v.to_string(),
            |f, v| f.tags = vec![v.to_string()],
        ] {
            let mut front = front("n1");
            set(&mut front, attack);
            assert!(format_memory(&front, "b").is_err());
        }
    }

    #[test]
    fn lines_are_trimmed_and_counted_in_characters() {
        assert_eq!(validate_line("title", " a\u{3000}", 1).unwrap(), "a");
        assert_eq!(
            validate_line("title", &"あ".repeat(200), 200)
                .unwrap()
                .chars()
                .count(),
            200
        );
        // A control character is refused even where trimming would drop it.
        for bad in [
            "",
            "   ",
            "a\rb",
            "a\0b",
            " a \n",
            "\na",
            "a\r\n",
            "\ta",
            "a\0",
            &"a".repeat(201),
        ] {
            assert!(validate_line("title", bad, 200).is_err(), "{bad:?}");
            assert!(validate_tags(&[bad.to_string()]).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn tags_are_deduplicated_ignoring_case_and_capped() {
        let tags = ["Rust", " rust ", "設計", "RUST"].map(String::from);
        assert_eq!(validate_tags(&tags).unwrap(), ["Rust", "設計"]);
        let many: Vec<String> = (0..21).map(|n| format!("t{n}")).collect();
        assert!(validate_tags(&many).is_err());
        assert_eq!(validate_tags(&many[..20]).unwrap().len(), 20);
        let repeated: Vec<String> = many[..20].iter().chain(&many[..20]).cloned().collect();
        assert_eq!(validate_tags(&repeated).unwrap().len(), 20);
        assert!(validate_tags(&[" ".to_string()]).is_err());
        assert!(validate_tags(&["a".repeat(51)]).is_err());
    }

    #[test]
    fn content_is_bounded_in_bytes() {
        assert!(validate_content("").is_err());
        validate_content(&"a".repeat(MAX_CONTENT_BYTES)).unwrap();
        assert!(validate_content(&"a".repeat(MAX_CONTENT_BYTES + 1)).is_err());
        assert!(validate_content(&"あ".repeat(8_001)).is_err());
    }
}
