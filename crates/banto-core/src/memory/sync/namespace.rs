//! The folder a project's memories are kept in, inside the repository.
//!
//! Machines find the same folder because they spell the same `origin`: the host
//! and the path, without anything that differs between clones of one repository
//! (user, password, port, `.git`, the scheme). The folder is a directory name on
//! whatever system later checks the repository out, so a name one of the three
//! systems cannot hold is refused on all of them.

use super::marker;
use crate::memory::id::is_windows_device_name;

/// The longest file name the common file systems hold.
const MAX_COMPONENT_BYTES: usize = 255;

/// The parts of a remote's address. `path` is as spelled.
struct Remote<'a> {
    host: &'a str,
    path: &'a str,
}

fn split(url: &str) -> Option<Remote<'_>> {
    if let Some((scheme, rest)) = url.split_once("://") {
        // `helper::scheme://…` hands the address to another program.
        if scheme.eq_ignore_ascii_case("file") || scheme.contains(':') {
            return None;
        }
        let (authority, path) = rest.split_once('/')?;
        let at = authority.rfind('@').map_or(0, |at| at + 1);
        let mut host = &authority[at..];
        if let Some((name, port)) = host.rsplit_once(':')
            && port.bytes().all(|byte| byte.is_ascii_digit())
        {
            host = name;
        }
        return Some(Remote { host, path });
    }
    // The scp form, `[user@]host:path`: the colon comes before any slash.
    let (front, path) = url.split_once(':')?;
    if front.contains(['/', '\\']) {
        return None;
    }
    let host = front.rsplit_once('@').map_or(front, |(_, host)| host);
    // One letter is a Windows drive. `helper::address` names no host either.
    if host.len() < 2 || path.starts_with(':') {
        return None;
    }
    Some(Remote { host, path })
}

/// `github.com/kt81/banto` for any way of writing that origin; `None` for a
/// local path, a `file:` address, or a name that could not be a folder.
pub fn from_origin(url: &str) -> Option<String> {
    let Remote { host, path } = split(url.trim())?;
    let path = path.trim_matches('/');
    let path = path
        .strip_suffix(".git")
        .unwrap_or(path)
        .trim_end_matches('/');
    if host.is_empty() || path.is_empty() {
        return None;
    }
    let namespace = format!("{}/{path}", host.to_ascii_lowercase());
    validate(&namespace).ok()?;
    Some(namespace)
}

/// Whether `namespace` can be the folder, with what is wrong if it cannot.
pub fn validate(namespace: &str) -> Result<(), String> {
    if namespace.is_empty() {
        return Err("it is empty".to_string());
    }
    for (at, part) in namespace.split('/').enumerate() {
        let wrong = |why: &str| Err(format!("its part {part:?} {why}"));
        if part.is_empty() {
            return Err("it has an empty part (a leading, trailing or double '/')".to_string());
        }
        if part.len() > MAX_COMPONENT_BYTES {
            return wrong("is longer than 255 bytes");
        }
        if part.starts_with('.') {
            return wrong("starts with a dot");
        }
        if part.ends_with(['.', ' ']) {
            return wrong("ends with a dot or a space");
        }
        if part
            .chars()
            .any(|c| c.is_control() || "<>:\"\\|?*".contains(c))
        {
            return wrong("has a character a file name cannot hold");
        }
        let stem = part.split('.').next().unwrap_or(part).trim_end();
        if is_windows_device_name(stem) {
            return wrong("is a Windows device name");
        }
        // Git refuses it in a tree on Windows: it is the short name of `.git`.
        if part.eq_ignore_ascii_case("git~1") {
            return wrong("is what Windows calls .git");
        }
        if at == 0 && part.eq_ignore_ascii_case(marker::FILE_NAME) {
            return wrong("is the name of the repository's marker file");
        }
    }
    Ok(())
}

/// `url` as it may be shown: no password. Over HTTP the whole user part goes,
/// because a token is commonly written as the user name.
pub fn display_url(url: &str) -> String {
    if let Some((scheme, rest)) = url.split_once("://") {
        let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
        let (authority, tail) = rest.split_at(end);
        let Some((user, host)) = authority.rsplit_once('@') else {
            return url.to_string();
        };
        let web = scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https");
        let name = user.split_once(':').map_or(user, |(name, _)| name);
        if web || name.is_empty() {
            return format!("{scheme}://{host}{tail}");
        }
        return format!("{scheme}://{name}@{host}{tail}");
    }
    // Not a form git reads a password from, but it may have been typed as one.
    match url.rsplit_once('@') {
        Some((user, rest)) if !user.contains(['/', '\\']) => match user.split_once(':') {
            Some((name, _)) => format!("{name}@{rest}"),
            None => url.to_string(),
        },
        _ => url.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_way_of_writing_one_origin_names_one_folder() {
        for url in [
            "git@github.com:kt81/banto.git",
            "github.com:kt81/banto",
            "ssh://git@github.com/kt81/banto.git",
            "ssh://git@GitHub.com:22/kt81/banto",
            "https://github.com/kt81/banto/",
            "https://user:pw@github.com/kt81/banto.git/",
            "git://github.com/kt81/banto.git",
            "  git@github.com:kt81/banto.git\n",
        ] {
            assert_eq!(
                from_origin(url).as_deref(),
                Some("github.com/kt81/banto"),
                "{url}"
            );
        }
    }

    #[test]
    fn the_path_keeps_its_case_and_its_depth() {
        assert_eq!(
            from_origin("https://GitLab.example.COM:8443/Group/Sub/Repo.git").as_deref(),
            Some("gitlab.example.com/Group/Sub/Repo")
        );
    }

    #[test]
    fn what_is_on_this_machine_names_no_folder() {
        for url in [
            "",
            "/srv/git/banto.git",
            "../banto",
            "banto",
            "file:///srv/git/banto.git",
            "FILE://host/srv/banto",
            r"C:\git\banto",
            "C:/git/banto",
            r"\\server\share\banto",
            "hg::https://example.com/repo",
            "https://github.com",
            "https://github.com/",
            "git@github.com:",
        ] {
            assert_eq!(from_origin(url), None, "{url:?}");
        }
    }

    #[test]
    fn a_name_some_system_cannot_hold_is_refused() {
        for url in [
            "git@github.com:kt81/../banto",
            "git@github.com:kt81/.hidden",
            "git@github.com:kt81//banto",
            "git@github.com:kt81/con",
            "git@github.com:kt81/Aux.old/x",
            "git@github.com:kt81/com1",
            "git@github.com:kt81/name.",
            "git@github.com:kt81/name /x",
            "git@github.com:kt81/a?b",
            "git@github.com:kt81/a|b",
            "git@github.com:kt81/a\tb",
            "git@github.com:kt81/GIT~1",
            "https://[::1]/kt81/banto",
            "https://github.com/kt81/banto?x=1",
        ] {
            assert_eq!(from_origin(url), None, "{url:?}");
        }
    }

    #[test]
    fn a_hand_written_folder_is_held_to_the_same_names() {
        for good in [
            "banto",
            "team/banto",
            "github.com/kt81/banto",
            "日本語/メモ",
        ] {
            assert_eq!(validate(good), Ok(()), "{good}");
        }
        for bad in [
            "",
            "/banto",
            "banto/",
            "a//b",
            "..",
            "a/../b",
            r"a\b",
            "nul.txt",
            "banto-shared-memory.toml",
        ] {
            assert!(validate(bad).is_err(), "{bad:?}");
        }
        assert!(validate(&"a".repeat(256)).is_err());
        assert_eq!(validate(&"a".repeat(255)), Ok(()));
    }

    #[test]
    fn a_shown_url_has_no_password() {
        for (url, shown) in [
            (
                "git@github.com:kt81/banto.git",
                "git@github.com:kt81/banto.git",
            ),
            ("ssh://git@github.com/kt81/x", "ssh://git@github.com/kt81/x"),
            ("ssh://git:pw@host/x", "ssh://git@host/x"),
            ("https://user:pw@host/x", "https://host/x"),
            ("https://tokenasuser@host/x", "https://host/x"),
            ("https://user:p@ss@host/x", "https://host/x"),
            ("https://host/x", "https://host/x"),
            ("user:pw@host:repo", "user@host:repo"),
            ("/srv/git/a@b", "/srv/git/a@b"),
        ] {
            assert_eq!(display_url(url), shown, "{url}");
        }
    }
}
