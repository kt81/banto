use banto_core::agy_idle::{IdleSnapshot, MessageSnapshot};
use std::fs;
use std::io;
use std::path::Path;

fn optional_dir(path: &Path) -> io::Result<Vec<std::fs::DirEntry>> {
    match fs::read_dir(path) {
        Ok(entries) => entries.collect(),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(e),
    }
}

fn optional_file(path: &Path) -> io::Result<Option<String>> {
    match fs::read_to_string(path) {
        Ok(data) => Ok(Some(data)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// Read only the message state needed while a hook is held.
pub fn read_messages(artifact_directory: &Path) -> MessageSnapshot {
    let root = artifact_directory
        .join(".system_generated")
        .join("messages");
    let undelivered = optional_dir(&root.join("undelivered"))
        .map(|entries| !entries.is_empty())
        .map_err(|_| ());
    let messages = (|| -> io::Result<Vec<(String, String)>> {
        let mut result = Vec::new();
        for entry in optional_dir(&root)? {
            let path = entry.path();
            if path.extension().and_then(|s| s.to_str()) != Some("json")
                || path.file_name().and_then(|s| s.to_str()) == Some("read.json")
            {
                continue;
            }
            let id = path
                .file_stem()
                .and_then(|s| s.to_str())
                .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "invalid filename"))?;
            result.push((id.to_owned(), fs::read_to_string(&path)?));
        }
        Ok(result)
    })()
    .map_err(|_| ());
    MessageSnapshot {
        undelivered,
        messages,
        read: optional_file(&root.join("read.json")).map_err(|_| ()),
    }
}

/// Read the complete evidence from the two paths supplied by the hook.
pub fn read_idle(transcript: &Path, artifact_directory: &Path) -> IdleSnapshot {
    let subagents = artifact_directory
        .join(".system_generated")
        .join("subagents");
    let read_subagents = (|| -> io::Result<Vec<String>> {
        let mut result = Vec::new();
        for entry in optional_dir(&subagents)? {
            let path = entry.path();
            if path.extension().and_then(|s| s.to_str()) == Some("json") {
                result.push(fs::read_to_string(path)?);
            }
        }
        Ok(result)
    })()
    .map_err(|_| ());
    IdleSnapshot {
        conversation: artifact_directory
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_owned(),
        transcript: fs::read_to_string(transcript).map_err(|_| ()),
        messages: read_messages(artifact_directory),
        subagents: read_subagents,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use banto_core::agy_idle::{Decision, decide, pending};

    #[test]
    fn synthetic_files_and_polling() {
        let tmp = tempfile::tempdir().unwrap();
        let artifact = tmp.path().join("conv");
        let transcript = tmp.path().join("transcript.jsonl");
        fs::create_dir_all(&artifact).unwrap();
        fs::write(
            &transcript,
            r#"{"type":"PLANNER_RESPONSE","content":"done"}"#,
        )
        .unwrap();
        assert_eq!(decide(&read_idle(&transcript, &artifact)), Decision::Idle);
        let messages = artifact.join(".system_generated/messages");
        fs::create_dir_all(messages.join("undelivered")).unwrap();
        fs::write(messages.join("undelivered/new"), "").unwrap();
        assert!(pending(&read_messages(&artifact)));
        fs::remove_file(messages.join("undelivered/new")).unwrap();
        fs::write(messages.join("a.json"), r#"{"sender":"sub"}"#).unwrap();
        assert!(pending(&read_messages(&artifact)));
        fs::write(messages.join("read.json"), r#"{"a":true}"#).unwrap();
        let subagents = artifact.join(".system_generated/subagents");
        fs::create_dir_all(&subagents).unwrap();
        fs::write(subagents.join("sub.json"), r#"{"conversationId":"sub"}"#).unwrap();
        assert_eq!(decide(&read_idle(&transcript, &artifact)), Decision::Idle);
        fs::write(subagents.join("sub.json"), "{").unwrap();
        assert!(matches!(
            decide(&read_idle(&transcript, &artifact)),
            Decision::NotIdle(_)
        ));
        fs::remove_file(transcript).unwrap();
        assert!(matches!(
            decide(&read_idle(&tmp.path().join("missing"), &artifact)),
            Decision::NotIdle(_)
        ));
    }
}
