//! The order of a sync and how it ends, on real `git` against bare repositories
//! in temporary directories, with synthetic memories. Where a case needs
//! something to happen in the middle of a call, [`Hooked`] does it.

use std::cell::{Cell, RefCell};
use std::fs;
use std::io::{self, Read};
use std::process::Command;
use std::rc::Rc;

use banto_core::memory::id::compute_revision;
use banto_core::memory::id::generate_id;
use banto_core::memory::note::{FrontMatter, format_memory};
use banto_core::memory::sync::Found;
use banto_io::memory::GitRepository;

use super::*;

const NAMESPACE: &str = "example.com/owner/project";
const ORIGIN: &str = "git@example.com:owner/project.git";

/// What to do just before a call reaches the repository.
#[derive(Default)]
struct Hooks {
    before_push: RefCell<Option<Box<dyn FnOnce()>>>,
    push_fails: Cell<bool>,
    /// Run on every `fetch` and `push`.
    on_network: RefCell<Option<Box<dyn Fn()>>>,
}

impl Hooks {
    fn network(&self) {
        if let Some(hook) = self.on_network.borrow().as_ref() {
            hook();
        }
    }
}

/// A global configuration of the test's own, so that the name on its commits is
/// nobody's and the operator's settings stay out.
fn configured(config: &Path, url: &str, clone: PathBuf) -> GitRepository {
    GitRepository::new(clone, url, false).isolated(&[
        ("GIT_CONFIG_GLOBAL", config.as_os_str()),
        ("GIT_CONFIG_NOSYSTEM", "1".as_ref()),
    ])
}

const IDENTITY: &str = "[user]\n name = synthetic\n email = synthetic@example.invalid\n";

struct Hooked {
    real: GitRepository,
    hooks: Rc<Hooks>,
}

impl SyncRepository for Hooked {
    fn identity(&self) -> Result<(), GitError> {
        self.real.identity()
    }
    fn fetch(&self) -> Result<Option<String>, GitError> {
        self.hooks.network();
        self.real.fetch()
    }
    fn contains(&self, head: &str, ancestor: &str) -> Result<bool, GitError> {
        self.real.contains(head, ancestor)
    }
    fn root_file(&self, commit: &str, name: &str) -> Result<Option<Vec<u8>>, GitError> {
        self.real.root_file(commit, name)
    }
    fn read_folder(&self, commit: &str, namespace: &str) -> Result<Side, GitError> {
        self.real.read_folder(commit, namespace)
    }
    fn commit(
        &self,
        parent: Option<&str>,
        namespace: &str,
        changes: &[Change],
        marker: Option<(&str, &[u8])>,
        message: &str,
    ) -> Result<String, GitError> {
        self.real
            .commit(parent, namespace, changes, marker, message)
    }
    fn push(&self, parent: Option<&str>, commit: &str) -> Result<Pushed, GitError> {
        self.hooks.network();
        let hook = self.hooks.before_push.borrow_mut().take();
        if let Some(hook) = hook {
            hook();
        }
        if self.hooks.push_fails.get() {
            return Err(GitError::Unreachable("the line went down".to_string()));
        }
        self.real.push(parent, commit)
    }
}

/// One repository shared by several machines.
struct Shared {
    temp: tempfile::TempDir,
}

impl Shared {
    fn new() -> Self {
        let shared = Self {
            temp: tempfile::tempdir().unwrap(),
        };
        shared.init();
        fs::write(shared.temp.path().join("gitconfig"), IDENTITY).unwrap();
        shared
    }

    fn url(&self) -> String {
        self.temp.path().join("remote.git").display().to_string()
    }

    fn init(&self) {
        let status = Command::new("git")
            .args(["init", "--quiet", "--bare", "--initial-branch=main"])
            .arg(self.url())
            .status()
            .unwrap();
        assert!(status.success());
    }

    fn remake(&self) {
        fs::remove_dir_all(self.url()).unwrap();
        self.init();
    }

    fn head(&self) -> Option<String> {
        self.direct().fetch().unwrap()
    }

    fn direct(&self) -> GitRepository {
        let temp = self.temp.path();
        configured(
            &temp.join("gitconfig"),
            &self.url(),
            temp.join("direct.git"),
        )
    }

    /// The memories in the folder, as the repository has them.
    fn side(&self) -> Side {
        match self.head() {
            Some(head) => self.direct().read_folder(&head, NAMESPACE).unwrap(),
            None => Side::new(),
        }
    }

    /// Writes `changes` into the repository as another writer would.
    fn write(&self, changes: &[Change], marker: Option<&str>) {
        send(&self.direct(), changes, marker);
    }

    fn machine(&self) -> Machine {
        let temp = tempfile::tempdir().unwrap();
        fs::create_dir_all(temp.path().join("project").join(".git")).unwrap();
        fs::write(temp.path().join("gitconfig"), IDENTITY).unwrap();
        Machine {
            temp,
            url: self.url(),
            hooks: Rc::default(),
            origin: Some(ORIGIN.to_string()),
        }
    }
}

fn send(repository: &GitRepository, changes: &[Change], marker: Option<&str>) {
    let head = repository.fetch().unwrap();
    let marker = marker.map(|text| (marker::FILE_NAME, text.as_bytes()));
    let commit = repository
        .commit(head.as_deref(), NAMESPACE, changes, marker, "test")
        .unwrap();
    let pushed = repository.push(head.as_deref(), &commit).unwrap();
    assert_eq!(pushed, Pushed::Done);
}

fn added(n: u8, body: &str) -> Change {
    Change {
        id: id(n),
        expect: None,
        then: Some(note(n, body)),
    }
}

struct Machine {
    temp: tempfile::TempDir,
    url: String,
    hooks: Rc<Hooks>,
    origin: Option<String>,
}

/// A terminal's input that does something the first time it is read, which is
/// while the person has the list in front of them.
struct Answers {
    lines: &'static [u8],
    meanwhile: Option<Box<dyn FnOnce()>>,
}

impl Read for Answers {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if let Some(meanwhile) = self.meanwhile.take() {
            meanwhile();
        }
        self.lines.read(buffer)
    }
}

struct Ran {
    end: End,
    out: String,
}

impl Ran {
    fn code(&self) -> String {
        let (_, rest) = self
            .out
            .rsplit_once("memory sync --yes ")
            .unwrap_or_else(|| panic!("no code in:\n{}\n{:?}", self.out, self.end));
        rest.lines().next().unwrap().to_string()
    }

    fn message(&self) -> &str {
        self.end.message.as_deref().unwrap_or("")
    }
}

impl Machine {
    fn data_dir(&self) -> DataDir {
        DataDir::new(self.temp.path().join("data"))
    }

    fn project(&self) -> PathBuf {
        self.temp.path().join("project")
    }

    fn project_id(&self) -> String {
        match resolve_or_register_project(&self.data_dir(), &self.project()) {
            ProjectResolution::Resolved { project_id, .. } => project_id,
            other => panic!("{other:?}"),
        }
    }

    fn memory(&self) -> ProjectMemory {
        ProjectMemory::open(&self.data_dir(), &self.project_id()).unwrap()
    }

    fn put(&self, id: &str, bytes: &[u8]) {
        let memory = self.memory();
        fs::create_dir_all(memory.dir()).unwrap();
        fs::write(memory.path_of(id), bytes).unwrap();
    }

    fn side(&self) -> Side {
        self.memory().read_side().unwrap()
    }

    fn base(&self) -> Revisions {
        let state = SyncState::lock(&self.data_dir()).unwrap();
        let bytes = state.read_base(&self.project_id()).unwrap();
        let url = namespace::display_url(&self.url);
        bytes
            .and_then(|bytes| base::parse(&String::from_utf8(bytes).unwrap(), &url, NAMESPACE))
            .map_or_else(Revisions::new, |record| record.revisions)
    }

    fn call(
        &self,
        repository: Option<&str>,
        cwd: &Path,
        yes: Option<&str>,
        answers: Option<Answers>,
    ) -> Ran {
        let data_dir = self.data_dir();
        let interactive = answers.is_some();
        let mut input = io::BufReader::new(answers.unwrap_or(Answers {
            lines: b"",
            meanwhile: None,
        }));
        let mut out = Vec::new();
        let config = self.temp.path().join("gitconfig");
        let end = run(
            &Call {
                data_dir: Some(&data_dir),
                cwd,
                repository,
                interactive,
                yes,
                command_line: "banto",
            },
            &Outside {
                repository: &|clone, url| {
                    Box::new(Hooked {
                        real: configured(&config, url, clone),
                        hooks: Rc::clone(&self.hooks),
                    })
                },
                origin: &|_| Ok(self.origin.clone()),
            },
            &mut Terminal {
                input: &mut input,
                out: &mut out,
                discard_typed: &mut || {},
            },
        );
        Ran {
            end,
            out: String::from_utf8(out).unwrap(),
        }
    }

    /// Without a terminal.
    fn sync(&self, yes: Option<&str>) -> Ran {
        self.call(Some(&self.url), &self.project(), yes, None)
    }

    /// At a terminal, answering with `lines`.
    fn ask(&self, lines: &'static str) -> Ran {
        self.ask_while(lines, None)
    }

    fn ask_while(&self, lines: &'static str, meanwhile: Option<Box<dyn FnOnce()>>) -> Ran {
        let answers = Answers {
            lines: lines.as_bytes(),
            meanwhile,
        };
        self.call(Some(&self.url), &self.project(), None, Some(answers))
    }

    /// Lists, then carries out the list.
    fn agree(&self) -> Ran {
        let listed = self.sync(None);
        assert_eq!(listed.end.code, EXIT_WAITING, "{:?}", listed.end);
        self.sync(Some(&listed.code()))
    }

    fn done(&self) {
        let ran = self.agree();
        assert_eq!(ran.end, End::done(0), "{}", ran.out);
    }
}

fn id(n: u8) -> String {
    generate_id(u64::from(n), [n; 10])
}

fn note(n: u8, body: &str) -> Vec<u8> {
    let front = FrontMatter {
        id: id(n),
        title: format!("memory {n}"),
        description: "synthetic".to_string(),
        created_at: "2026-01-02T03:04:05Z".to_string(),
        updated_at: "2026-01-02T03:04:05Z".to_string(),
        tags: Vec::new(),
        local_only: false,
    };
    format_memory(&front, body).unwrap().into_bytes()
}

fn side_of(entries: &[(u8, &str)]) -> Side {
    entries
        .iter()
        .map(|&(n, body)| (id(n), Found::File(note(n, body))))
        .collect()
}

#[test]
fn without_a_terminal_the_list_is_shown_and_only_its_code_carries_it_out() {
    let shared = Shared::new();
    let a = shared.machine();
    a.put(&id(1), &note(1, "one"));

    let listed = a.sync(None);
    assert_eq!(listed.end, End::done(EXIT_WAITING), "{}", listed.out);
    let code = listed.code();
    let next = format!("banto memory sync --yes {code}");
    assert!(listed.out.contains(&next), "{}", listed.out);
    assert!(listed.out.contains("Show this list to the user"));
    assert_eq!(shared.head(), None);
    assert_eq!(a.sync(None).code(), code, "the same list has the same code");

    let ran = a.sync(Some(&code));
    assert_eq!(ran.end, End::done(0), "{}", ran.out);
    assert_eq!(shared.side(), side_of(&[(1, "one")]));
    let marker = shared
        .direct()
        .root_file(&shared.head().unwrap(), marker::FILE_NAME)
        .unwrap()
        .unwrap();
    assert_eq!(marker::read(&marker), marker::Marker::Ours);
    assert_eq!(
        remote_namespace(&a.data_dir(), &a.project_id()).unwrap(),
        Some(NAMESPACE.to_string())
    );
    assert_eq!(a.base().len(), 1);

    let again = a.sync(None);
    assert_eq!(again.end, End::done(0));
    assert!(again.out.contains("Nothing to change"), "{}", again.out);
}

#[test]
fn a_code_that_is_not_the_lists_changes_nothing_and_shows_the_new_one() {
    let shared = Shared::new();
    let a = shared.machine();
    a.put(&id(1), &note(1, "one"));
    let old = a.sync(None).code();
    a.put(&id(1), &note(1, "edited after the list"));

    for stale in [old.as_str(), "", "y"] {
        let ran = a.sync(Some(stale));
        assert_eq!(ran.end, End::done(EXIT_WAITING), "{}", ran.out);
        assert!(ran.out.contains("does not fit"), "{}", ran.out);
        assert_ne!(ran.code(), old);
        assert_eq!(shared.head(), None);
    }

    // A terminal is not asked instead of a wrong code.
    let answers = Answers {
        lines: b"y\n",
        meanwhile: None,
    };
    let ran = a.call(Some(&a.url), &a.project(), Some(&old), Some(answers));
    assert_eq!(ran.end, End::done(EXIT_WAITING), "{}", ran.out);
    assert_eq!(shared.head(), None);
}

#[test]
fn at_a_terminal_only_y_carries_the_list_out() {
    let shared = Shared::new();
    let a = shared.machine();
    a.put(&id(1), &note(1, "one"));

    for answer in ["", "\n", "n\n", "yes\n"] {
        let ran = a.ask(answer);
        assert_eq!(ran.end, End::done(EXIT_DECLINED), "{answer:?}: {}", ran.out);
        assert!(ran.out.contains("[y/N]"), "{}", ran.out);
        // The end of the input leaves the question's line open; it is closed.
        // A typed line is closed by the terminal's echo, which there is none of
        // here.
        assert_eq!(
            ran.out.contains("\nNothing was sent"),
            answer.is_empty(),
            "{}",
            ran.out
        );
        assert_eq!(shared.head(), None, "{answer:?}");
    }

    let ran = a.ask("y\n");
    assert_eq!(ran.end, End::done(0), "{}", ran.out);
    assert_eq!(shared.side(), side_of(&[(1, "one")]));
}

#[test]
fn a_list_that_changed_while_it_was_read_is_shown_again() {
    let shared = Shared::new();
    let a = shared.machine();
    a.put(&id(1), &note(1, "one"));
    let path = a.memory().path_of(&id(1));
    let data_dir = a.data_dir();

    let edit = Box::new(move || {
        // No second sync is kept waiting by a person reading a list.
        SyncState::lock(&data_dir).unwrap();
        fs::write(path, note(1, "edited meanwhile")).unwrap();
    });
    let ran = a.ask_while("y\n", Some(edit));
    assert_eq!(ran.end, End::done(EXIT_DECLINED), "{}", ran.out);
    assert!(ran.out.contains("The list changed"), "{}", ran.out);
    assert_eq!(ran.out.matches("[y/N]").count(), 2, "{}", ran.out);
    assert_eq!(shared.head(), None);
}

#[test]
fn another_machine_receives_the_same_bytes() {
    let shared = Shared::new();
    let (a, b) = (shared.machine(), shared.machine());
    a.put(&id(1), &note(1, "one\r\ntwo\r\n"));
    a.done();
    // Nothing is sent from `b` and nothing was applied on `a`: neither is said.
    let code = b.sync(None).code();
    let ran = b.sync(Some(&code));
    assert!(
        ran.out.ends_with("Synced. Applied here: 1 of 1.\n"),
        "{}",
        ran.out
    );
    assert_eq!(b.side(), a.side());
}

#[test]
fn what_both_already_hold_is_recorded_without_asking() {
    let shared = Shared::new();
    let (a, b) = (shared.machine(), shared.machine());
    a.put(&id(1), &note(1, "one"));
    a.done();
    b.put(&id(1), &note(1, "one"));

    let ran = b.sync(None);
    assert_eq!(ran.end, End::done(0), "{}", ran.out);
    assert_eq!(b.base(), a.base());
}

/// Another machine sends between the `y` and the push.
fn beaten_to_it(shared: &Shared, machine: &Machine) {
    let url = shared.url();
    let config = shared.temp.path().join("gitconfig");
    let clone = shared.temp.path().join("other.git");
    *machine.hooks.before_push.borrow_mut() = Some(Box::new(move || {
        let other = configured(&config, &url, clone);
        send(&other, &[added(9, "from elsewhere")], Some(&marker::text()));
    }));
}

#[test]
fn a_repository_that_moved_after_the_code_was_given_changes_nothing_here() {
    let shared = Shared::new();
    let a = shared.machine();
    a.put(&id(1), &note(1, "one"));
    let code = a.sync(None).code();
    beaten_to_it(&shared, &a);

    let ran = a.sync(Some(&code));
    assert_eq!(ran.end, End::done(EXIT_WAITING), "{}", ran.out);
    assert!(ran.out.contains("repository first"), "{}", ran.out);
    assert_ne!(ran.code(), code);
    assert_eq!(a.side(), side_of(&[(1, "one")]));
    assert_eq!(shared.side(), side_of(&[(9, "from elsewhere")]));
}

#[test]
fn a_repository_that_moved_after_y_is_listed_and_asked_about_again() {
    let shared = Shared::new();
    let a = shared.machine();
    a.put(&id(1), &note(1, "one"));
    beaten_to_it(&shared, &a);

    let ran = a.ask("y\nn\n");
    assert_eq!(ran.end, End::done(EXIT_DECLINED), "{}", ran.out);
    assert_eq!(ran.out.matches("[y/N]").count(), 2, "{}", ran.out);
    assert_eq!(a.side(), side_of(&[(1, "one")]));
    assert_eq!(shared.side(), side_of(&[(9, "from elsewhere")]));

    let ran = a.ask("y\n");
    assert_eq!(ran.end, End::done(0), "{}", ran.out);
    assert_eq!(a.side(), shared.side());
}

#[test]
fn a_repository_that_is_not_bantos_is_refused_before_any_list() {
    let newer = "kind = \"banto-shared-memory\"\nformat = 2\n";
    for (marker, needed) in [(None, "neither empty nor"), (Some(newer), "Update banto")] {
        let shared = Shared::new();
        shared.write(&[added(9, "there")], marker);
        let head = shared.head();
        let a = shared.machine();
        a.put(&id(1), &note(1, "one"));

        for ran in [a.sync(None), a.ask("y\n")] {
            assert_eq!(ran.end.code, EXIT_FAILED, "{}", ran.out);
            assert!(ran.message().contains(needed), "{:?}", ran.end);
            assert_eq!(ran.out, "");
        }
        assert_eq!(shared.head(), head);
        assert_eq!(a.side(), side_of(&[(1, "one")]));
    }
}

#[test]
fn with_no_repository_set_nothing_is_contacted_or_registered() {
    let shared = Shared::new();
    let a = shared.machine();
    let ran = a.call(None, &a.project(), None, None);
    assert_eq!(ran.end.code, EXIT_FAILED);
    assert!(ran.message().contains("sync_repository"), "{:?}", ran.end);
    assert!(!a.data_dir().project_index_path().exists());
}

#[test]
fn a_directory_with_no_memory_of_its_own_is_refused() {
    let shared = Shared::new();
    let a = shared.machine();
    let root = a.project().ancestors().last().unwrap().to_path_buf();
    let ran = a.call(Some(&a.url), &root, None, None);
    assert_eq!(ran.end.code, EXIT_FAILED);
    assert!(ran.message().contains("filesystem root"), "{:?}", ran.end);
}

#[test]
fn without_an_origin_the_folder_is_named_in_projects_toml() {
    let shared = Shared::new();
    let mut a = shared.machine();
    a.put(&id(1), &note(1, "one"));
    for origin in [None, Some("/a/local/path".to_string())] {
        a.origin = origin;
        let ran = a.sync(None);
        assert_eq!(ran.end.code, EXIT_FAILED);
        assert!(ran.message().contains("remote_namespace"), "{:?}", ran.end);
        assert!(ran.message().contains(&a.project_id()), "{:?}", ran.end);
    }
    record_remote_namespace(&a.data_dir(), &a.project_id(), NAMESPACE).unwrap();
    a.done();
    assert_eq!(shared.side(), side_of(&[(1, "one")]));
}

#[test]
fn a_remade_repository_takes_nothing_away() {
    let shared = Shared::new();
    let a = shared.machine();
    a.put(&id(1), &note(1, "one"));
    a.put(&id(2), &note(2, "two"));
    a.done();
    shared.remake();
    shared.write(&[added(1, "one")], Some(&marker::text()));

    a.done();
    assert_eq!(a.side(), side_of(&[(1, "one"), (2, "two")]));
    assert_eq!(shared.side(), a.side());
}

#[test]
fn a_store_that_is_empty_drops_its_old_base_before_anything_is_received() {
    let shared = Shared::new();
    let (a, b) = (shared.machine(), shared.machine());
    a.put(&id(1), &note(1, "one"));
    a.put(&id(2), &note(2, "two"));
    a.done();
    b.done();
    for n in [1, 2] {
        fs::remove_file(b.memory().path_of(&id(n))).unwrap();
    }
    assert_eq!(b.base().len(), 2);

    // Were the record still there when a receive stopped half way, the next
    // sync would read the memories not yet received as deleted here.
    b.sync(None);
    assert_eq!(b.base(), Revisions::new());

    b.done();
    assert_eq!(b.side(), shared.side());
}

#[test]
fn an_original_is_not_overwritten_when_its_conflict_copy_is_not_written() {
    let shared = Shared::new();
    let (a, b) = (shared.machine(), shared.machine());
    a.put(&id(1), &note(1, "first"));
    a.done();
    b.done();
    a.put(&id(1), &note(1, "from a"));
    a.done();
    b.put(&id(1), &note(1, "from b"));
    let before = b.base();
    let listed = b.sync(None);
    let (_, rest) = listed.out.split_once("new memory, ").unwrap();
    let copy = rest.split(']').next().unwrap().to_string();
    let in_the_way = b.memory().path_of(&copy);
    *b.hooks.before_push.borrow_mut() = Some(Box::new(move || {
        fs::write(in_the_way, "someone else's").unwrap();
    }));

    let ran = b.sync(Some(&listed.code()));
    assert_eq!(ran.end.code, EXIT_FAILED, "{}", ran.out);
    assert_eq!(b.side()[&id(1)], Found::File(note(1, "from b")));
    assert_eq!(b.base(), before);
}

/// `machine` syncs and is killed right after its push has landed.
fn killed_after_the_push(machine: &Machine) {
    let code = machine.sync(None).code();
    STOP_BEFORE_APPLY.set(true);
    let ran = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| machine.sync(Some(&code))));
    STOP_BEFORE_APPLY.set(false);
    assert!(ran.is_err());
}

#[test]
fn a_memory_sent_by_a_killed_sync_and_deleted_elsewhere_is_not_sent_again() {
    let shared = Shared::new();
    let (a, b) = (shared.machine(), shared.machine());
    a.put(&id(1), &note(1, "stays"));
    a.done();
    b.done();
    a.put(&id(2), &note(2, "x"));
    killed_after_the_push(&a);
    b.done();
    fs::remove_file(b.memory().path_of(&id(2))).unwrap();
    b.done();

    a.done();
    assert!(!shared.side().contains_key(&id(2)));
    assert!(!a.side().contains_key(&id(2)));
}

#[test]
fn a_change_sent_by_a_killed_sync_and_changed_elsewhere_is_a_plain_receive() {
    let shared = Shared::new();
    let (a, b) = (shared.machine(), shared.machine());
    a.put(&id(1), &note(1, "v1"));
    a.done();
    b.done();
    a.put(&id(1), &note(1, "v2"));
    killed_after_the_push(&a);
    b.done();
    b.put(&id(1), &note(1, "v3"));
    b.done();

    a.done();
    assert_eq!(a.side(), shared.side());
    assert_eq!(a.side().len(), 1, "a conflict copy was made");
}

/// Two machines alike on memory 1; A then changed or removed it, and B has a
/// memory of its own to send, so that there is a push during which B's memory 1
/// can be edited.
fn edited_during_the_push(removed_there: bool) {
    let shared = Shared::new();
    let (a, b) = (shared.machine(), shared.machine());
    a.put(&id(1), &note(1, "first"));
    a.put(&id(3), &note(3, "stays"));
    a.done();
    b.done();
    if removed_there {
        fs::remove_file(a.memory().path_of(&id(1))).unwrap();
    } else {
        a.put(&id(1), &note(1, "from a"));
    }
    a.done();
    b.put(&id(2), &note(2, "from b"));
    let before = b.base();
    let path = b.memory().path_of(&id(1));
    *b.hooks.before_push.borrow_mut() = Some(Box::new(move || {
        fs::write(path, note(1, "from a session on b")).unwrap();
    }));

    let ran = b.agree();
    assert_eq!(ran.end.code, EXIT_FAILED, "{}", ran.out);
    for needed in ["memory 1", "Sent to the repository: 1", "again"] {
        assert!(ran.message().contains(needed), "{needed}: {:?}", ran.end);
    }
    let edited = note(1, "from a session on b");
    assert_eq!(b.side()[&id(1)], Found::File(edited));
    assert_eq!(b.base()[&id(1)], before[&id(1)]);

    b.done();
    assert_eq!(b.side(), shared.side());
    let holds = |body: &str| {
        b.side().values().any(|found| match found {
            Found::File(bytes) => String::from_utf8_lossy(bytes).ends_with(&format!("\n{body}")),
            Found::Unreadable => false,
        })
    };
    assert!(holds("from a session on b"), "{:?}", b.side());
    // A removal loses to an edit; an edit there is kept beside the edit here.
    assert!(removed_there || holds("from a"), "{:?}", b.side());
}

#[test]
fn a_receive_skipped_for_a_newer_edit_keeps_both_texts_next_time() {
    edited_during_the_push(false);
}

#[test]
fn a_removal_skipped_for_a_newer_edit_sends_the_edit_next_time() {
    edited_during_the_push(true);
}

#[test]
fn a_memory_edited_after_it_was_sent_is_sent_again_next_time() {
    let shared = Shared::new();
    let a = shared.machine();
    a.put(&id(1), &note(1, "sent"));
    let path = a.memory().path_of(&id(1));
    *a.hooks.before_push.borrow_mut() = Some(Box::new(move || {
        fs::write(path, note(1, "edited since")).unwrap();
    }));
    a.done();
    assert_eq!(shared.side(), side_of(&[(1, "sent")]));

    a.done();
    assert_eq!(shared.side(), side_of(&[(1, "edited since")]));
    assert_eq!(a.side(), shared.side(), "no conflict copy");
}

#[test]
fn a_skipped_change_is_named_without_the_secret_in_its_title() {
    let shared = Shared::new();
    let (a, b) = (shared.machine(), shared.machine());
    a.put(&id(1), &note(1, "first"));
    a.done();
    b.done();
    // Assembled here: a token written out in this file would stop its push.
    let token = format!("ghp_{}", "abcdefghij0123456789ABCDEFGHIJ012345");
    let titled = String::from_utf8(note(1, "second"))
        .unwrap()
        .replace("memory 1", &format!("key {token}"));
    shared.write(
        &[Change {
            id: id(1),
            expect: Some(compute_revision(&note(1, "first"))),
            then: Some(titled.into_bytes()),
        }],
        None,
    );
    b.put(&id(2), &note(2, "sent too, so that there is a push"));
    let listed = b.sync(None);
    let path = b.memory().path_of(&id(1));
    *b.hooks.before_push.borrow_mut() = Some(Box::new(move || {
        fs::write(path, note(1, "edited meanwhile")).unwrap();
    }));

    let ran = b.sync(Some(&listed.code()));
    let said = ran.end.message.unwrap();
    assert!(said.contains(&id(1)), "{said}");
    assert!(!said.contains(&token), "{said}");
}

#[test]
fn a_push_that_fails_changes_nothing_here() {
    let shared = Shared::new();
    let (a, b) = (shared.machine(), shared.machine());
    a.put(&id(1), &note(1, "one"));
    a.done();
    b.put(&id(2), &note(2, "two"));
    b.hooks.push_fails.set(true);

    let ran = b.agree();
    assert_eq!(ran.end.code, EXIT_FAILED);
    assert!(
        ran.message().contains("the line went down"),
        "{:?}",
        ran.end
    );
    assert_eq!(b.side(), side_of(&[(2, "two")]));
    assert_eq!(b.base(), Revisions::new());
    assert_eq!(shared.side(), side_of(&[(1, "one")]));
}

/// Unix: a directory that cannot be written is how a write is made to fail.
#[cfg(unix)]
#[test]
fn a_failure_after_the_push_says_what_is_left_and_the_next_run_finishes() {
    use std::os::unix::fs::PermissionsExt;

    let shared = Shared::new();
    let (a, b) = (shared.machine(), shared.machine());
    a.put(&id(1), &note(1, "one"));
    a.done();
    b.put(&id(2), &note(2, "two"));
    let dir = b.memory().dir().to_path_buf();
    let read_only = dir.clone();
    *b.hooks.before_push.borrow_mut() = Some(Box::new(move || {
        fs::set_permissions(&read_only, fs::Permissions::from_mode(0o500)).unwrap();
    }));

    let ran = b.agree();
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(ran.end.code, EXIT_FAILED, "{}", ran.out);
    let needed = [
        "Sent to the repository: 1",
        "Applied here: 0 of 1",
        "memory 1",
        "again",
    ];
    for needed in needed {
        assert!(ran.message().contains(needed), "{needed}: {:?}", ran.end);
    }
    assert_eq!(shared.side(), side_of(&[(1, "one"), (2, "two")]));

    b.done();
    assert_eq!(b.side(), shared.side());
}

/// The same where a directory's permissions stop nothing: a file another program
/// holds open without sharing its deletion cannot be replaced.
#[cfg(windows)]
#[test]
fn a_held_file_after_the_push_says_what_is_left_and_the_next_run_finishes() {
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_SHARE_READ: u32 = 1;

    let shared = Shared::new();
    let (a, b) = (shared.machine(), shared.machine());
    a.put(&id(1), &note(1, "one"));
    a.done();
    b.done();
    a.put(&id(1), &note(1, "one, changed"));
    a.done();
    b.put(&id(2), &note(2, "two"));
    let path = b.memory().path_of(&id(1));
    let held = Rc::new(RefCell::new(None));
    let holding = Rc::clone(&held);
    *b.hooks.before_push.borrow_mut() = Some(Box::new(move || {
        let mut open = fs::OpenOptions::new();
        open.read(true).share_mode(FILE_SHARE_READ);
        *holding.borrow_mut() = Some(open.open(path).unwrap());
    }));

    let ran = b.agree();
    drop(held.borrow_mut().take());
    assert_eq!(ran.end.code, EXIT_FAILED, "{}", ran.out);
    for needed in ["Sent to the repository: 1", "Applied here: 0 of 1", "again"] {
        assert!(ran.message().contains(needed), "{needed}: {:?}", ran.end);
    }
    assert_eq!(b.side(), side_of(&[(1, "one"), (2, "two")]));

    b.done();
    assert_eq!(b.side(), shared.side());
}

#[test]
fn no_project_lock_is_held_while_git_uses_the_network() {
    let shared = Shared::new();
    let a = shared.machine();
    a.put(&id(1), &note(1, "one"));
    let memory = a.memory();
    let calls = Rc::new(Cell::new(0));
    let counted = Rc::clone(&calls);
    *a.hooks.on_network.borrow_mut() = Some(Box::new(move || {
        // Takes the lock a session's `memory_save` takes.
        memory.apply(&[]).unwrap();
        counted.set(counted.get() + 1);
    }));
    a.done();
    assert!(calls.get() >= 3, "{}", calls.get());
}

#[test]
fn a_memory_that_cannot_be_read_ends_in_its_own_status() {
    let shared = Shared::new();
    let a = shared.machine();
    a.put(&id(1), &note(1, "one"));
    a.put(&id(2), b"no front matter");
    let ran = a.agree();
    assert_eq!(ran.end, End::done(EXIT_UNREADABLE), "{}", ran.out);
    assert_eq!(a.sync(None).end, End::done(EXIT_UNREADABLE));
    assert_eq!(shared.side(), side_of(&[(1, "one")]));
}

#[test]
fn a_second_sync_is_told_that_one_is_running() {
    let shared = Shared::new();
    let a = shared.machine();
    a.put(&id(1), &note(1, "one"));
    let _held = SyncState::lock(&a.data_dir()).unwrap();
    let ran = a.sync(None);
    assert_eq!(ran.end.code, EXIT_FAILED);
    assert!(ran.message().contains("is running"), "{:?}", ran.end);
}

/// Sets what the machine's global configuration says of who commits.
fn identified(machine: &Machine, config: &str) {
    fs::write(machine.temp.path().join("gitconfig"), config).unwrap();
}

fn authors(shared: &Shared) -> String {
    let head = shared.head().unwrap();
    let out = Command::new("git")
        .arg("--git-dir")
        .arg(shared.url())
        .args(["log", "-1", "--format=%an <%ae> / %cn <%ce>", &head])
        .output()
        .unwrap();
    String::from_utf8(out.stdout).unwrap().trim().to_string()
}

#[test]
fn a_commit_carries_the_name_and_address_of_the_configuration() {
    let shared = Shared::new();
    let a = shared.machine();
    identified(
        &a,
        "[user]\n name = A Person\n email = person@example.com\n",
    );
    a.put(&id(1), &note(1, "one"));
    a.done();
    assert_eq!(
        authors(&shared),
        "A Person <person@example.com> / A Person <person@example.com>"
    );
}

#[test]
fn with_nobody_to_commit_as_nothing_is_sent_and_no_record_is_written() {
    let shared = Shared::new();
    let (a, b) = (shared.machine(), shared.machine());
    a.put(&id(1), &note(1, "one"));
    a.done();
    let head = shared.head();
    // `b` holds one memory alike, which a sync records, and one to send.
    b.put(&id(1), &note(1, "one"));
    b.put(&id(2), &note(2, "two"));
    identified(&b, "");

    for ran in [b.sync(None), b.sync(Some("000000000000")), b.ask("y\n")] {
        assert_eq!(ran.end.code, EXIT_FAILED, "{}", ran.out);
        for needed in [
            "nothing was sent or changed",
            "git config --global user.name",
            "git config --global user.email",
        ] {
            assert!(ran.message().contains(needed), "{needed}: {:?}", ran.end);
        }
        assert_eq!(ran.out, "");
    }
    assert_eq!(shared.head(), head);
    assert_eq!(b.base(), Revisions::new());
    assert_eq!(b.side(), side_of(&[(1, "one"), (2, "two")]));
}

#[test]
fn receiving_alone_needs_no_name() {
    let shared = Shared::new();
    let (a, b) = (shared.machine(), shared.machine());
    a.put(&id(1), &note(1, "one"));
    a.done();
    identified(&b, "");
    b.done();
    assert_eq!(b.side(), shared.side());
}
