//! The root directory the Antigravity CLI (`agy`) stores its own state under
//! (`~/.gemini/antigravity-cli`), and the two places under it banto reads:
//! the conversation index and the per-conversation presence files
//! (`docs/requirements/agy-data-sources-observed-2026-12-08.md`).
//!
//! Pure paths only, like [`CodexHome`](crate::codex_home::CodexHome): no I/O,
//! no existence checks. Where it sits is decided once, at startup, as the
//! `gemini_home` location (`<home>/.gemini`, no environment override is known)
//! with `antigravity-cli` under it ([`AgyHome::in_gemini_home`]).

use std::path::{Path, PathBuf};

/// The directory agy keeps its own state under.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgyHome(PathBuf);

impl AgyHome {
    /// Wrap an explicit root.
    pub fn new(root: PathBuf) -> Self {
        Self(root)
    }

    /// The agy directory inside agy's parent home (`~/.gemini`, or what
    /// `--gemini-home` handed over): `<gemini_home>/antigravity-cli`. This is how
    /// the running banto finds it, from the one location startup resolved.
    pub fn in_gemini_home(gemini_home: &Path) -> Self {
        Self(gemini_home.join("antigravity-cli"))
    }

    /// The root itself.
    pub fn root(&self) -> &Path {
        &self.0
    }

    /// `<root>/conversation_summaries.db`: one row per conversation
    /// ([`crate::agy_index`]).
    pub fn index_db_path(&self) -> PathBuf {
        self.0.join("conversation_summaries.db")
    }

    /// `<root>/presence`: one `<conversation id>.lock` per conversation that
    /// has had a prompt ([`crate::agy_presence`]).
    pub fn presence_dir(&self) -> PathBuf {
        self.0.join("presence")
    }

    /// `<root>/presence/<conversation_id>.lock`. `None` for an id that is not
    /// one path component: the id comes out of a database banto does not own,
    /// and it is joined onto a directory.
    pub fn presence_lock_path(&self, conversation_id: &str) -> Option<PathBuf> {
        let one_component = !conversation_id.is_empty()
            && conversation_id != "."
            && conversation_id != ".."
            && !conversation_id.contains(['/', '\\', ':', '\0']);
        one_component.then(|| self.presence_dir().join(format!("{conversation_id}.lock")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accessors_join_onto_the_wrapped_root() {
        let home = AgyHome::new(PathBuf::from("/synthetic/agy"));
        assert_eq!(home.root(), Path::new("/synthetic/agy"));
        assert_eq!(
            home.index_db_path(),
            PathBuf::from("/synthetic/agy/conversation_summaries.db")
        );
        assert_eq!(
            home.presence_dir(),
            PathBuf::from("/synthetic/agy/presence")
        );
        assert_eq!(
            home.presence_lock_path("0000-synthetic"),
            Some(PathBuf::from("/synthetic/agy/presence/0000-synthetic.lock"))
        );
    }

    #[test]
    fn in_gemini_home_puts_the_agy_directory_under_it() {
        let home = AgyHome::in_gemini_home(Path::new("/synthetic/gemini"));
        assert_eq!(home.root(), Path::new("/synthetic/gemini/antigravity-cli"));
    }

    #[test]
    fn a_conversation_id_that_is_not_one_path_component_has_no_lock_path() {
        let home = AgyHome::new(PathBuf::from("/synthetic/agy"));
        for bad in ["", ".", "..", "a/b", "a\\b", "../x", "C:x", "a\0b"] {
            assert_eq!(home.presence_lock_path(bad), None, "{bad:?}");
        }
    }
}
