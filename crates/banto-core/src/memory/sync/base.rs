//! The record of what this machine and the repository last held alike, as it is
//! kept on disk. It is never sent.

use serde::{Deserialize, Serialize};

use super::Revisions;

const VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BaseRecord {
    /// The URL and folder the revisions were seen at: against any other they
    /// would read its missing memories as deleted.
    pub repository: String,
    pub namespace: String,
    /// The head of `main` when they were seen. The caller drops the record when
    /// that commit is no longer in the history (the repository was remade).
    pub commit: String,
    pub revisions: Revisions,
}

#[derive(Serialize, Deserialize)]
struct OnDisk {
    version: u32,
    repository: String,
    namespace: String,
    commit: String,
    // Last, since TOML writes a table after the plain values.
    #[serde(default)]
    revisions: Revisions,
}

/// The record in `text`, if it is one of this form for this repository and
/// folder. `None` means there is no base, which sync answers by taking the
/// union of both sides: nothing is removed for want of a record.
pub fn parse(text: &str, repository: &str, namespace: &str) -> Option<BaseRecord> {
    let disk: OnDisk = toml::from_str(text).ok()?;
    let ours =
        disk.version == VERSION && disk.repository == repository && disk.namespace == namespace;
    ours.then_some(BaseRecord {
        repository: disk.repository,
        namespace: disk.namespace,
        commit: disk.commit,
        revisions: disk.revisions,
    })
}

pub fn format(record: &BaseRecord) -> String {
    let disk = OnDisk {
        version: VERSION,
        repository: record.repository.clone(),
        namespace: record.namespace.clone(),
        commit: record.commit.clone(),
        revisions: record.revisions.clone(),
    };
    toml::to_string(&disk).expect("strings, a number and a table of strings are TOML")
}

#[cfg(test)]
mod tests {
    use super::*;

    const URL: &str = "git@example.com:someone/memories.git";
    const FOLDER: &str = "example.com/someone/project";

    fn record() -> BaseRecord {
        BaseRecord {
            repository: URL.to_string(),
            namespace: FOLDER.to_string(),
            commit: "c0ffee".to_string(),
            revisions: [("n2", "bb"), ("n1", "aa"), ("odd \"name\"", "cc")]
                .map(|(id, revision)| (id.to_string(), revision.to_string()))
                .into(),
        }
    }

    #[test]
    fn what_is_formatted_parses_back() {
        for record in [
            record(),
            BaseRecord {
                revisions: Revisions::new(),
                ..record()
            },
        ] {
            assert_eq!(parse(&format(&record), URL, FOLDER), Some(record));
        }
    }

    #[test]
    fn a_record_of_another_version_repository_or_folder_is_no_base() {
        let text = format(&record());
        assert_eq!(parse(&text, "git@example.com:other.git", FOLDER), None);
        assert_eq!(parse(&text, URL, "example.com/someone/other"), None);
        let newer = text.replace("version = 1", "version = 2");
        assert_ne!(newer, text);
        assert_eq!(parse(&newer, URL, FOLDER), None);
    }

    #[test]
    fn what_cannot_be_parsed_is_no_base() {
        for bad in ["", "not toml [", "version = 1", "version = \"1\""] {
            assert_eq!(parse(bad, URL, FOLDER), None, "{bad:?}");
        }
        let text = format(&record());
        assert_eq!(parse(&text[..text.len() - 2], URL, FOLDER), None);
    }
}
