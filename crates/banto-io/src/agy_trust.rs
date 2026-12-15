//! Read agy workspace trust without changing its settings.

use crate::agy_home::AgyHome;

/// An unreadable file or an unrecognized shape is an unknown trust list.
pub fn trusted_workspace(home: &AgyHome, cwd: &str, windows: bool) -> Option<bool> {
    let settings = std::fs::read_to_string(home.root().join("settings.json")).ok()?;
    banto_core::agy_trust::trusted_workspace(&settings, cwd, windows)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_or_unreadable_settings_file_is_unknown() {
        let temp = tempfile::tempdir().unwrap();
        let home = AgyHome::new(temp.path().to_path_buf());
        assert_eq!(trusted_workspace(&home, "/foo", false), None);
        std::fs::write(
            temp.path().join("settings.json"),
            r#"{"trustedWorkspaces":["/foo"]}"#,
        )
        .unwrap();
        assert_eq!(trusted_workspace(&home, "/foo/bar", false), Some(true));
        assert_eq!(trusted_workspace(&home, "/foobar", false), Some(false));
    }
}
