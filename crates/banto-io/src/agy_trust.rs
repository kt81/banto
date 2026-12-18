//! Read agy workspace trust without changing its settings.

use crate::agy_home::AgyHome;
use banto_core::agy_trust::TrustRule;

/// An unreadable file or an unrecognized shape is an unknown trust list.
pub fn trusted_workspace(home: &AgyHome, cwd: &str, rule: TrustRule) -> Option<bool> {
    let settings = std::fs::read_to_string(home.root().join("settings.json")).ok()?;
    banto_core::agy_trust::trusted_workspace(&settings, cwd, rule)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_or_unreadable_settings_file_is_unknown() {
        let temp = tempfile::tempdir().unwrap();
        let home = AgyHome::new(temp.path().to_path_buf());
        assert_eq!(trusted_workspace(&home, "/foo", TrustRule::Exact), None);
        std::fs::write(
            temp.path().join("settings.json"),
            r#"{"trustedWorkspaces":["/foo"]}"#,
        )
        .unwrap();
        assert_eq!(
            trusted_workspace(&home, "/foo", TrustRule::Exact),
            Some(true)
        );
        assert_eq!(
            trusted_workspace(&home, "/foo/bar", TrustRule::Exact),
            Some(false)
        );
        std::fs::write(
            temp.path().join("settings.json"),
            r#"{"trustedWorkspaces":["C:/foo"]}"#,
        )
        .unwrap();
        assert_eq!(
            trusted_workspace(&home, "C:/foo", TrustRule::Windows),
            Some(true)
        );
        assert_eq!(
            trusted_workspace(&home, "C:/foo/bar", TrustRule::Windows),
            Some(false)
        );
        assert_eq!(
            trusted_workspace(&home, "C:/foobar", TrustRule::Windows),
            Some(false)
        );
        // Read and shaped as a trust list, but no folder to compare: unknown.
        assert_eq!(trusted_workspace(&home, ".", TrustRule::Windows), None);
    }
}
