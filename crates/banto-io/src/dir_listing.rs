//! The subdirectories of one directory, for the new-session dialog's Tab
//! (`Cmd::ListNewSessionDirs`). The disk read of what
//! `banto_core::path_completion` then narrows and completes.

use std::path::Path;

/// The names of `dir`'s subdirectories, in the order the disk gives them and
/// unfiltered. An unreadable or missing `dir` is an empty list: completion has
/// nothing to offer there, and the operator's Enter reports a path that is not a
/// directory in its own words.
///
/// A directory entry says what it is without a stat of its own
/// (`DirEntry::file_type`), so a folder of thousands costs one read. Only a
/// symlink or a junction is stat'ed, to learn whether it leads to a directory;
/// one that leads nowhere is left out, as is a name that is not UTF-8, which the
/// typed text could not spell.
pub fn subdirectory_names(dir: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            let kind = entry.file_type().ok()?;
            let is_dir = if kind.is_symlink() {
                std::fs::metadata(entry.path()).is_ok_and(|meta| meta.is_dir())
            } else {
                kind.is_dir()
            };
            is_dir.then_some(name)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sorted(mut names: Vec<String>) -> Vec<String> {
        names.sort();
        names
    }

    #[test]
    fn lists_directories_and_leaves_files_out() {
        let root = tempfile::tempdir().unwrap();
        std::fs::create_dir(root.path().join("alpha")).unwrap();
        std::fs::create_dir(root.path().join("Beta Dir")).unwrap();
        std::fs::write(root.path().join("file.txt"), b"x").unwrap();
        assert_eq!(
            sorted(subdirectory_names(root.path())),
            vec!["Beta Dir".to_string(), "alpha".to_string()]
        );
    }

    #[test]
    fn a_missing_or_unreadable_directory_lists_nothing() {
        let root = tempfile::tempdir().unwrap();
        assert!(subdirectory_names(&root.path().join("nope")).is_empty());
        // A file is not a directory either.
        std::fs::write(root.path().join("f"), b"x").unwrap();
        assert!(subdirectory_names(&root.path().join("f")).is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn a_symlink_counts_only_when_it_leads_to_a_directory() {
        use std::os::unix::fs::symlink;
        let root = tempfile::tempdir().unwrap();
        std::fs::create_dir(root.path().join("real")).unwrap();
        std::fs::write(root.path().join("file"), b"x").unwrap();
        symlink(root.path().join("real"), root.path().join("to_dir")).unwrap();
        symlink(root.path().join("file"), root.path().join("to_file")).unwrap();
        symlink(root.path().join("gone"), root.path().join("dangling")).unwrap();
        assert_eq!(
            sorted(subdirectory_names(root.path())),
            vec!["real".to_string(), "to_dir".to_string()]
        );
    }

    /// Linux only: APFS refuses to create a name that is not UTF-8 (EILSEQ,
    /// "Illegal byte sequence", on CI's macos-latest), so there the case
    /// cannot be built.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_name_that_is_not_utf8_is_left_out() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;
        let root = tempfile::tempdir().unwrap();
        std::fs::create_dir(root.path().join("ok")).unwrap();
        std::fs::create_dir(root.path().join(OsStr::from_bytes(b"bad-\xff"))).unwrap();
        assert_eq!(subdirectory_names(root.path()), vec!["ok".to_string()]);
    }

    /// A junction is what `mklink /J` makes and needs no privilege, unlike a
    /// symlink on Windows, so it is the case that can be built everywhere the
    /// test runs.
    #[cfg(windows)]
    #[test]
    fn a_junction_counts_when_it_leads_to_a_directory() {
        let root = tempfile::tempdir().unwrap();
        let real = root.path().join("real");
        std::fs::create_dir(&real).unwrap();
        let junction = root.path().join("junction");
        let made = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&junction)
            .arg(&real)
            .output()
            .unwrap();
        assert!(
            made.status.success(),
            "mklink /J failed: {}",
            String::from_utf8_lossy(&made.stdout)
        );
        assert_eq!(
            sorted(subdirectory_names(root.path())),
            vec!["junction".to_string(), "real".to_string()]
        );
        // Once its target is gone the junction leads nowhere.
        std::fs::remove_dir(&real).unwrap();
        assert_eq!(
            subdirectory_names(root.path()),
            Vec::<String>::new(),
            "a junction whose target is gone must not be offered"
        );
    }
}
