//! Pure reading of agy's workspace trust list.

/// `None` means the settings could not establish a trust list.
pub fn trusted_workspace(settings: &str, cwd: &str, windows: bool) -> Option<bool> {
    let value: serde_json::Value = serde_json::from_str(settings).ok()?;
    let entries = value.get("trustedWorkspaces")?.as_array()?;
    let entries: Option<Vec<&str>> = entries.iter().map(|entry| entry.as_str()).collect();
    let entries = entries?;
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
            return entry.starts_with('/') && cwd_is_absolute;
        }
        cwd == parent
            || cwd
                .strip_prefix(&parent)
                .is_some_and(|rest| rest.starts_with('/'))
    }))
}

#[cfg(test)]
mod tests {
    use super::trusted_workspace;

    #[test]
    fn malformed_or_incomplete_settings_are_unknown() {
        for settings in [
            "",
            "{}",
            r#"{"trustedWorkspaces":null}"#,
            r#"{"trustedWorkspaces":["/a",4]}"#,
        ] {
            assert_eq!(trusted_workspace(settings, "/a", false), None);
        }
        assert_eq!(
            trusted_workspace(r#"{"trustedWorkspaces":[]}"#, "/a", false),
            Some(false)
        );
    }

    #[test]
    fn matches_only_whole_path_components() {
        let settings = r#"{"trustedWorkspaces":["/foo/"]}"#;
        assert_eq!(trusted_workspace(settings, "/foo", false), Some(true));
        assert_eq!(trusted_workspace(settings, "/foo/bar", false), Some(true));
        assert_eq!(trusted_workspace(settings, "/foobar", false), Some(false));
        assert_eq!(trusted_workspace(settings, "/Foo", false), Some(false));
        assert_eq!(
            trusted_workspace(r#"{"trustedWorkspaces":["/"]}"#, "/a", false),
            Some(true)
        );
    }

    #[test]
    fn windows_prefix_separators_and_case_are_normalized() {
        let settings = r#"{"trustedWorkspaces":["C:\\Foo\\"]}"#;
        assert_eq!(
            trusted_workspace(settings, r"\\?\c:\FOO\bar", true),
            Some(true)
        );
        assert_eq!(trusted_workspace(settings, r"c:\foobar", true), Some(false));
        assert_eq!(
            trusted_workspace(r#"{"trustedWorkspaces":["C:\\"]}"#, r"c:\a", true),
            Some(true)
        );
    }
}
