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

/// Whether `cwd` names one place no matter where banto stands, by the spelling of
/// `rule`. Decided on the string and not with `Path::is_absolute`, which answers
/// for the host: this runs in tests on every operating system, and a Windows
/// reading of `C:\a` on a Unix host would be `false`.
///
/// `Windows` takes a drive letter and `:` followed by a separator (`C:\`, `C:/`), a
/// `\\?\` prefix, and a UNC name (`\\server\share`), either separator. `C:a` is
/// relative to that drive's current folder and `/a` to the current drive, so neither
/// counts. `Exact` takes a leading `/`.
pub fn is_absolute(cwd: &str, rule: TrustRule) -> bool {
    match rule {
        TrustRule::Exact => cwd.starts_with('/'),
        TrustRule::Windows => {
            let bytes = cwd.as_bytes();
            let separator = |b: &u8| matches!(b, b'\\' | b'/');
            let drive = bytes.len() >= 3
                && bytes[0].is_ascii_alphabetic()
                && bytes[1] == b':'
                && separator(&bytes[2]);
            // Both `\\?\` and `\\server\share` open with two separators.
            let double = bytes.len() >= 3 && separator(&bytes[0]) && separator(&bytes[1]);
            drive || double
        }
    }
}

/// `None` means the settings could not establish a trust list, or that `cwd` is
/// not an absolute path: a folder that is not known cannot be compared, and the
/// caller starts the Worker as it does for any other unknown.
pub fn trusted_workspace(settings: &str, cwd: &str, rule: TrustRule) -> Option<bool> {
    let value: serde_json::Value = serde_json::from_str(settings).ok()?;
    let entries = value.get("trustedWorkspaces")?.as_array()?;
    let entries: Option<Vec<&str>> = entries.iter().map(|entry| entry.as_str()).collect();
    let entries = entries?;
    if !is_absolute(cwd, rule) {
        return None;
    }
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
    use super::{TrustRule, is_absolute, trusted_workspace};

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
        // No folder at all is not a folder to compare.
        assert_eq!(said(""), None);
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
        // An empty entry is no folder, and no relative cwd is matched by it.
        assert_eq!(
            trusted_workspace(r#"{"trustedWorkspaces":[""]}"#, "", TrustRule::Exact),
            None
        );
        assert_eq!(
            trusted_workspace(r#"{"trustedWorkspaces":[""]}"#, "/a", TrustRule::Exact),
            Some(false)
        );
    }

    #[test]
    fn windows_covers_whole_path_components_under_a_listed_folder() {
        let settings = r#"{"trustedWorkspaces":["C:/foo/"]}"#;
        let said = |cwd| trusted_workspace(settings, cwd, TrustRule::Windows);
        assert_eq!(said("C:/foo"), Some(true));
        assert_eq!(said("C:/foo/bar"), Some(true));
        assert_eq!(said("C:/foobar"), Some(false));
        assert_eq!(
            trusted_workspace(
                r#"{"trustedWorkspaces":["C:/"]}"#,
                "C:/a",
                TrustRule::Windows
            ),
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

    #[test]
    fn windows_answers_every_absolute_form_as_before() {
        let settings = r#"{"trustedWorkspaces":["C:\\Foo\\","\\\\server\\share"]}"#;
        let said = |cwd| trusted_workspace(settings, cwd, TrustRule::Windows);
        assert_eq!(said(r"C:\foo"), Some(true));
        assert_eq!(said("C:/foo/bar"), Some(true));
        assert_eq!(said(r"\\?\C:\foo"), Some(true));
        assert_eq!(said(r"\\server\share"), Some(true));
        assert_eq!(said(r"\\server\share\sub"), Some(true));
        assert_eq!(said(r"D:\foo"), Some(false));
        assert_eq!(said(r"\\?\D:\foo"), Some(false));
        assert_eq!(said(r"\\server\other"), Some(false));
    }

    #[test]
    fn a_cwd_that_is_not_absolute_is_unknown_under_both_rules() {
        // A list that would cover it if "." were a place: neither rule may
        // answer for a folder it cannot name.
        let settings = r#"{"trustedWorkspaces":[".","","/","C:\\","/a"]}"#;
        for rule in [TrustRule::Exact, TrustRule::Windows] {
            for cwd in [".", "..", "", "a", "a/b", "./a", r".\a", "~"] {
                assert_eq!(trusted_workspace(settings, cwd, rule), None, "{cwd:?}");
            }
        }
        // Each rule's own relative forms: a path rooted at the current drive,
        // and a path relative to a drive's current folder.
        for cwd in ["/a", "C:a", "C:", r"\a"] {
            assert_eq!(
                trusted_workspace(settings, cwd, TrustRule::Windows),
                None,
                "{cwd:?}"
            );
        }
        // A Windows absolute path is no place on the other rule.
        for cwd in [r"C:\a", "C:/a", r"\\server\share"] {
            assert_eq!(
                trusted_workspace(settings, cwd, TrustRule::Exact),
                None,
                "{cwd:?}"
            );
        }
        // The settings still decide first: unreadable stays unknown, as before.
        assert_eq!(trusted_workspace("", ".", TrustRule::Exact), None);
    }

    #[test]
    fn absoluteness_is_read_from_the_string_by_each_rule() {
        let yes = |cwd, rule| is_absolute(cwd, rule);
        assert!(yes("/", TrustRule::Exact));
        assert!(yes("/a/b", TrustRule::Exact));
        assert!(!yes("a", TrustRule::Exact));
        assert!(!yes("", TrustRule::Exact));
        for cwd in [
            r"C:\",
            "c:/",
            r"C:\a",
            "Z:/a/b",
            r"\\?\C:\a",
            r"\\server\share",
            "//server/share",
        ] {
            assert!(yes(cwd, TrustRule::Windows), "{cwd:?}");
        }
        for cwd in [
            "", ".", "a", "/a", r"\a", "C:", "C:a", r"C:.\a", "1:/a", r"\\", "//",
        ] {
            assert!(!yes(cwd, TrustRule::Windows), "{cwd:?}");
        }
    }
}
