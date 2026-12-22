//! The file at a repository's root that says it holds banto's memories.
//!
//! It is what keeps a mistyped `sync_repository` from receiving them: a
//! repository that is neither empty nor marked is refused. The format number is
//! in it from the first build on, because a build that never looks at it cannot
//! be told later that the layout changed.

/// The name of the file, at the repository's root.
pub const FILE_NAME: &str = "banto-shared-memory.toml";

const KIND: &str = "banto-shared-memory";
const FORMAT: i64 = 1;

/// What the marker's bytes say about the repository.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Marker {
    /// Banto's, in the layout this build reads and writes.
    Ours,
    /// Banto's, in a later layout: this build has to be updated.
    Newer(i64),
    /// Something else, or nothing that can be read.
    NotOurs,
}

/// The file's content for a repository this build starts using.
pub fn text() -> String {
    format!(
        "# Shared memory of banto's sessions, written by `banto memory sync`.\n\
         kind = \"{KIND}\"\n\
         format = {FORMAT}\n"
    )
}

/// Reads the marker. Keys it does not know are ignored.
pub fn read(bytes: &[u8]) -> Marker {
    let Ok(text) = std::str::from_utf8(bytes) else {
        return Marker::NotOurs;
    };
    // An editor on Windows may put a byte order mark in front.
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let Ok(table) = text.parse::<toml::Table>() else {
        return Marker::NotOurs;
    };
    if table.get("kind").and_then(toml::Value::as_str) != Some(KIND) {
        return Marker::NotOurs;
    }
    match table.get("format").and_then(toml::Value::as_integer) {
        Some(FORMAT) => Marker::Ours,
        Some(newer) if newer > FORMAT => Marker::Newer(newer),
        _ => Marker::NotOurs,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_written_is_read_as_ours() {
        assert_eq!(read(text().as_bytes()), Marker::Ours);
        assert!(text().starts_with('#'));
    }

    #[test]
    fn a_hand_edit_that_changes_no_value_is_still_ours() {
        let crlf = text().replace('\n', "\r\n");
        assert_eq!(read(crlf.as_bytes()), Marker::Ours);
        let marked = format!("\u{feff}{}later = [1]\n", text());
        assert_eq!(read(marked.as_bytes()), Marker::Ours);
    }

    #[test]
    fn a_later_format_is_told_from_a_stranger() {
        let newer = text().replace("format = 1", "format = 2");
        assert_eq!(read(newer.as_bytes()), Marker::Newer(2));
    }

    #[test]
    fn anything_else_is_not_ours() {
        for bytes in [
            &b""[..],
            b"not toml {",
            b"\xff\xfe",
            b"format = 1\n",
            b"kind = \"other\"\nformat = 2\n",
            b"kind = \"banto-shared-memory\"\n",
            b"kind = \"banto-shared-memory\"\nformat = 0\n",
            b"kind = \"banto-shared-memory\"\nformat = \"1\"\n",
        ] {
            assert_eq!(read(bytes), Marker::NotOurs, "{bytes:?}");
        }
    }
}
