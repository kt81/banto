//! Pure reading of agy's workspace trust list.

/// How agy compares a working folder with `trustedWorkspaces`, which differs by
/// operating system. The shell picks one (`agy_trust_rule_here`); the core has no
/// `cfg`, so both arms are tested everywhere.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrustRule {
    /// Windows paths: a leading `\\?\` is dropped, `\` is read as `/`, case is
    /// ignored, and a listed folder covers the folders under it. Neither the case
    /// rule nor the inheritance was measured on Windows; this is the reading
    /// banto started with, and a wrong one starts a Worker that agy then asks
    /// about.
    Windows,
    /// Whole-path, case-sensitive equality, which is what agy 1.5.32 was measured
    /// to do on macOS: a folder under a listed one still got the trust screen. A
    /// trailing `/` is dropped on both sides; whether agy does the same was not
    /// measured, and a wrong guess errs the same way.
    Exact,
}

/// `None` means the settings could not establish a trust list.
pub fn trusted_workspace(settings: &str, cwd: &str, rule: TrustRule) -> Option<bool> {
    let value: serde_json::Value = serde_json::from_str(settings).ok()?;
    let entries = value.get("trustedWorkspaces")?.as_array()?;
    let entries: Option<Vec<&str>> = entries.iter().map(|entry| entry.as_str()).collect();
    let entries = entries?;
    let windows = rule == TrustRule::Windows;
    let normalize = |path: &str| {
        let path = if windows {
            path.strip_prefix(r"\\?\").unwrap_or(path)
        } else {
            path
        };
        let path = if windows {
            path.replace('\\', "/")
        } else {
            path.to_string()
        };
        let path = path.trim_end_matches('/');
        if windows {
            path.to_lowercase()
        } else {
            path.to_string()
        }
    };
    let cwd_is_absolute = cwd.starts_with('/');
    let cwd = normalize(cwd);
    Some(entries.iter().any(|entry| {
        let parent = normalize(entry);
        // Keep the root directory meaningful after removing its trailing slash.
        if parent.is_empty() {
            return entry.starts_with('/') && cwd_is_absolute && (windows || cwd.is_empty());
        }
        cwd == parent
            || (windows
                && cwd
                    .strip_prefix(&parent)
                    .is_some_and(|rest| rest.starts_with('/')))
    }))
}

#[cfg(test)]
mod tests {
    use super::{TrustRule, trusted_workspace};

    #[test]
    fn malformed_or_incomplete_settings_are_unknown() {
        for settings in [
            "",
            "{}",
            r#"{"trustedWorkspaces":null}"#,
            r#"{"trustedWorkspaces":["/a",4]}"#,
        ] {
            for rule in [TrustRule::Windows, TrustRule::Exact] {
                assert_eq!(trusted_workspace(settings, "/a", rule), None);
            }
        }
        assert_eq!(
            trusted_workspace(r#"{"trustedWorkspaces":[]}"#, "/a", TrustRule::Exact),
            Some(false)
        );
    }

    #[test]
    fn exact_matches_the_whole_path_and_nothing_under_it() {
        let settings = r#"{"trustedWorkspaces":["/foo/"]}"#;
        let said = |cwd| trusted_workspace(settings, cwd, TrustRule::Exact);
        assert_eq!(said("/foo"), Some(true));
        assert_eq!(said("/foo/"), Some(true));
        // Measured with agy 1.5.32 on macOS: a folder under a listed one asked.
        assert_eq!(said("/foo/bar"), Some(false));
        assert_eq!(said("/foobar"), Some(false));
        // And a listed folder's own case is the one that counts.
        assert_eq!(said("/Foo"), Some(false));
        assert_eq!(said("/FOO"), Some(false));
        assert_eq!(said("/"), Some(false));
        assert_eq!(said(""), Some(false));
        let settings = r#"{"trustedWorkspaces":["/Foo"]}"#;
        assert_eq!(
            trusted_workspace(settings, "/foo", TrustRule::Exact),
            Some(false)
        );
        assert_eq!(
            trusted_workspace(settings, "/Foo/", TrustRule::Exact),
            Some(true)
        );
    }

    #[test]
    fn exact_reads_the_root_folder_as_itself_only() {
        let settings = r#"{"trustedWorkspaces":["/"]}"#;
        assert_eq!(
            trusted_workspace(settings, "/", TrustRule::Exact),
            Some(true)
        );
        assert_eq!(
            trusted_workspace(settings, "/a", TrustRule::Exact),
            Some(false)
        );
        // An empty entry is no folder, and no relative one is matched by it.
        assert_eq!(
            trusted_workspace(r#"{"trustedWorkspaces":[""]}"#, "", TrustRule::Exact),
            Some(false)
        );
    }

    #[test]
    fn windows_covers_whole_path_components_under_a_listed_folder() {
        let settings = r#"{"trustedWorkspaces":["/foo/"]}"#;
        let said = |cwd| trusted_workspace(settings, cwd, TrustRule::Windows);
        assert_eq!(said("/foo"), Some(true));
        assert_eq!(said("/foo/bar"), Some(true));
        assert_eq!(said("/foobar"), Some(false));
        assert_eq!(
            trusted_workspace(r#"{"trustedWorkspaces":["/"]}"#, "/a", TrustRule::Windows),
            Some(true)
        );
    }

    #[test]
    fn windows_prefix_separators_and_case_are_normalized() {
        let settings = r#"{"trustedWorkspaces":["C:\\Foo\\"]}"#;
        assert_eq!(
            trusted_workspace(settings, r"\\?\c:\FOO\bar", TrustRule::Windows),
            Some(true)
        );
        assert_eq!(
            trusted_workspace(settings, r"c:\foobar", TrustRule::Windows),
            Some(false)
        );
        assert_eq!(
            trusted_workspace(
                r#"{"trustedWorkspaces":["C:\\"]}"#,
                r"c:\a",
                TrustRule::Windows
            ),
            Some(true)
        );
    }
}
