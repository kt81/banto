//! The new-session dialog's path rules: which typed text is a path rather than a
//! word to search the history for, how `~` is read, and what Tab does with the
//! directories found on disk. All of it is text in, text out: the listing itself
//! is `Cmd::ListNewSessionDirs`' (`docs/DISCIPLINE.md` §3), and the platform enters
//! only as a [`PathRules`] value, so the Windows half and the Unix half are both
//! tested on every host (`CLAUDE.md` invariant 5).

use std::path::{Path, PathBuf};

/// What counts as a separator and as the start of an absolute path, as data.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PathRules {
    /// Every character the platform reads as a separator.
    pub separators: &'static [char],
    /// The one written when text has to add a separator and none was typed.
    pub main_separator: char,
    /// Whether `X:\`, `X:/` and `\\` start an absolute path. Where it is false the
    /// only absolute start is a leading separator, as on Unix.
    pub windows_roots: bool,
}

impl PathRules {
    pub const WINDOWS: Self = Self {
        separators: &['\\', '/'],
        main_separator: '\\',
        windows_roots: true,
    };
    pub const UNIX: Self = Self {
        separators: &['/'],
        main_separator: '/',
        windows_roots: false,
    };
    /// The rules of the platform this build runs on.
    pub const NATIVE: Self = if cfg!(windows) {
        Self::WINDOWS
    } else {
        Self::UNIX
    };

    pub fn is_separator(self, c: char) -> bool {
        self.separators.contains(&c)
    }
}

/// What follows the `~` when `input` is `~` alone or `~` and a separator, which is
/// where a home directory is spelled. `~user` is not: this has no way to look one
/// up, and a leading `~` that is not the home is left as typed.
fn tilde_rest(input: &str, rules: PathRules) -> Option<&str> {
    let rest = input.strip_prefix('~')?;
    match rest.chars().next() {
        None => Some(""),
        Some(c) if rules.is_separator(c) => Some(&rest[c.len_utf8()..]),
        Some(_) => None,
    }
}

/// Whether the typed text is a path, as opposed to a word to look for among the
/// directories already used. A path is `~` alone, `~` and a separator, or an
/// absolute path. Text that merely contains a separator is not: `src\app` is as
/// likely a piece of a remembered directory's name, and a bare `X:` or a single
/// leading `\` on Windows is a half-typed root, not a place.
pub fn is_path_like(input: &str, rules: PathRules) -> bool {
    if tilde_rest(input, rules).is_some() {
        return true;
    }
    let mut chars = input.chars();
    let first = chars.next();
    let second = chars.next();
    if !rules.windows_roots {
        return first.is_some_and(|c| rules.is_separator(c));
    }
    let drive = match (first, second, chars.next()) {
        (Some(letter), Some(':'), Some(sep)) => {
            letter.is_ascii_alphabetic() && rules.is_separator(sep)
        }
        _ => false,
    };
    drive || (first == Some('\\') && second == Some('\\'))
}

/// What [`expand_home`] found in a path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HomeExpansion {
    /// Not a home spelling: `~user`, `~x`, or no `~` at all. The caller keeps
    /// the text as written.
    NotHome,
    /// `~` alone or `~` and a separator, read as the home directory.
    Expanded(PathBuf),
    /// A home spelling with no home directory to read it as. Keeping it would
    /// name a directory really called `~`, a different place from the one meant,
    /// so what refusing it looks like is the caller's to decide.
    HomeUnknown,
}

/// `input` with a leading `~` or `~` and a separator replaced by `home`. The rest
/// is joined after its leading separators are trimmed, so `~//x` is `<home>/x`
/// and never the `/x` that `join` makes of an absolute rest. Nothing else is
/// touched: no separator is respelled and nothing is collapsed, so a path
/// written one way stays that way (the collapsing is [`resolve`]'s).
pub fn expand_home(input: &str, home: Option<&Path>, rules: PathRules) -> HomeExpansion {
    let Some(rest) = tilde_rest(input, rules) else {
        return HomeExpansion::NotHome;
    };
    let Some(home) = home else {
        return HomeExpansion::HomeUnknown;
    };
    let rest = rest.trim_start_matches(|c| rules.is_separator(c));
    HomeExpansion::Expanded(if rest.is_empty() {
        home.to_path_buf()
    } else {
        home.join(rest)
    })
}

/// The directory `input` names: `~` read as `home` where it is spelled as one
/// ([`expand_home`]), then written back through [`Path::components`], which drops
/// repeated and trailing separators and the `.` segments, so `C:/a\\b/` and
/// `C:\a\b` are the same value and the one string every later comparison and
/// title uses.
///
/// The separator rules of the *host* decide how `components` reads the rest;
/// `rules` only decides where `~` is a home. With no home known, `~` stays as
/// typed and the directory check reports it as the missing directory it is.
pub fn resolve(input: &str, home: Option<&Path>, rules: PathRules) -> PathBuf {
    let expanded = match expand_home(input, home, rules) {
        HomeExpansion::Expanded(path) => path,
        HomeExpansion::NotHome | HomeExpansion::HomeUnknown => PathBuf::from(input),
    };
    expanded.components().collect()
}

/// `input` cut after its last separator: the directory part as typed (separator
/// included, so it can be put back in front of a completion unchanged) and the
/// fragment of the last component. `~` alone is read as `~` and a separator, so
/// that completing it lists the home directory.
pub fn split_input(input: &str, rules: PathRules) -> (String, &str) {
    if input == "~" {
        return (format!("~{}", rules.main_separator), "");
    }
    match input.rfind(|c| rules.is_separator(c)) {
        Some(i) => {
            let end = i + input[i..].chars().next().map_or(1, char::len_utf8);
            (input[..end].to_string(), &input[end..])
        }
        None => (String::new(), input),
    }
}

/// The directory to list for a typed directory part, or `None` when there is
/// nothing to ask the disk. An empty part is the working directory, which is also
/// what a relative path is launched from. A Windows `\\` with no host yet is not a
/// directory: listing it would go looking for one on the network. A single
/// leading separator is the root of the current drive, which is one.
pub fn listing_dir(typed_dir: &str, home: Option<&Path>, rules: PathRules) -> Option<PathBuf> {
    if typed_dir.is_empty() {
        return Some(PathBuf::from("."));
    }
    let separators_only = typed_dir.chars().all(|c| rules.is_separator(c));
    if rules.windows_roots && separators_only && typed_dir.chars().count() >= 2 {
        return None;
    }
    Some(resolve(typed_dir, home, rules))
}

/// The separator to write after a completed directory: the one the operator
/// already used in the typed directory part, else the platform's main one.
pub fn separator_for(typed_dir: &str, rules: PathRules) -> char {
    typed_dir
        .chars()
        .rev()
        .find(|&c| rules.is_separator(c))
        .unwrap_or(rules.main_separator)
}

/// `text` as a directory the operator can keep typing into: with `separator`
/// after it unless it already ends in one (a remembered `/` or `C:\` must not
/// become `//`).
pub fn with_trailing_separator(text: &str, separator: char, rules: PathRules) -> String {
    if text
        .chars()
        .next_back()
        .is_some_and(|c| rules.is_separator(c))
    {
        text.to_string()
    } else {
        format!("{text}{separator}")
    }
}

fn same_char(a: char, b: char) -> bool {
    a == b || a.to_lowercase().eq(b.to_lowercase())
}

fn starts_with_ignoring_case(name: &str, fragment: &str) -> bool {
    let mut name = name.chars();
    fragment
        .chars()
        .all(|f| name.next().is_some_and(|c| same_char(c, f)))
}

/// The names that begin with `fragment`, ignoring case, in a stable order (case
/// folded, then as spelled): the listing arrives in whatever order the disk
/// keeps it, and the first match below supplies the spelling a completion writes.
pub fn narrow(names: &[String], fragment: &str) -> Vec<String> {
    let mut matches: Vec<String> = names
        .iter()
        .filter(|name| starts_with_ignoring_case(name, fragment))
        .cloned()
        .collect();
    matches.sort_by(|a, b| {
        a.to_lowercase()
            .cmp(&b.to_lowercase())
            .then_with(|| a.cmp(b))
    });
    matches
}

/// What Tab writes for the last component, given the `matches` for it (from
/// [`narrow`], so already ordered): the longest prefix they share, in the first
/// match's spelling, or with exactly one match that name and a trailing
/// separator, so the next component can be started at once. `None` when the
/// shared prefix is no longer than what is typed, which leaves the input alone and
/// the match list on screen to choose from.
///
/// This is the one place that decides what Tab does with matches. Cycling through
/// them, as PowerShell does, replaces this function and nothing around it.
pub fn tab_completion(fragment: &str, matches: &[String], separator: char) -> Option<String> {
    let first = matches.first()?;
    if matches.len() == 1 {
        return Some(format!("{first}{separator}"));
    }
    let shared = matches[1..]
        .iter()
        .fold(first.chars().count(), |len, other| {
            let common = first
                .chars()
                .zip(other.chars())
                .take_while(|&(a, b)| same_char(a, b))
                .count();
            len.min(common)
        });
    (shared > fragment.chars().count()).then(|| first.chars().take(shared).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIN: PathRules = PathRules::WINDOWS;
    const UNIX: PathRules = PathRules::UNIX;

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    // --- is_path_like ---------------------------------------------------------

    #[test]
    fn a_tilde_alone_or_with_a_separator_is_a_path_on_both_platforms() {
        for rules in [WIN, UNIX] {
            assert!(is_path_like("~", rules));
            assert!(is_path_like("~/", rules));
            assert!(is_path_like("~/work", rules));
        }
        assert!(is_path_like("~\\work", WIN));
        // `\` is an ordinary character in a Unix file name.
        assert!(!is_path_like("~\\work", UNIX));
    }

    #[test]
    fn a_tilde_that_is_not_the_home_is_not_a_path() {
        for rules in [WIN, UNIX] {
            assert!(!is_path_like("~user", rules));
            assert!(!is_path_like("~user/x", rules));
            assert!(!is_path_like("a~", rules));
        }
    }

    #[test]
    fn windows_roots_are_a_drive_with_a_separator_or_two_backslashes() {
        for text in [
            "C:\\",
            "c:/",
            "C:\\Users",
            "D:/x",
            "\\\\host\\share",
            "\\\\",
        ] {
            assert!(is_path_like(text, WIN), "{text} should be a path");
        }
    }

    #[test]
    fn half_typed_windows_roots_stay_words() {
        for text in [
            "C:", "C", "\\", "/", "\\x", "/x", "//host", "1:\\", ":\\", "",
        ] {
            assert!(!is_path_like(text, WIN), "{text:?} should be a word");
        }
    }

    #[test]
    fn a_drive_letter_is_only_a_root_where_the_platform_has_them() {
        assert!(!is_path_like("C:\\", UNIX));
        assert!(!is_path_like("\\\\host", UNIX));
    }

    #[test]
    fn on_unix_only_a_leading_slash_makes_an_absolute_path() {
        assert!(is_path_like("/", UNIX));
        assert!(is_path_like("/work/x", UNIX));
        assert!(!is_path_like("work/x", UNIX));
        assert!(!is_path_like("", UNIX));
    }

    #[test]
    fn containing_a_separator_is_not_enough() {
        for rules in [WIN, UNIX] {
            assert!(!is_path_like("src/app", rules));
            assert!(!is_path_like("src/", rules));
            assert!(!is_path_like("../x", rules));
        }
        assert!(!is_path_like("src\\app", WIN));
    }

    // --- resolve --------------------------------------------------------------

    #[test]
    fn tilde_is_read_as_the_home_only_where_it_is_spelled_as_one() {
        let home = Path::new("/h/me");
        let join = |rest: &str| Path::new("/h/me").join(rest);
        assert_eq!(resolve("~", Some(home), UNIX), PathBuf::from("/h/me"));
        assert_eq!(resolve("~/", Some(home), UNIX), PathBuf::from("/h/me"));
        assert_eq!(resolve("~/a/b", Some(home), UNIX), join("a/b"));
        // A second separator must not turn the rest into an absolute path
        // that replaces the home.
        assert_eq!(resolve("~//a", Some(home), UNIX), join("a"));
        assert_eq!(resolve("~\\a", Some(home), WIN), join("a"));
        assert_eq!(resolve("~/a", Some(home), WIN), join("a"));
        // Not a home: left as typed.
        assert_eq!(resolve("~me/a", Some(home), UNIX), PathBuf::from("~me/a"));
        assert_eq!(resolve("a/~", Some(home), UNIX), PathBuf::from("a/~"));
        // `\` is no separator on Unix, so `~\a` is a name and not the home.
        assert_eq!(resolve("~\\a", Some(home), UNIX), PathBuf::from("~\\a"));
    }

    #[test]
    fn expand_home_says_which_of_three_a_path_is_and_respells_nothing() {
        let home = Path::new("/h/me");
        let expanded = |text: &str, rules| match expand_home(text, Some(home), rules) {
            HomeExpansion::Expanded(path) => path,
            other => panic!("{text}: {other:?}"),
        };
        assert_eq!(expanded("~", UNIX), PathBuf::from("/h/me"));
        // The rest is joined as written: no collapsing, a trailing separator
        // kept. That is what `resolve` adds on top.
        assert_eq!(expanded("~/a//b/", UNIX), Path::new("/h/me").join("a//b/"));
        assert_eq!(expanded("~//a", UNIX), Path::new("/h/me").join("a"));
        assert_eq!(expanded("~\\a", WIN), Path::new("/h/me").join("a"));
        for text in ["~me/a", "a/~", "./~/a", "/x", "", "~\\a"] {
            let rules = if text == "~\\a" { UNIX } else { WIN };
            assert_eq!(expand_home(text, Some(home), rules), HomeExpansion::NotHome);
            assert_eq!(expand_home(text, None, rules), HomeExpansion::NotHome);
        }
        for text in ["~", "~/", "~/a"] {
            assert_eq!(expand_home(text, None, UNIX), HomeExpansion::HomeUnknown);
        }
    }

    #[test]
    fn with_no_home_known_a_tilde_stays_as_typed() {
        assert_eq!(resolve("~", None, UNIX), PathBuf::from("~"));
        assert_eq!(resolve("~/a", None, UNIX), PathBuf::from("~/a"));
    }

    /// `components` is the host's, so what it drops is pinned on each host with
    /// paths that host reads: this is a fact about std, measured here rather than
    /// assumed.
    #[cfg(unix)]
    #[test]
    fn resolving_drops_repeated_and_trailing_separators_and_dot_segments_on_unix() {
        assert_eq!(resolve("/a//b/", None, UNIX), PathBuf::from("/a/b"));
        assert_eq!(resolve("/a/./b", None, UNIX), PathBuf::from("/a/b"));
        assert_eq!(resolve("/", None, UNIX), PathBuf::from("/"));
        assert_eq!(
            resolve("~//a/", Some(Path::new("/h")), UNIX),
            PathBuf::from("/h/a")
        );
    }

    #[cfg(windows)]
    #[test]
    fn resolving_drops_mixed_and_trailing_separators_and_dot_segments_on_windows() {
        assert_eq!(resolve("C:/a\\b/", None, WIN), PathBuf::from("C:\\a\\b"));
        assert_eq!(
            resolve("C:\\a\\\\b\\", None, WIN),
            PathBuf::from("C:\\a\\b")
        );
        assert_eq!(resolve("C:\\a\\.\\b", None, WIN), PathBuf::from("C:\\a\\b"));
        assert_eq!(resolve("C:\\", None, WIN), PathBuf::from("C:\\"));
        assert_eq!(resolve("C:/", None, WIN), PathBuf::from("C:\\"));
        assert_eq!(
            resolve("\\\\host\\share\\x\\", None, WIN),
            PathBuf::from("\\\\host\\share\\x")
        );
        assert_eq!(
            resolve("~/a\\b/", Some(Path::new("C:\\Users\\me")), WIN),
            PathBuf::from("C:\\Users\\me\\a\\b")
        );
        assert_eq!(
            resolve("~", Some(Path::new("C:\\Users\\me\\")), WIN),
            PathBuf::from("C:\\Users\\me")
        );
    }

    // --- split_input / listing_dir -------------------------------------------

    #[test]
    fn the_directory_part_keeps_its_own_spelling() {
        assert_eq!(split_input("~\\Pro", WIN), ("~\\".to_string(), "Pro"));
        assert_eq!(
            split_input("C:/Users\\k", WIN),
            ("C:/Users\\".to_string(), "k")
        );
        assert_eq!(split_input("/work/", UNIX), ("/work/".to_string(), ""));
        assert_eq!(split_input("/w", UNIX), ("/".to_string(), "w"));
        assert_eq!(split_input("bant", UNIX), (String::new(), "bant"));
        // `\` is part of a name on Unix.
        assert_eq!(split_input("a\\b", UNIX), (String::new(), "a\\b"));
    }

    #[test]
    fn a_lone_tilde_lists_the_home_directory() {
        assert_eq!(split_input("~", UNIX), ("~/".to_string(), ""));
        assert_eq!(split_input("~", WIN), ("~\\".to_string(), ""));
    }

    #[test]
    fn the_listing_directory_is_resolved_and_empty_means_the_working_directory() {
        let home = Path::new("/h/me");
        assert_eq!(
            listing_dir("~/", Some(home), UNIX),
            Some(PathBuf::from("/h/me"))
        );
        assert_eq!(listing_dir("", None, UNIX), Some(PathBuf::from(".")));
        assert_eq!(listing_dir("/", None, UNIX), Some(PathBuf::from("/")));
    }

    #[test]
    fn a_windows_double_backslash_with_no_host_is_not_listed() {
        assert_eq!(listing_dir("\\\\", None, WIN), None);
        assert!(listing_dir("\\\\host\\", None, WIN).is_some());
        // One separator is the root of the current drive.
        assert!(listing_dir("\\", None, WIN).is_some());
        // On Unix `//` is the root, which is a directory.
        assert!(listing_dir("//", None, UNIX).is_some());
    }

    #[test]
    fn a_directory_gets_one_trailing_separator_and_never_two() {
        assert_eq!(with_trailing_separator("/a/b", '/', UNIX), "/a/b/");
        assert_eq!(with_trailing_separator("/", '/', UNIX), "/");
        assert_eq!(with_trailing_separator("C:\\a", '\\', WIN), "C:\\a\\");
        assert_eq!(with_trailing_separator("C:\\", '\\', WIN), "C:\\");
        // Either Windows separator already counts.
        assert_eq!(with_trailing_separator("C:/a/", '\\', WIN), "C:/a/");
        assert_eq!(with_trailing_separator("~", '/', UNIX), "~/");
    }

    #[test]
    fn the_separator_written_is_the_one_already_typed() {
        assert_eq!(separator_for("C:/Users\\", WIN), '\\');
        assert_eq!(separator_for("C:\\Users/", WIN), '/');
        assert_eq!(separator_for("", WIN), '\\');
        assert_eq!(separator_for("", UNIX), '/');
    }

    // --- narrow / tab_completion ---------------------------------------------

    #[test]
    fn narrowing_ignores_case_and_orders_the_matches() {
        let all = names(&["zeta", "Projects", "project-old", "other", "PROMPTS"]);
        assert_eq!(
            narrow(&all, "pro"),
            names(&["project-old", "Projects", "PROMPTS"])
        );
        assert_eq!(narrow(&all, "").len(), 5);
        assert!(narrow(&all, "x").is_empty());
    }

    #[test]
    fn one_match_is_completed_and_gets_a_separator() {
        let one = names(&["Projects"]);
        assert_eq!(
            tab_completion("pro", &one, '\\'),
            Some("Projects\\".to_string())
        );
        // Already spelled out in full: the separator is still progress.
        assert_eq!(
            tab_completion("Projects", &one, '/'),
            Some("Projects/".to_string())
        );
    }

    #[test]
    fn several_matches_complete_to_what_they_share_in_the_disk_spelling() {
        let two = names(&["Projects", "projects-old"]);
        assert_eq!(tab_completion("p", &two, '/'), Some("Projects".to_string()));
    }

    #[test]
    fn no_progress_leaves_the_input_alone() {
        let two = names(&["alpha", "beta"]);
        assert_eq!(tab_completion("", &two, '/'), None);
        let shared = names(&["Projects", "projects-old"]);
        assert_eq!(tab_completion("projects", &shared, '/'), None);
        assert_eq!(tab_completion("x", &[], '/'), None);
    }

    #[test]
    fn a_name_with_a_multibyte_character_is_cut_on_a_character() {
        let two = names(&["café-a", "café-b"]);
        assert_eq!(tab_completion("c", &two, '/'), Some("café-".to_string()));
    }
}
