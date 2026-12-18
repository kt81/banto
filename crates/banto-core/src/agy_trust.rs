//! Pure reading of agy's workspace trust list.

/// How agy compares a working folder with `trustedWorkspaces`, which differs by
/// operating system. The shell picks one (`agy_trust_rule_here`); the core has no
/// `cfg`, so both arms are tested everywhere.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrustRule {
    /// Windows paths: a leading `\\?\` is dropped, `\` is read as `/`, a trailing
    /// separator is dropped and case is ignored, then the whole path is compared.
    /// A folder under a listed one is not covered: agy 1.6.0 on Windows 11 showed
    /// its trust screen for one under a listed parent (two cases, 2026-12-18; the
    /// first under the home folder, the second under a listed project folder).
    /// The case rule was not measured there; it is the reading banto started with,
    /// and a wrong one starts a Worker that agy then asks about.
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
/// UNC name with both a server and a share (`\\server\share`), and a `\\?\` (or `\\.\`)
/// prefix followed by a device name and a separator (`\\?\C:\`,
/// `\\?\Volume{GUID}\work`, `\\.\BootPartition\work`), or by `UNC` and a UNC name
/// (`\\?\UNC\server\share`), either separator throughout. A device name is any
/// word other than `.` and `..`, as in Microsoft's DOS device path format, so a volume or a boot
/// partition keeps the answer it had before absoluteness was checked. A prefix with
/// nothing after it, a device name with no separator (`\\?\C:`, `\\?\a`), and a
/// server with no share name no place. `C:a` is relative to that drive's current
/// folder and `/a` to the current drive, so neither counts. `Exact` takes a leading `/`.
pub fn is_absolute(cwd: &str, rule: TrustRule) -> bool {
    match rule {
        TrustRule::Exact => cwd.starts_with('/'),
        TrustRule::Windows => windows_absolute(cwd),
    }
}

fn windows_absolute(path: &str) -> bool {
    let separator = |c: char| c == '\\' || c == '/';
    let drive = |path: &str| {
        let bytes = path.as_bytes();
        bytes.len() >= 3
            && bytes[0].is_ascii_alphabetic()
            && bytes[1] == b':'
            && separator(char::from(bytes[2]))
    };
    // A server and a share, both named; what follows the share is any depth.
    let unc = |rest: &str| {
        let mut parts = rest.split(separator);
        parts.next().is_some_and(|server| !server.is_empty())
            && parts.next().is_some_and(|share| !share.is_empty())
    };
    if drive(path) {
        return true;
    }
    let mut chars = path.chars();
    if !(chars.next().is_some_and(separator) && chars.next().is_some_and(separator)) {
        return false;
    }
    // Both leading characters are separators, so one byte each.
    let rest = &path[2..];
    let mut prefix = rest.chars();
    if prefix.next().is_some_and(|c| c == '?' || c == '.') && prefix.next().is_some_and(separator) {
        let inner = &rest[2..];
        let mut parts = inner.splitn(2, separator);
        let word = parts.next().unwrap_or("");
        // No separator after the word: nothing is named under the prefix.
        let Some(after) = parts.next() else {
            return false;
        };
        // `UNC` is the one word whose rest has a shape of its own.
        if word.eq_ignore_ascii_case("UNC") {
            return unc(after);
        }
        // `C:`, `Volume{GUID}`, `BootPartition`: a device name and its root.
        // Microsoft's format allows no relative component in front of it.
        return !matches!(word, "" | "." | "..");
    }
    unc(rest)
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
        // Only the `Exact` rule has a `/` root: a Windows path always names a
        // drive or a share, so no Windows `cwd` is empty once normalized.
        if parent.is_empty() {
            return !windows && entry.starts_with('/') && cwd_is_absolute && cwd.is_empty();
        }
        cwd == parent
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
    fn windows_trusts_the_listed_folder_and_no_folder_under_it() {
        let settings = r#"{"trustedWorkspaces":["C:/foo/"]}"#;
        let said = |cwd| trusted_workspace(settings, cwd, TrustRule::Windows);
        assert_eq!(said("C:/foo"), Some(true));
        assert_eq!(said("C:/foo/"), Some(true));
        // Measured with agy 1.6.0 on Windows 11 (2026-12-18): a folder under a
        // listed one got the trust screen, whether the listed one was a home
        // folder or a project folder.
        assert_eq!(said("C:/foo/bar"), Some(false));
        assert_eq!(said("C:/foo/bar/baz"), Some(false));
        assert_eq!(said("C:/foobar"), Some(false));
        // A drive root listed is the root itself and nothing on the drive.
        let root = r#"{"trustedWorkspaces":["C:/"]}"#;
        assert_eq!(
            trusted_workspace(root, "C:/", TrustRule::Windows),
            Some(true)
        );
        assert_eq!(
            trusted_workspace(root, "C:/a", TrustRule::Windows),
            Some(false)
        );
        // A `/` entry is no Windows place, and covers neither a share nor a drive.
        let slash = r#"{"trustedWorkspaces":["/","\\"]}"#;
        for cwd in ["C:/a", r"\\server\share", "//server/share"] {
            assert_eq!(
                trusted_workspace(slash, cwd, TrustRule::Windows),
                Some(false),
                "{cwd:?}"
            );
        }
    }

    #[test]
    fn windows_prefix_separators_and_case_are_normalized() {
        let settings = r#"{"trustedWorkspaces":["C:\\Foo\\"]}"#;
        let said = |cwd| trusted_workspace(settings, cwd, TrustRule::Windows);
        // Spelled with the prefix, another case and either separator, it is the
        // listed folder; one component more is not.
        assert_eq!(said(r"\\?\c:\FOO"), Some(true));
        assert_eq!(said(r"\\?\c:\FOO\"), Some(true));
        assert_eq!(said("c:/foo"), Some(true));
        assert_eq!(said(r"\\?\c:\FOO\bar"), Some(false));
        assert_eq!(said(r"c:\foobar"), Some(false));
        // The listed entry is read the same way: prefix, case and separators.
        let listed = r#"{"trustedWorkspaces":["\\\\?\\C:\\Foo\\Bar"]}"#;
        assert_eq!(
            trusted_workspace(listed, "c:/foo/bar/", TrustRule::Windows),
            Some(true)
        );
        assert_eq!(
            trusted_workspace(
                r#"{"trustedWorkspaces":["C:\\"]}"#,
                r"c:\a",
                TrustRule::Windows
            ),
            Some(false)
        );
    }

    #[test]
    fn windows_answers_every_absolute_form_by_the_whole_path() {
        let settings = r#"{"trustedWorkspaces":["C:\\Foo\\","\\\\server\\share"]}"#;
        let said = |cwd| trusted_workspace(settings, cwd, TrustRule::Windows);
        assert_eq!(said(r"C:\foo"), Some(true));
        assert_eq!(said("C:/foo/bar"), Some(false));
        assert_eq!(said(r"\\?\C:\foo"), Some(true));
        assert_eq!(said(r"\\server\share"), Some(true));
        assert_eq!(said(r"\\server\share\sub"), Some(false));
        assert_eq!(said(r"D:\foo"), Some(false));
        assert_eq!(said(r"\\?\D:\foo"), Some(false));
        assert_eq!(said(r"\\server\other"), Some(false));
    }

    #[test]
    fn windows_answers_a_device_path_that_names_no_drive_as_before() {
        let volume = r"\\?\Volume{01234567-89ab-cdef-0123-456789abcdef}\work";
        let dotted = r"\\.\Volume{01234567-89ab-cdef-0123-456789abcdef}\work";
        let boot = r"\\.\BootPartition\work";
        // Listed with the spelling agy was given: trusted. The list is compared
        // after `\\?\` is dropped and `\` is read as `/`, so a `\\.\` spelling
        // matches only itself.
        for cwd in [volume, dotted, boot] {
            let settings = serde_json::json!({ "trustedWorkspaces": [cwd] }).to_string();
            assert_eq!(
                trusted_workspace(&settings, cwd, TrustRule::Windows),
                Some(true),
                "{cwd:?}"
            );
            // An empty list refuses it, where unknown would start the Worker.
            assert_eq!(
                trusted_workspace(r#"{"trustedWorkspaces":[]}"#, cwd, TrustRule::Windows),
                Some(false),
                "{cwd:?}"
            );
        }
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
        // Windows forms that look absolute and name no place: unknown, not refused.
        for cwd in [
            "//server",
            "///",
            r"\\?\",
            r"\\?\UNC\server",
            r"\\server\",
            // A relative component cannot stand where the device name does.
            r"\\?\.\work",
            r"\\?\..\work",
            r"\\.\..\work",
        ] {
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
            r"\\server\share\sub",
            r"\\?\D:/",
            r"\\.\C:\",
            r"\\?\UNC\server\share",
            r"\\?\unc/server/share/x",
            // DOS device paths whose device is not a drive letter or UNC.
            r"\\?\Volume{01234567-89ab-cdef-0123-456789abcdef}\work",
            r"\\.\Volume{01234567-89ab-cdef-0123-456789abcdef}\work",
            r"\\.\BootPartition\work",
            r"\\?\Volume{01234567-89ab-cdef-0123-456789abcdef}\",
            r"\\?\a/",
        ] {
            assert!(yes(cwd, TrustRule::Windows), "{cwd:?}");
        }
        for cwd in [
            "",
            ".",
            "a",
            "/a",
            r"\a",
            "C:",
            "C:a",
            r"C:.\a",
            "1:/a",
            r"\\",
            "//",
            // A UNC name needs a server and a share; a prefix needs what it prefixes.
            "///",
            r"\\\",
            "//server",
            r"\\server",
            r"\\server\",
            "//server/",
            r"\\\share",
            r"\\?\",
            r"\\.\",
            r"\\?",
            r"\\?\C:",
            r"\\?\a",
            r"\\?\.\work",
            r"\\?\..\work",
            r"\\.\..\work",
            r"\\?\UNC",
            r"\\?\UNC\",
            r"\\?\UNC\server",
            r"\\?\UNC\server\",
            r"\\?\UNC\\share",
            r"\\?\\\",
        ] {
            assert!(!yes(cwd, TrustRule::Windows), "{cwd:?}");
        }
    }
}
