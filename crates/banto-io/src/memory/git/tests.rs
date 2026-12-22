//! Against the real `git`, with bare repositories in temporary folders and no
//! network, under a configuration and an inherited environment that would
//! change the result if either got through.

use tempfile::TempDir;

use std::ffi::OsString;

use super::*;

const NS: &str = "github.com/someone/project";
const MARKER: (&str, &[u8]) = ("banto-shared-memory.toml", b"kind = \"x\"\n");

struct World {
    dir: TempDir,
    remote: PathBuf,
}

impl World {
    fn new() -> World {
        let dir = tempfile::tempdir().unwrap();
        let hooks = dir.path().join("hostile-hooks");
        std::fs::create_dir(&hooks).unwrap();
        // What a template would copy into a clone made with it.
        let template = dir.path().join("hostile-template");
        std::fs::create_dir_all(template.join("hooks")).unwrap();
        std::fs::write(template.join("config"), "[banto]\n copied = true\n").unwrap();
        for name in HOOKS {
            for hooks in [&hooks, &template.join("hooks")] {
                script(&hooks.join(name), "#!/bin/sh\nexit 1\n");
            }
        }
        // Forward slashes: a backslash starts an escape in a git config file.
        let hooks = hooks.to_string_lossy().replace('\\', "/");
        let template = template.to_string_lossy().replace('\\', "/");
        std::fs::write(
            dir.path().join("hostile.gitconfig"),
            format!(
                "[core]\n autocrlf = true\n hooksPath = \"{hooks}\"\n\
                 [commit]\n gpgsign = true\n[push]\n default = nothing\n gpgSign = true\n\
                 followTags = true\n pushOption = nope\n[pull]\n rebase = true\n\
                 [init]\n defaultBranch = trunk\n templateDir = \"{template}\"\n[user]\n name = synthetic\n \
                 email = synthetic@example.invalid\n useConfigOnly = false\n\
                 [i18n]\n commitEncoding = latin1\n[safe]\n bareRepository = explicit\n"
            ),
        )
        .unwrap();
        let remote = dir.path().join("remote.git");
        let world = World { dir, remote };
        world.init_bare(&world.remote);
        world.init_bare(&world.decoy());
        // What a push to the repository would be turned to, and another name
        // for it that the operator's own access could go by.
        world.configure(&format!(
            "[url {decoy}]\n pushInsteadOf = {url}\n pushInsteadOf = {ALIAS}\n\
             [url {url}]\n insteadOf = {ALIAS}\n",
            decoy = quoted(&world.decoy()),
            url = quoted(&world.remote),
        ));
        world
    }

    /// Where nothing may ever arrive.
    fn decoy(&self) -> PathBuf {
        self.dir.path().join("decoy.git")
    }

    /// A repository standing for the server's: the operator's hooks and
    /// templates are not there, only what is put in its own `hooks`.
    fn init_bare(&self, path: &Path) {
        let mut own = OsString::from("core.hooksPath=");
        own.push(path.join("hooks"));
        let mut init = self.runner().command();
        init.arg("-c").arg(&own);
        init.args([
            "init",
            "--quiet",
            "--bare",
            "--template=",
            "--initial-branch=main",
        ])
        .arg(path);
        let run = |command| {
            self.runner()
                .run(command, None, false)
                .unwrap()
                .success()
                .unwrap();
        };
        run(init);
        let mut keep = self.runner().command();
        keep.arg("--git-dir").arg(path);
        keep.args(["config", "core.hooksPath"])
            .arg(path.join("hooks"));
        run(keep);
    }

    /// Adds to the operator's own configuration.
    fn configure(&self, text: &str) {
        use std::io::Write;
        let path = self.dir.path().join("hostile.gitconfig");
        let mut file = std::fs::File::options().append(true).open(path).unwrap();
        file.write_all(text.as_bytes()).unwrap();
    }

    fn assert_nothing_reached_the_decoy(&self) {
        let mut repository = self.clone_at("unused.git");
        repository.url = self.decoy().to_string_lossy().into_owned();
        repository.prepare().unwrap();
        assert_eq!(repository.remote_refs().unwrap(), Vec::new());
    }

    fn runner(&self) -> Runner {
        let mut runner = Runner::new(false);
        runner.inherited.retain(|(name, _)| {
            !name
                .to_string_lossy()
                .to_ascii_uppercase()
                .starts_with("GIT_")
        });
        let elsewhere = self.dir.path().join("elsewhere");
        for (name, value) in [
            (
                "GIT_CONFIG_GLOBAL",
                self.dir.path().join("hostile.gitconfig"),
            ),
            ("GIT_CONFIG_NOSYSTEM", PathBuf::from("1")),
            ("GIT_DIR", elsewhere.clone()),
            ("GIT_WORK_TREE", elsewhere.clone()),
            ("GIT_INDEX_FILE", elsewhere.join("index")),
            ("GIT_OBJECT_DIRECTORY", elsewhere.join("objects")),
            ("GIT_DEFAULT_HASH", PathBuf::from("sha256")),
        ] {
            runner.inherited.push((name.into(), value.into()));
        }
        runner
    }

    fn url(&self) -> String {
        self.remote.to_string_lossy().into_owned()
    }

    fn clone_at(&self, name: &str) -> GitRepository {
        let mut repository = GitRepository::new(self.dir.path().join(name), self.url(), false);
        repository.runner = self.runner();
        repository
    }

    /// The remote itself, to look at or to change behind banto's back.
    fn server(&self) -> GitRepository {
        let mut repository = GitRepository::new(&self.remote, self.url(), false);
        repository.runner = self.runner();
        repository
    }

    fn head(&self) -> Option<String> {
        self.server().remote_head().unwrap()
    }
}

/// A path as a value or a subsection name of a git config file.
fn quoted(path: &Path) -> String {
    let path = path.to_string_lossy();
    format!("\"{}\"", path.replace('\\', "\\\\").replace('"', "\\\""))
}

fn script(path: &Path, body: &str) {
    std::fs::write(path, body).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
}

fn replace_folder(
    repository: &GitRepository,
    mut entries: Vec<Entry>,
    path: &[&str],
    folder: &[Entry],
) -> Vec<Entry> {
    let Some((first, rest)) = path.split_first() else {
        return folder.to_vec();
    };
    let inside = repository.folder(&entries, &[first]).unwrap();
    let inside = replace_folder(repository, inside, rest, folder);
    entries.retain(|entry| entry.name != first.as_bytes());
    entries.push(Entry {
        mode: "040000".into(),
        kind: "tree".into(),
        id: repository.write_tree(&inside).unwrap(),
        name: first.as_bytes().to_vec(),
    });
    entries
}

fn put(id: &str, bytes: &[u8]) -> Change {
    Change {
        id: id.to_string(),
        expect: None,
        then: Some(bytes.to_vec()),
    }
}

fn remove(id: &str) -> Change {
    Change {
        id: id.to_string(),
        expect: None,
        then: None,
    }
}

/// Fetch, commit on what is there, push.
fn send(repository: &GitRepository, changes: &[Change]) -> String {
    let head = repository.fetch().unwrap();
    let commit = repository
        .commit(head.as_deref(), NS, changes, Some(MARKER), "sync")
        .unwrap();
    assert_eq!(
        repository.push(head.as_deref(), &commit).unwrap(),
        Pushed::Done
    );
    commit
}

fn bytes_of(side: &Side, id: &str) -> Vec<u8> {
    match &side[id] {
        Found::File(bytes) => bytes.clone(),
        Found::Unreadable => panic!("{id} is unreadable"),
    }
}

#[test]
fn an_empty_repository_takes_a_first_commit_and_gives_back_every_byte() {
    let world = World::new();
    let first = world.clone_at("a.git");
    assert_eq!(first.fetch().unwrap(), None);
    // Nothing of the operator's template is in the clone.
    let config = std::fs::read_to_string(first.clone.join("config")).unwrap();
    assert!(!config.contains("copied"), "{config}");
    assert!(!first.clone.join("hooks").exists());

    let files: [(&str, &[u8]); 7] = [
        ("crlf", b"a\r\nb\r\n"),
        ("bom", b"\xef\xbb\xbftext\n"),
        ("no-newline", b"end"),
        ("empty", b""),
        ("binary", b"\xff\xfe\x00\x80\n"),
        ("japanese", "共有メモリ\n".as_bytes()),
        ("lf", b"a\nb\n"),
    ];
    let changes: Vec<Change> = files.iter().map(|(id, bytes)| put(id, bytes)).collect();
    let commit = send(&first, &changes);
    assert_eq!(world.head().as_deref(), Some(commit.as_str()));

    let second = world.clone_at("b.git");
    let head = second.fetch().unwrap().unwrap();
    assert_eq!(head, commit);
    let side = second.read_folder(&head, NS).unwrap();
    assert_eq!(side.len(), files.len());
    for (id, bytes) in files {
        assert_eq!(bytes_of(&side, id), bytes, "{id}");
    }
    assert_eq!(
        second.root_file(&head, MARKER.0).unwrap().as_deref(),
        Some(MARKER.1)
    );
    assert_eq!(second.root_file(&head, "absent").unwrap(), None);
    assert!(
        second
            .read_folder(&head, "github.com/other")
            .unwrap()
            .is_empty()
    );

    let raw = world
        .server()
        .local(&["cat-file", "commit", &head], None)
        .unwrap()
        .line();
    for line in raw.lines().take_while(|line| !line.is_empty()) {
        if line.starts_with("author ") || line.starts_with("committer ") {
            assert!(
                line.contains(" synthetic <synthetic@example.invalid> "),
                "{line}"
            );
        }
        assert!(!line.starts_with("gpgsig") && !line.starts_with("encoding"));
    }
    assert!(!world.dir.path().join("elsewhere").exists());
}

#[test]
fn what_banto_does_not_own_is_kept_and_a_link_is_not_read() {
    let world = World::new();
    let repository = world.clone_at("a.git");
    send(&repository, &[put("one", b"1"), put("two", b"2")]);

    let server = world.server();
    let head = world.head().unwrap();
    let blob = server.write_blob(b"foreign").unwrap();
    let below = server
        .write_tree(&[Entry::file(b"note.md".to_vec(), blob.clone())])
        .unwrap();
    let path: Vec<&str> = NS.split('/').collect();
    let mut folder = server.folder(&server.list(&head).unwrap(), &path).unwrap();
    folder.push(Entry {
        mode: "120000".into(),
        kind: "blob".into(),
        id: blob.clone(),
        name: b"link.md".to_vec(),
    });
    folder.push(Entry {
        mode: "040000".into(),
        kind: "tree".into(),
        id: below.clone(),
        name: b"sub.md".to_vec(),
    });
    folder.push(Entry::file(b"README".to_vec(), blob.clone()));
    // Names that differ only in case sit in one tree on every system.
    folder.push(Entry::file(b"ONE.md".to_vec(), blob.clone()));
    let mut root = server.list(&head).unwrap();
    root.push(Entry::file(b".gitattributes".to_vec(), blob.clone()));
    // Put the folder back with the additions.
    let at = replace_folder(&server, root, &path, &folder);
    let tree = server.write_tree(&at).unwrap();
    let mut command = server.git();
    command
        .args([
            "commit-tree",
            &tree,
            "-p",
            &head,
            "-m",
            "by hand",
            "--no-gpg-sign",
        ])
        .env("GIT_AUTHOR_NAME", "x")
        .env("GIT_AUTHOR_EMAIL", "x@x.invalid")
        .env("GIT_COMMITTER_NAME", "x")
        .env("GIT_COMMITTER_EMAIL", "x@x.invalid");
    let by_hand = server.runner.run(command, None, false).unwrap().line();
    server
        .local(&["update-ref", BRANCH_REF, &by_hand], None)
        .unwrap()
        .success()
        .unwrap();

    let head = repository.fetch().unwrap().unwrap();
    assert_eq!(head, by_hand);
    let side = repository.read_folder(&head, NS).unwrap();
    assert_eq!(side["link"], Found::Unreadable);
    assert_eq!(side["sub"], Found::Unreadable);
    assert_eq!(bytes_of(&side, "ONE"), b"foreign");
    assert_eq!(bytes_of(&side, "one"), b"1");
    assert!(!side.contains_key("README"));

    let commit = send(&repository, &[put("one", b"changed"), remove("two")]);
    let listed = world
        .server()
        .local(&["ls-tree", "-r", &commit], None)
        .unwrap()
        .line();
    for kept in [
        ".gitattributes",
        "project/README",
        "project/ONE.md",
        "project/sub.md/note.md",
        "120000",
    ] {
        assert!(listed.contains(kept), "{kept} in {listed}");
    }
    assert!(!listed.contains("two.md"));
}

#[test]
fn a_folder_with_nothing_left_is_removed_with_its_parents() {
    let world = World::new();
    let repository = world.clone_at("a.git");
    send(&repository, &[put("one", b"1")]);
    let commit = send(&repository, &[remove("one")]);
    let root = repository.list(&commit).unwrap();
    let names: Vec<&[u8]> = root.iter().map(|entry| entry.name.as_slice()).collect();
    assert_eq!(names, [MARKER.0.as_bytes()]);
}

#[test]
fn the_second_of_two_pushes_is_behind_and_succeeds_from_the_new_head() {
    let world = World::new();
    let (a, b) = (world.clone_at("a.git"), world.clone_at("b.git"));
    for round in ["from an empty repository", "from a head"] {
        let head_a = a.fetch().unwrap();
        let head_b = b.fetch().unwrap();
        let commit_a = a
            .commit(
                head_a.as_deref(),
                NS,
                &[put("a", round.as_bytes())],
                None,
                "a",
            )
            .unwrap();
        let commit_b = b
            .commit(
                head_b.as_deref(),
                NS,
                &[put("b", round.as_bytes())],
                None,
                "b",
            )
            .unwrap();
        assert_eq!(a.push(head_a.as_deref(), &commit_a).unwrap(), Pushed::Done);
        assert_eq!(
            b.push(head_b.as_deref(), &commit_b).unwrap(),
            Pushed::Behind
        );
        assert_eq!(world.head(), Some(commit_a));
        send(&b, &[put("b", round.as_bytes())]);
    }
}

#[test]
fn a_branch_taken_back_or_deleted_is_not_put_back() {
    let world = World::new();
    let repository = world.clone_at("a.git");
    let first = send(&repository, &[put("one", b"1")]);
    let second = send(&repository, &[put("two", b"2")]);
    let third = repository
        .commit(Some(&second), NS, &[put("three", b"3")], None, "3")
        .unwrap();

    let server = world.server();
    server
        .local(&["update-ref", BRANCH_REF, &first], None)
        .unwrap();
    assert_eq!(
        repository.push(Some(&second), &third).unwrap(),
        Pushed::Behind
    );
    assert_eq!(world.head().as_deref(), Some(first.as_str()));

    server
        .local(&["update-ref", "-d", BRANCH_REF], None)
        .unwrap();
    assert_eq!(
        repository.push(Some(&second), &third).unwrap(),
        Pushed::Behind
    );
    assert_eq!(world.head(), None);
}

#[test]
fn a_push_that_is_no_fast_forward_is_refused() {
    let world = World::new();
    let repository = world.clone_at("a.git");
    let first = send(&repository, &[put("one", b"1")]);
    let unrelated = repository
        .commit(None, NS, &[put("x", b"x")], None, "unrelated")
        .unwrap();
    let error = repository.push(Some(&first), &unrelated).unwrap_err();
    assert!(matches!(error, GitError::Other(_)), "{error:?}");
    assert_eq!(world.head(), Some(first));
}

#[test]
fn a_server_that_refuses_is_an_error_with_its_words_not_behind() {
    let world = World::new();
    let repository = world.clone_at("a.git");
    let first = send(&repository, &[put("one", b"1")]);
    let hooks = world.remote.join("hooks");
    std::fs::create_dir_all(&hooks).unwrap();
    script(
        &hooks.join("pre-receive"),
        "#!/bin/sh\necho 'the rule says no' >&2\nexit 1\n",
    );
    let hooks = hooks.to_string_lossy().into_owned();
    world
        .server()
        .local(&["config", "core.hooksPath", &hooks], None)
        .unwrap();
    let next = repository
        .commit(Some(&first), NS, &[put("two", b"2")], None, "2")
        .unwrap();
    match repository.push(Some(&first), &next) {
        Err(GitError::Other(words)) => assert!(words.contains("the rule says no"), "{words}"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_stop_between_commit_and_push_leaves_the_repository_to_be_sent_to_again() {
    let world = World::new();
    let repository = world.clone_at("a.git");
    let first = send(&repository, &[put("one", b"1")]);
    repository
        .commit(Some(&first), NS, &[put("two", b"2")], None, "lost")
        .unwrap();
    let lock = world.dir.path().join(format!("a.git/{TRACKING_REF}.lock"));
    std::fs::create_dir_all(lock.parent().unwrap()).unwrap();
    std::fs::write(lock, "").unwrap();

    let again = world.clone_at("a.git");
    assert_eq!(again.fetch().unwrap(), Some(first));
    send(&again, &[put("two", b"2")]);
}

#[test]
fn history_tells_an_old_commit_from_one_of_a_repository_made_anew() {
    let world = World::new();
    let repository = world.clone_at("a.git");
    let first = send(&repository, &[put("one", b"1")]);
    let second = send(&repository, &[put("two", b"2")]);
    assert!(repository.contains(&second, &first).unwrap());
    assert!(repository.contains(&second, &second).unwrap());
    assert!(!repository.contains(&first, &second).unwrap());
    assert!(!repository.contains(&second, &"0".repeat(40)).unwrap());
    assert!(!repository.contains(&second, "--all").unwrap());

    let anew = repository
        .commit(None, NS, &[put("x", b"x")], None, "anew")
        .unwrap();
    let server = world.server();
    // The clone's objects reach the server by a fetch from it.
    let clone = world
        .dir
        .path()
        .join("a.git")
        .to_string_lossy()
        .into_owned();
    server
        .local(&["update-ref", "-d", BRANCH_REF], None)
        .unwrap();
    repository
        .local(&["update-ref", "refs/heads/anew", &anew], None)
        .unwrap();
    server
        .local(
            &[
                "fetch",
                "--quiet",
                &clone,
                "refs/heads/anew:refs/heads/main",
            ],
            None,
        )
        .unwrap()
        .success()
        .unwrap();
    assert_eq!(repository.fetch().unwrap(), Some(anew.clone()));
    assert!(!repository.contains(&anew, &second).unwrap());
}

#[test]
fn a_repository_with_other_branches_only_is_not_bantos() {
    let world = World::new();
    let repository = world.clone_at("a.git");
    send(&repository, &[put("one", b"1")]);
    let server = world.server();
    let head = world.head().unwrap();
    server
        .local(&["update-ref", "refs/heads/trunk", &head], None)
        .unwrap();
    server
        .local(&["update-ref", "-d", BRANCH_REF], None)
        .unwrap();
    let error = repository.fetch().unwrap_err();
    assert!(matches!(error, GitError::NotBantos(_)), "{error:?}");
}

#[test]
fn no_repository_and_no_git_are_told_apart() {
    let world = World::new();
    let mut repository = world.clone_at("a.git");
    repository.url = world
        .dir
        .path()
        .join("absent")
        .to_string_lossy()
        .into_owned();
    let error = repository.fetch().unwrap_err();
    assert!(matches!(error, GitError::Unreachable(_)), "{error:?}");
    assert!(error.to_string().contains("absent"), "{error}");

    repository.runner.program = "banto-no-such-program".into();
    let error = repository.fetch().unwrap_err();
    assert!(matches!(error, GitError::NoGit(_)), "{error:?}");
}

#[test]
fn the_origin_is_read_as_it_is_written() {
    let world = World::new();
    let runner = world.runner();
    let work = world.dir.path().join("work");
    let git = |args: &[&str]| {
        let mut command = runner.command();
        // The setting up of this test is not what the operator's hooks are on.
        let mut hooks = OsString::from("core.hooksPath=");
        hooks.push(world.dir.path().join("no-hooks"));
        command.arg("-c").arg(hooks);
        command.arg("-C").arg(world.dir.path()).args(args);
        runner.run(command, None, false).unwrap().success().unwrap();
    };
    assert_eq!(origin_url_with(&runner, world.dir.path()).unwrap(), None);
    git(&["init", "--quiet", "work"]);
    assert_eq!(origin_url_with(&runner, &work).unwrap(), None);
    git(&[
        "-C",
        "work",
        "remote",
        "add",
        "origin",
        "gh:someone/project",
    ]);
    git(&[
        "-C",
        "work",
        "config",
        "url.git@github.com:.insteadOf",
        "gh:",
    ]);
    assert_eq!(
        origin_url_with(&runner, &work).unwrap().as_deref(),
        Some("gh:someone/project")
    );
}

#[test]
fn only_how_to_connect_and_where_the_settings_are_is_inherited_of_git() {
    for name in [
        "GIT_SSH",
        "GIT_SSH_COMMAND",
        "GIT_ASKPASS",
        "GIT_SSL_CAINFO",
        "GIT_CONFIG_GLOBAL",
        "GIT_CONFIG_KEY_0",
        "GIT_AUTHOR_NAME",
        "GIT_AUTHOR_EMAIL",
        "GIT_COMMITTER_NAME",
        "GIT_COMMITTER_EMAIL",
        "SSH_AUTH_SOCK",
        "HOME",
    ] {
        assert!(keeps_variable(OsStr::new(name)), "{name}");
    }
    for name in [
        "GIT_DIR",
        "GIT_INDEX_FILE",
        "GIT_WORK_TREE",
        "GIT_AUTHOR_DATE",
        "GIT_COMMITTER_DATE",
        "GIT_NAMESPACE",
        "GIT_CONFIG_PARAMETERS",
        "GIT_TRACE",
        "=C:",
    ] {
        assert!(!keeps_variable(OsStr::new(name)), "{name}");
    }
}

// Asked of git, since whether it could make an address up is the machine's
// doing: it cannot where the host has no domain.
#[test]
fn git_is_told_to_make_up_no_address() {
    let world = World::new();
    let repository = world.clone_at("a.git");
    repository.prepare().unwrap();
    let value = repository
        .local(&["config", "--bool", "user.useConfigOnly"], None)
        .unwrap()
        .line();
    assert_eq!(value, "true");
}

#[test]
fn a_password_is_taken_out_of_gits_words() {
    for (from, to) in [
        (
            "fatal: unable to access 'https://me:pw@host/x.git/': no",
            "fatal: unable to access 'https://host/x.git/': no",
        ),
        ("https://token@host/x", "https://host/x"),
        ("https://me:p@ss@host/x", "https://host/x"),
        ("ssh://git:pw@host:22/x", "ssh://host:22/x"),
        ("ssh://git@host/x", "ssh://git@host/x"),
        (
            "a http://u:p@one/ b https://v@two",
            "a http://one/ b https://two",
        ),
        ("git@host:x", "git@host:x"),
    ] {
        assert_eq!(scrub(from), to);
    }
}

/// Every hook `git` runs by name; the operator's fail.
const HOOKS: [&str; 24] = [
    "applypatch-msg",
    "pre-applypatch",
    "post-applypatch",
    "pre-commit",
    "pre-merge-commit",
    "prepare-commit-msg",
    "commit-msg",
    "post-commit",
    "pre-rebase",
    "post-checkout",
    "post-merge",
    "pre-push",
    "pre-receive",
    "update",
    "proc-receive",
    "post-receive",
    "post-update",
    "reference-transaction",
    "push-to-checkout",
    "pre-auto-gc",
    "post-rewrite",
    "sendemail-validate",
    "fsmonitor-watchman",
    "post-index-change",
];

/// Another name for the repository, rewritten by the operator's `insteadOf`.
const ALIAS: &str = "banto-alias:memories";

#[test]
fn a_push_goes_where_the_fetch_looked_whatever_the_operator_rewrites() {
    let world = World::new();
    for (clone, url) in [("a.git", world.url()), ("b.git", ALIAS.to_string())] {
        let mut repository = world.clone_at(clone);
        repository.url = url;
        let parent = repository.fetch().unwrap();
        let commit = repository
            .commit(
                parent.as_deref(),
                "project",
                &[],
                Some(("m", clone.as_bytes())),
                clone,
            )
            .unwrap();
        assert_eq!(
            repository.push(parent.as_deref(), &commit).unwrap(),
            Pushed::Done
        );
        assert_eq!(repository.fetch().unwrap(), Some(commit));
    }
    world.assert_nothing_reached_the_decoy();
}

#[test]
fn a_remote_of_the_operators_by_the_same_name_stops_the_push() {
    let world = World::new();
    world.configure(&format!(
        "[remote \"banto-sync\"]\n url = {decoy}\n pushurl = {decoy}\n",
        decoy = quoted(&world.decoy())
    ));
    let repository = world.clone_at("a.git");
    assert_eq!(repository.fetch().unwrap(), None);
    let commit = repository
        .commit(None, "project", &[], Some(("m", b"x")), "m")
        .unwrap();
    let error = repository.push(None, &commit).unwrap_err();
    assert!(error.to_string().contains("remote.banto-sync"), "{error}");
    assert_eq!(repository.fetch().unwrap(), None);
    world.assert_nothing_reached_the_decoy();
}

/// A path as `sh` reads it inside single quotes, on Windows too.
fn for_sh(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

#[test]
fn a_connection_that_hangs_is_stopped_with_what_it_started() {
    let world = World::new();
    let (began, outlived) = (
        world.dir.path().join("began"),
        world.dir.path().join("outlived"),
    );
    let mut repository = world.clone_at("a.git");
    repository.url = "ssh://nobody.invalid/x".to_string();
    // Two processes below `git`: the shell it runs, and the `sleep` that one
    // waits for. The second file is written only if the shell lives on.
    let hang = format!(
        "echo > '{}'; sleep 6; echo > '{}'; true",
        for_sh(&began),
        for_sh(&outlived)
    );
    repository
        .runner
        .inherited
        .push(("GIT_SSH_COMMAND".into(), hang.into()));
    repository.runner.timeout = Duration::from_secs(3);
    let started = Instant::now();
    let error = repository.fetch().unwrap_err();
    assert!(matches!(error, GitError::TimedOut(_)), "{error:?}");
    assert!(started.elapsed() < Duration::from_secs(6), "{error}");
    assert!(began.exists(), "stopped before the connection was tried");
    thread::sleep(Duration::from_secs(8).saturating_sub(started.elapsed()));
    assert!(!outlived.exists(), "what `git` started went on");
}

#[test]
fn ssh_is_told_not_to_ask_unless_the_operator_says_how_it_runs() {
    let world = World::new();
    let seen = world.dir.path().join("seen");
    let fake = world.dir.path().join("fake-ssh");
    // Read by `sh`, never executed as a file.
    let mut body = format!("echo \"$@\" >> '{}'\n", for_sh(&seen));
    if cfg!(unix) {
        body.push_str(&format!("ps -o tty= -p $$ >> '{}'\n", for_sh(&seen)));
    }
    body.push_str("exit 255\n");
    std::fs::write(&fake, body).unwrap();

    let mut repository = world.clone_at("a.git");
    repository.url = "ssh://nobody.invalid/x".to_string();
    repository.prepare().unwrap();
    let command = repository.remote().unwrap();
    let set = command
        .get_envs()
        .find(|(name, _)| *name == "GIT_SSH_COMMAND")
        .and_then(|(_, value)| value);
    assert_eq!(set, Some(OsStr::new("ssh -o BatchMode=yes")));

    let own = format!("sh '{}'", for_sh(&fake));
    repository
        .runner
        .inherited
        .push(("GIT_SSH_COMMAND".into(), own.into()));
    let error = repository.fetch().unwrap_err();
    assert!(matches!(error, GitError::Unreachable(_)), "{error:?}");
    let seen = std::fs::read_to_string(seen).unwrap();
    assert!(seen.contains("nobody.invalid"), "{seen}");
    assert!(!seen.contains("BatchMode"), "{seen}");
    // No controlling terminal to ask on.
    if cfg!(unix) {
        assert!(
            seen.lines().any(|line| line.trim_start().starts_with('?')),
            "{seen}"
        );
    }
}

/// By hand, since it needs a network and a key:
/// `BANTO_SYNC_TEST_URL=<a repository with a main> cargo test -p banto-io
/// real_remote -- --ignored --nocapture`. Reads only.
#[test]
#[ignore = "talks to a real remote"]
fn a_real_remote_is_read_and_a_missing_one_says_so() {
    let url = std::env::var("BANTO_SYNC_TEST_URL").expect("BANTO_SYNC_TEST_URL");
    let dir = tempfile::tempdir().unwrap();
    let repository = GitRepository::new(dir.path().join("a.git"), url.clone(), false);
    let started = Instant::now();
    let head = repository
        .fetch()
        .unwrap()
        .expect("a repository with a main");
    println!("fetched {head} in {:?}", started.elapsed());
    assert!(repository.contains(&head, &head).unwrap());

    let missing = format!("{}-no-such-repository.git", url.trim_end_matches(".git"));
    let repository = GitRepository::new(dir.path().join("b.git"), missing, false);
    let error = repository.fetch().unwrap_err();
    println!("{error}");
    assert!(matches!(error, GitError::Unreachable(_)), "{error:?}");
}

#[test]
fn an_extension_in_another_case_in_the_repository_is_not_a_memory_deleted() {
    let world = World::new();
    let repository = world.clone_at("a.git");
    let first = send(&repository, &[put("m1", b"1"), put("m2", b"2")]);

    // As `git mv m1.md m1.MD` by hand leaves it.
    let path = components(NS).unwrap();
    let root = repository.list(&first).unwrap();
    let mut folder = repository.folder(&root, &path).unwrap();
    for entry in &mut folder {
        if entry.name == b"m1.md" {
            entry.name = b"m1.MD".to_vec();
        }
    }
    let root = replace_folder(&repository, root, &path, &folder);
    let tree = repository.write_tree(&root).unwrap();
    let by_hand = [
        "-c",
        "user.name=by hand",
        "-c",
        "user.email=someone@example.invalid",
        "commit-tree",
        &tree,
        "-p",
        &first,
        "-m",
        "by hand",
    ];
    let renamed = repository.local(&by_hand, None);
    let renamed = renamed.unwrap().success().unwrap().line();

    let side = repository.read_folder(&renamed, NS).unwrap();
    assert_eq!(side.get("m1"), Some(&Found::Unreadable));
    assert_eq!(bytes_of(&side, "m2"), b"2");
    for change in [put("m1", b"new"), remove("m1")] {
        let made = repository.commit(Some(&renamed), NS, &[change], None, "sync");
        assert!(matches!(made, Err(GitError::Other(_))), "{made:?}");
    }
}

#[test]
fn a_push_that_runs_out_of_time_looks_at_the_branch_again() {
    let world = World::new();
    let mut repository = world.clone_at("a.git");
    let first = send(&repository, &[put("one", b"1")]);
    let next = repository
        .commit(Some(&first), NS, &[put("two", b"2")], None, "2")
        .unwrap();
    repository.runner.timeout = Duration::from_secs(5);
    let hooks = world.remote.join("hooks");
    std::fs::create_dir_all(&hooks).unwrap();

    // Before the branch moves: nothing was taken.
    script(&hooks.join("pre-receive"), "#!/bin/sh\nsleep 15\nexit 1\n");
    let pushed = repository.push(Some(&first), &next);
    assert!(matches!(pushed, Err(GitError::TimedOut(_))), "{pushed:?}");
    std::fs::remove_file(hooks.join("pre-receive")).unwrap();

    // After it: the server has the commit, and only the answer is missing.
    script(&hooks.join("post-receive"), "#!/bin/sh\nsleep 15\n");
    assert_eq!(repository.push(Some(&first), &next).unwrap(), Pushed::Done);
    assert_eq!(world.head(), Some(next.clone()));

    // Taken, and another machine's commit is on top before the second look.
    let last = repository
        .commit(Some(&next), NS, &[put("three", b"3")], None, "3")
        .unwrap();
    let on_top = "#!/bin/sh\n\
        export GIT_AUTHOR_NAME=other GIT_AUTHOR_EMAIL=other@example.invalid\n\
        export GIT_COMMITTER_NAME=other GIT_COMMITTER_EMAIL=other@example.invalid\n\
        git update-ref refs/heads/main \"$(git commit-tree 'main^{tree}' -p main -m other)\"\n\
        sleep 15\n";
    script(&hooks.join("post-receive"), on_top);
    let pushed = repository.push(Some(&next), &last);
    assert!(matches!(pushed, Err(GitError::MaybeSent(_))), "{pushed:?}");
    let head = world.head().unwrap();
    assert_ne!(head, last);
    assert_ne!(head, next);
}

#[test]
fn a_commit_says_nothing_of_the_time_zone_it_was_made_in() {
    let world = World::new();
    let mut repository = world.clone_at("a.git");
    repository
        .runner
        .inherited
        .push(("TZ".into(), "XXX-9".into()));
    let commit = send(&repository, &[put("one", b"1")]);
    let object = repository
        .local(&["cat-file", "commit", &commit], None)
        .unwrap()
        .success()
        .unwrap();
    let object = String::from_utf8(object.stdout).unwrap();
    let dated: Vec<&str> = object
        .lines()
        .filter(|line| line.starts_with("author ") || line.starts_with("committer "))
        .collect();
    assert_eq!(dated.len(), 2, "{object}");
    assert!(
        dated.iter().all(|line| line.ends_with(" +0000")),
        "{object}"
    );
}
