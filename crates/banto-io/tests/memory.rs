//! The shared memory against a real filesystem. The repositories are laid out by
//! hand as git 2.53 writes them, so no `git` has to be installed or configured.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Barrier;
use std::thread;

use banto_core::memory::MemoryError;
use banto_core::memory::project::{Exclusion, ProjectIndex};
use banto_core::memory::tools::{
    ForgetRequest, ListRequest, ReadRequest, SaveRequest, SaveResponse, SearchRequest,
};
use banto_io::data_dir::DataDir;
use banto_io::memory::{
    ProjectLocation, ProjectLookup, ProjectMemory, ProjectResolution, StoreError, locate_project,
    lookup_project_with_home, path_rules, resolve_or_register_project,
    resolve_or_register_project_with_home,
};
use tempfile::TempDir;

/// A throwaway world: banto's data directory, a home and a place for projects.
struct World {
    temp: TempDir,
}

impl World {
    fn new() -> Self {
        let world = Self {
            temp: tempfile::tempdir().unwrap(),
        };
        fs::create_dir_all(world.home()).unwrap();
        world
    }

    fn data_dir(&self) -> DataDir {
        DataDir::new(self.temp.path().join("data"))
    }

    fn home(&self) -> PathBuf {
        self.temp.path().join("home")
    }

    fn dir(&self, path: &str) -> PathBuf {
        let dir = self.temp.path().join(path);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn resolve(&self, cwd: &Path) -> ProjectResolution {
        resolve_or_register_project_with_home(&self.data_dir(), cwd, Some(&self.home()))
    }

    /// The id and root of the project `cwd` is in.
    fn project(&self, cwd: &Path) -> (String, String) {
        match self.resolve(cwd) {
            ProjectResolution::Resolved { project_id, root } => (project_id, root),
            other => panic!("{}: {other:?}", cwd.display()),
        }
    }

    fn memory(&self) -> ProjectMemory {
        ProjectMemory::open(&self.data_dir(), "p1").unwrap()
    }

    fn memory_file(&self, name: &str) -> PathBuf {
        self.data_dir().project_memory_dir("p1").unwrap().join(name)
    }
}

/// `path` as a project root is spelled.
fn spelled(path: &Path) -> String {
    path_rules().clean(path.canonicalize().unwrap().to_str().unwrap())
}

fn write(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

/// A linked worktree at `checkout` of the repository whose git directory is
/// `common`.
fn link_worktree(common: &Path, checkout: &Path, name: &str) {
    let gitdir = common.join("worktrees").join(name);
    write(&gitdir.join("commondir"), "../..\n");
    let dot_git = checkout.join(".git");
    write(&gitdir.join("gitdir"), &format!("{}\n", dot_git.display()));
    write(&dot_git, &format!("gitdir: {}\n", gitdir.display()));
}

// --- which project a directory is ---------------------------------------------

#[test]
fn a_subdirectory_belongs_to_the_repository_above_it() {
    let world = World::new();
    let repo = world.dir("code/app");
    world.dir("code/app/.git");
    let (id, root) = world.project(&repo);
    assert_eq!(root, spelled(&repo));
    assert_eq!(world.project(&world.dir("code/app/src/deep")), (id, root));
}

#[test]
fn a_worktree_shares_the_project_of_its_repository() {
    let world = World::new();
    let repo = world.dir("code/app");
    let other = world.dir("elsewhere/app-fix");
    link_worktree(&world.dir("code/app/.git"), &other, "app-fix");
    let worktree = world.project(&world.dir("elsewhere/app-fix/src"));
    assert_eq!(worktree.1, spelled(&repo));
    assert_eq!(world.project(&repo), worktree);
}

#[test]
fn a_worktree_of_a_bare_repository_belongs_to_it_and_not_to_its_parent() {
    let world = World::new();
    let bare = world.dir("code/repo.git");
    let (first, second) = (world.dir("trees/one"), world.dir("trees/two"));
    link_worktree(&bare, &first, "one");
    link_worktree(&bare, &second, "two");
    let project = world.project(&first);
    assert_eq!(project.1, spelled(&bare));
    assert_eq!(world.project(&second), project);
    assert_ne!(world.project(&world.dir("code")).0, project.0);
}

#[test]
fn a_worktree_git_wrote_with_relative_paths_shares_the_project() {
    let world = World::new();
    let repo = world.dir("code/app");
    let other = world.dir("code/app-fix");
    let gitdir = world.dir("code/app/.git/worktrees/app-fix");
    write(&gitdir.join("commondir"), "../..\n");
    write(&gitdir.join("gitdir"), "../../../../app-fix/.git\n");
    write(
        &other.join(".git"),
        "gitdir: ../app/.git/worktrees/app-fix\n",
    );
    assert_eq!(world.project(&other), world.project(&repo));
}

#[test]
fn a_git_file_cannot_take_another_repositorys_project_by_its_own_say_so() {
    let world = World::new();
    let victim = world.dir("code/victim");
    let common = world.dir("code/victim/.git");
    link_worktree(&common, &world.dir("trees/real"), "real");
    let victim = world.project(&victim);
    let pointing_at = |dir: &Path, gitdir: &Path| {
        write(
            &dir.join(".git"),
            &format!("gitdir: {}\n", gitdir.display()),
        );
    };
    let is_its_own = |dir: &Path| {
        let project = world.project(dir);
        assert_eq!(project.1, spelled(dir));
        assert_ne!(project.0, victim.0);
    };

    // At the git directory of a worktree that is somewhere else.
    let borrowed = world.dir("unpacked/borrowed");
    pointing_at(&borrowed, &common.join("worktrees/real"));
    is_its_own(&borrowed);

    // At one with nothing to say whose it is.
    let unnamed = world.dir("unpacked/unnamed");
    write(&common.join("worktrees/unnamed/commondir"), "../..\n");
    pointing_at(&unnamed, &common.join("worktrees/unnamed"));
    is_its_own(&unnamed);

    // At one of its own making, which names the repository and names it back.
    let forged = world.dir("unpacked/forged");
    let gitdir = world.dir("unpacked/forged/fake");
    write(
        &gitdir.join("commondir"),
        &format!("{}\n", common.display()),
    );
    write(
        &gitdir.join("gitdir"),
        &format!("{}\n", forged.join(".git").display()),
    );
    pointing_at(&forged, &gitdir);
    is_its_own(&forged);
}

#[cfg(unix)]
#[test]
fn a_common_directory_that_may_not_be_looked_at_is_an_error_and_no_guess() {
    use std::os::unix::fs::PermissionsExt as _;

    let world = World::new();
    let locked = world.dir("locked");
    let checkout = world.dir("code/app");
    let gitdir = world.dir("code/gitdir");
    write(&gitdir.join("commondir"), "../../locked/repo/.git\n");
    write(
        &checkout.join(".git"),
        &format!("gitdir: {}\n", gitdir.display()),
    );
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
    // Root looks anyway, and then there is nothing to see here.
    let found = fs::read_dir(&locked)
        .is_err()
        .then(|| locate_project(&checkout, None));
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o700)).unwrap();
    if let Some(found) = found {
        assert!(matches!(found, Err(StoreError::Io { .. })), "{found:?}");
    }
}

#[cfg(unix)]
#[test]
fn a_memory_that_is_a_link_is_counted_and_its_target_left_alone() {
    let world = World::new();
    let memory = world.memory();
    let saved = memory.save(request("kept", "body")).unwrap();
    let outside = world.dir("outside").join("target.md");
    let text = fs::read_to_string(world.memory_file(&format!("{}.md", saved.id))).unwrap();
    let text = text.replace(&saved.id, "linked");
    write(&outside, &text);
    std::os::unix::fs::symlink(&outside, world.memory_file("linked.md")).unwrap();
    std::os::unix::fs::symlink(world.temp.path().join("gone"), world.memory_file("dead.md"))
        .unwrap();

    let listed = memory.list(&ListRequest::default()).unwrap();
    assert_eq!(listed.items.len(), 1);
    assert_eq!(listed.skipped_corrupt, 2);
    let read = read_one(&memory, "linked");
    assert_eq!(read.corrupt, ["linked"]);
    assert!(read.items.is_empty());

    let revision = banto_core::memory::id::compute_revision(text.as_bytes());
    let change = SaveRequest {
        id: Some("linked".to_string()),
        expected_revision: Some(revision.clone()),
        ..request("changed", "changed")
    };
    let corrupt = MemoryError::CorruptExisting {
        id: "linked".to_string(),
    };
    assert_eq!(refusal(memory.save(change)), corrupt);
    let forget = ForgetRequest {
        id: "linked".to_string(),
        expected_revision: revision,
    };
    assert_eq!(refusal(memory.forget(&forget)), corrupt);
    assert_eq!(fs::read_to_string(&outside).unwrap(), text);
    assert!(world.memory_file("linked.md").is_symlink());
}

#[cfg(unix)]
#[test]
fn nothing_is_written_through_a_project_directory_or_lock_that_is_a_link() {
    let world = World::new();
    let outside = world.dir("outside");
    let dir = world.data_dir().project_memory_dir("p1").unwrap();
    fs::create_dir_all(dir.parent().unwrap()).unwrap();
    std::os::unix::fs::symlink(&outside, &dir).unwrap();
    let memory = world.memory();
    let refused = |memory: &ProjectMemory| {
        let saved = memory.save(request("title", "body"));
        assert!(matches!(saved, Err(StoreError::Io { .. })), "{saved:?}");
        assert!(memory.list(&ListRequest::default()).is_err());
    };
    refused(&memory);
    assert_eq!(fs::read_dir(&outside).unwrap().count(), 0);

    fs::remove_file(&dir).unwrap();
    fs::create_dir(&dir).unwrap();
    std::os::unix::fs::symlink(outside.join("lock"), dir.join(".lock")).unwrap();
    refused(&memory);
    assert_eq!(fs::read_dir(&outside).unwrap().count(), 0);
}

#[test]
fn a_submodule_is_a_project_of_its_own() {
    let world = World::new();
    let repo = world.dir("code/super");
    let sub = world.dir("code/super/libs/sub");
    world.dir("code/super/.git/modules/libs/sub");
    write(&sub.join(".git"), "gitdir: ../../.git/modules/libs/sub\n");
    let (outer, inner) = (world.project(&repo), world.project(&sub));
    assert_eq!(inner.1, spelled(&sub));
    assert_ne!(inner.0, outer.0);
}

#[test]
fn a_git_file_that_leads_nowhere_leaves_its_directory_a_repository() {
    let world = World::new();
    for (name, content) in [
        ("garbage", "not a git file\n"),
        ("missing", "gitdir: ../nowhere\n"),
        ("empty", ""),
        ("to-a-file", "gitdir: ../garbage/.git\n"),
    ] {
        let dir = world.dir(&format!("code/{name}"));
        write(&dir.join(".git"), content);
        assert_eq!(
            locate_project(&world.dir(&format!("code/{name}/sub")), None).unwrap(),
            ProjectLocation::Project {
                root: spelled(&dir),
                is_git_repo: true
            },
            "{name}"
        );
    }
}

#[test]
fn a_directory_outside_git_is_its_own_project() {
    let world = World::new();
    let dir = world.dir("notes");
    assert_eq!(
        locate_project(&dir, Some(&world.home())).unwrap(),
        ProjectLocation::Project {
            root: spelled(&dir),
            is_git_repo: false
        }
    );
    assert_ne!(
        world.project(&dir).0,
        world.project(&world.dir("notes/sub")).0
    );
}

#[test]
fn the_home_has_memory_only_as_a_repository() {
    let world = World::new();
    assert!(matches!(
        world.resolve(&world.home()),
        ProjectResolution::Excluded(Exclusion::HomeWithoutGit)
    ));
    assert!(
        !world.data_dir().memories_dir().exists(),
        "nothing is written"
    );
    world.project(&world.dir("home/work"));
    world.dir("home/.git");
    assert_eq!(world.project(&world.home()).1, spelled(&world.home()));
}

/// The home the machine names, which no other test here passes: on Windows no
/// scenario can stand another in for it. Only reads it; what would be written
/// goes to the throwaway data directory.
#[test]
fn the_home_the_machine_names_is_excluded_unless_it_is_a_repository() {
    let Some(home) = dirs::home_dir().filter(|home| home.is_dir()) else {
        return;
    };
    if home.ancestors().any(|dir| dir.join(".git").exists()) {
        return;
    }
    let world = World::new();
    let resolved = resolve_or_register_project(&world.data_dir(), &home);
    assert!(
        matches!(resolved, ProjectResolution::Excluded(_)),
        "{resolved:?}"
    );
}

#[cfg(unix)]
#[test]
fn a_home_reached_through_a_link_is_still_the_home() {
    let world = World::new();
    let link = world.temp.path().join("linked-home");
    std::os::unix::fs::symlink(world.home(), &link).unwrap();
    for (cwd, home) in [(world.home(), link.clone()), (link, world.home())] {
        assert_eq!(
            locate_project(&cwd, Some(&home)).unwrap(),
            ProjectLocation::Excluded(Exclusion::HomeWithoutGit)
        );
    }
}

#[test]
fn a_filesystem_root_and_what_is_no_directory_get_no_project() {
    let world = World::new();
    let root = world.temp.path().canonicalize().unwrap();
    let root = root.ancestors().last().unwrap();
    assert!(matches!(
        world.resolve(root),
        ProjectResolution::Excluded(Exclusion::FilesystemRoot)
    ));
    let file = world.temp.path().join("file");
    write(&file, "x");
    for gone in [world.temp.path().join("absent"), file.join("under"), file] {
        assert!(
            matches!(world.resolve(&gone), ProjectResolution::NotADirectory),
            "{}",
            gone.display()
        );
    }
}

// --- projects.toml --------------------------------------------------------------

#[test]
fn many_at_once_register_one_project() {
    let world = World::new();
    let dir = world.dir("code/app");
    let start = Barrier::new(16);
    let ids: HashSet<String> = thread::scope(|scope| {
        let threads: Vec<_> = (0..16)
            .map(|_| {
                scope.spawn(|| {
                    start.wait();
                    world.project(&dir).0
                })
            })
            .collect();
        threads.into_iter().map(|t| t.join().unwrap()).collect()
    });
    assert_eq!(ids.len(), 1, "{ids:?}");
    let text = fs::read_to_string(world.data_dir().project_index_path()).unwrap();
    let index = ProjectIndex::parse(&text).unwrap();
    assert_eq!(index.projects.len(), 1, "{text}");
    assert_eq!(
        index.projects[ids.iter().next().unwrap()].root,
        spelled(&dir)
    );
}

#[test]
fn an_index_that_cannot_be_read_is_left_as_it_is() {
    let world = World::new();
    let path = world.data_dir().project_index_path();
    write(&path, "version = 9\n");
    assert!(matches!(
        world.resolve(&world.dir("code")),
        ProjectResolution::Failed(StoreError::Index(_))
    ));
    assert_eq!(fs::read_to_string(&path).unwrap(), "version = 9\n");
}

// --- the memories ---------------------------------------------------------------

fn request(title: &str, content: &str) -> SaveRequest {
    SaveRequest {
        title: title.to_string(),
        description: "what it is".to_string(),
        content: content.to_string(),
        ..SaveRequest::default()
    }
}

fn update(of: &SaveResponse, content: &str) -> SaveRequest {
    SaveRequest {
        id: Some(of.id.clone()),
        expected_revision: Some(of.revision.clone()),
        ..request("Updated", content)
    }
}

fn read_one(memory: &ProjectMemory, id: &str) -> banto_core::memory::tools::ReadResponse {
    memory
        .read(&ReadRequest {
            ids: vec![id.to_string()],
        })
        .unwrap()
}

fn refusal<T: std::fmt::Debug>(result: Result<T, StoreError>) -> MemoryError {
    match result {
        Err(StoreError::Memory(error)) => error,
        other => panic!("{other:?}"),
    }
}

fn search_for(memory: &ProjectMemory, query: &str) -> banto_core::memory::tools::SearchResponse {
    memory
        .search(&SearchRequest {
            query: Some(query.to_string()),
            ..SearchRequest::default()
        })
        .unwrap()
}

#[test]
fn a_memory_is_saved_listed_found_read_updated_and_forgotten() {
    let world = World::new();
    let memory = world.memory();
    assert!(
        memory
            .list(&ListRequest::default())
            .unwrap()
            .items
            .is_empty()
    );

    let saved = memory.save(request("Build", "run cargo build")).unwrap();
    let listed = memory.list(&ListRequest::default()).unwrap();
    assert_eq!(listed.items.len(), 1);
    assert_eq!(listed.items[0].id, saved.id);
    assert_eq!(listed.items[0].revision, saved.revision);
    assert_eq!(search_for(&memory, "cargo").items[0].memory.id, saved.id);
    let read = read_one(&memory, &saved.id);
    assert_eq!(read.items[0].content, "run cargo build");
    assert_eq!(read.items[0].created_at, saved.updated_at);

    let updated = memory.save(update(&saved, "run cargo test")).unwrap();
    assert_eq!(updated.id, saved.id);
    assert_ne!(updated.revision, saved.revision);
    let read = read_one(&memory, &saved.id);
    assert_eq!(read.items[0].content, "run cargo test");
    assert_eq!(read.items[0].created_at, saved.updated_at);

    let forget = |revision: &str| {
        memory.forget(&ForgetRequest {
            id: saved.id.clone(),
            expected_revision: revision.to_string(),
        })
    };
    assert_eq!(
        refusal(forget(&saved.revision)),
        MemoryError::RevisionMismatch {
            current_revision: Some(updated.revision.clone())
        }
    );
    forget(&updated.revision).unwrap();
    assert_eq!(
        read_one(&memory, &saved.id).missing,
        std::slice::from_ref(&saved.id)
    );
    assert_eq!(
        refusal(forget(&updated.revision)),
        MemoryError::NotFound {
            id: saved.id.clone()
        }
    );
    assert_eq!(
        refusal(memory.save(update(&updated, "again"))),
        MemoryError::RevisionMismatch {
            current_revision: None
        }
    );
}

#[test]
fn an_edit_by_hand_is_seen_before_it_can_be_written_over() {
    let world = World::new();
    let memory = world.memory();
    let saved = memory.save(request("Title", "banto wrote this")).unwrap();
    let path = world.memory_file(&format!("{}.md", saved.id));
    let edited = fs::read_to_string(&path)
        .unwrap()
        .replace("banto wrote", "a person wrote");
    fs::write(&path, &edited).unwrap();

    let current = read_one(&memory, &saved.id).items[0].revision.clone();
    assert_eq!(
        refusal(memory.save(update(&saved, "over it"))),
        MemoryError::RevisionMismatch {
            current_revision: Some(current)
        }
    );
    assert_eq!(fs::read_to_string(&path).unwrap(), edited);
}

#[test]
fn a_broken_file_is_counted_and_never_written_over() {
    let world = World::new();
    let memory = world.memory();
    let saved = memory.save(request("Good", "findable")).unwrap();
    let broken = world.memory_file("broken.md");
    fs::write(&broken, "+++\nfindable, but not TOML\n+++\n").unwrap();
    // Neither is looked at, so neither is counted.
    fs::write(world.memory_file(".tmp-0123"), "half").unwrap();
    fs::write(world.memory_file(".tmp-0123.md"), "half").unwrap();
    fs::write(world.memory_file("notes.txt"), "findable").unwrap();
    fs::create_dir(world.memory_file("folder.md")).unwrap();

    let listed = memory.list(&ListRequest::default()).unwrap();
    assert_eq!((listed.items.len(), listed.skipped_corrupt), (1, 1));
    let found = search_for(&memory, "findable");
    assert_eq!((found.items.len(), found.skipped_corrupt), (1, 1));
    assert_eq!(read_one(&memory, "broken").corrupt, ["broken"]);

    let aimed = SaveResponse {
        id: "broken".to_string(),
        ..saved
    };
    let id = "broken".to_string();
    assert_eq!(
        refusal(memory.save(update(&aimed, "over it"))),
        MemoryError::CorruptExisting { id: id.clone() }
    );
    assert_eq!(
        refusal(memory.forget(&ForgetRequest {
            id: id.clone(),
            expected_revision: aimed.revision,
        })),
        MemoryError::CorruptExisting { id }
    );
    assert!(broken.exists());
}

/// What the directory lists decides, so this holds on a volume that would open
/// `N1.md` for `n1.md` too.
#[test]
fn an_id_in_another_case_is_another_id() {
    let world = World::new();
    let memory = world.memory();
    let saved = memory.save(request("Title", "body")).unwrap();
    let lower = SaveResponse {
        id: saved.id.to_ascii_lowercase(),
        ..saved.clone()
    };
    assert_eq!(
        read_one(&memory, &lower.id).missing,
        std::slice::from_ref(&lower.id)
    );
    assert_eq!(
        refusal(memory.save(update(&lower, "over it"))),
        MemoryError::RevisionMismatch {
            current_revision: None
        }
    );
    assert_eq!(
        refusal(memory.forget(&ForgetRequest {
            id: lower.id.clone(),
            expected_revision: lower.revision.clone(),
        })),
        MemoryError::NotFound { id: lower.id }
    );
    assert_eq!(read_one(&memory, &saved.id).items[0].content, "body");
}

#[test]
fn an_id_that_is_no_file_name_is_refused_before_any_file_is_touched() {
    let world = World::new();
    let memory = world.memory();
    for bad in ["../x", r"..\x", "a/b", "CON", "nul", "COM1", ".tmp-x", ""] {
        let invalid = |error| matches!(error, MemoryError::InvalidId { .. });
        let aimed = SaveResponse {
            id: bad.to_string(),
            revision: "r".to_string(),
            updated_at: String::new(),
        };
        assert!(
            invalid(refusal(memory.read(&ReadRequest {
                ids: vec![bad.to_string()]
            }))),
            "{bad:?}"
        );
        assert!(
            invalid(refusal(memory.save(update(&aimed, "c")))),
            "{bad:?}"
        );
        assert!(
            invalid(refusal(memory.forget(&ForgetRequest {
                id: bad.to_string(),
                expected_revision: "r".to_string(),
            }))),
            "{bad:?}"
        );
        assert!(
            invalid(refusal(ProjectMemory::open(&world.data_dir(), bad))),
            "{bad:?}"
        );
    }
    assert!(!world.data_dir().memories_dir().exists());
}

#[test]
fn readers_see_whole_memories_while_a_writer_changes_one() {
    let world = World::new();
    let memory = world.memory();
    let first = memory.save(request("Title", &"a".repeat(8_000))).unwrap();
    // A fixed number of rounds each, so that a failure on one side cannot leave
    // the other looping.
    thread::scope(|scope| {
        scope.spawn(|| {
            let mut current = first.clone();
            for round in 0..40 {
                let letter = if round % 2 == 0 { "b" } else { "a" };
                current = memory
                    .save(update(&current, &letter.repeat(8_000)))
                    .unwrap();
            }
        });
        for _ in 0..4 {
            scope.spawn(|| {
                for _ in 0..40 {
                    let listed = memory.list(&ListRequest::default()).unwrap();
                    assert_eq!((listed.items.len(), listed.skipped_corrupt), (1, 0));
                    assert_eq!(read_one(&memory, &first.id).items[0].content.len(), 8_000);
                }
            });
        }
    });
}

#[test]
fn writers_at_once_keep_every_memory() {
    let world = World::new();
    let memory = world.memory();
    thread::scope(|scope| {
        for n in 0..8 {
            let memory = &memory;
            scope.spawn(move || memory.save(request(&format!("m{n}"), "c")).unwrap());
        }
    });
    assert_eq!(memory.list(&ListRequest::default()).unwrap().items.len(), 8);
}

// --- reading without making anything ----------------------------------------------

/// Every path under `dir`, with what is in each file: two equal snapshots are two
/// equal trees.
fn tree(dir: &Path) -> Vec<(PathBuf, Option<Vec<u8>>)> {
    fn walk(dir: &Path, found: &mut Vec<(PathBuf, Option<Vec<u8>>)>) {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries {
            let path = entry.unwrap().path();
            if path.is_dir() {
                found.push((path.clone(), None));
                walk(&path, found);
            } else {
                found.push((path.clone(), Some(fs::read(&path).unwrap())));
            }
        }
    }
    let mut found = Vec::new();
    walk(dir, &mut found);
    found.sort();
    found
}

fn lookup(world: &World, cwd: &Path) -> Result<ProjectLookup, StoreError> {
    lookup_project_with_home(&world.data_dir(), cwd, Some(&world.home()))
}

#[test]
fn a_lookup_finds_a_registered_project_and_registers_nothing() {
    let world = World::new();
    let app = world.dir("code/app");
    world.dir("code/app/.git");
    let data = world.data_dir();

    // No data directory at all.
    let ProjectLookup::NotRegistered { root } = lookup(&world, &app).unwrap() else {
        panic!("a project nothing has registered");
    };
    assert_eq!(root, spelled(&app));
    assert!(!data.root().exists(), "the lookup made the data directory");

    let (id, registered_root) = world.project(&world.dir("code/other"));
    world.dir("code/other/.git");
    let before = tree(data.root());
    assert!(!before.is_empty());
    assert!(matches!(
        lookup(&world, &app).unwrap(),
        ProjectLookup::NotRegistered { .. }
    ));
    match lookup(&world, &world.dir("code/other/src")).unwrap() {
        ProjectLookup::Registered { project_id, root } => {
            assert_eq!((project_id, root), (id, registered_root));
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(tree(data.root()), before);
}

#[test]
fn a_lookup_says_what_a_registration_would_and_reads_what_it_cannot() {
    let world = World::new();
    assert!(matches!(
        lookup(&world, &world.home()),
        Ok(ProjectLookup::Excluded(Exclusion::HomeWithoutGit))
    ));
    let root = world.temp.path().canonicalize().unwrap();
    let root = root.ancestors().last().unwrap();
    assert!(matches!(
        lookup(&world, root),
        Ok(ProjectLookup::Excluded(Exclusion::FilesystemRoot))
    ));
    let gone = world.temp.path().join("absent");
    assert!(matches!(
        lookup(&world, &gone),
        Ok(ProjectLookup::NotADirectory)
    ));

    let path = world.data_dir().project_index_path();
    write(&path, "version = 9\n");
    assert!(matches!(
        lookup(&world, &world.dir("code")),
        Err(StoreError::Index(_))
    ));
    assert_eq!(fs::read_to_string(&path).unwrap(), "version = 9\n");
}

#[test]
fn a_read_makes_no_directory_and_no_lock_file() {
    let world = World::new();
    let memory = world.memory();
    let data = world.data_dir();

    assert!(memory.load_all_without_writing().unwrap().is_none());
    assert!(!data.root().exists(), "the read made the data directory");

    // The directory is there and its lock file is not: read without the lock.
    write(&data.memories_dir().join("projects.toml"), "version = 1\n");
    fs::create_dir_all(memory.dir()).unwrap();
    let (found, skipped) = memory.load_all_without_writing().unwrap().unwrap();
    assert!((found.len(), skipped) == (0, 0));
    write(&memory.dir().join("broken.md"), "no front matter");
    let before = tree(data.root());
    let (found, skipped) = memory.load_all_without_writing().unwrap().unwrap();
    assert_eq!((found.len(), skipped), (0, 1));
    assert_eq!(tree(data.root()), before);
    assert!(!world.memory_file(".lock").exists());
}

#[test]
fn a_read_sees_what_the_tools_saved_and_changes_nothing_of_it() {
    let world = World::new();
    let memory = world.memory();
    let saved = memory.save(request("title", "body")).unwrap();
    assert!(world.memory_file(".lock").exists());
    let before = tree(world.data_dir().root());

    let (found, skipped) = memory.load_all_without_writing().unwrap().unwrap();
    assert_eq!(skipped, 0);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].front.id, saved.id);
    assert_eq!(found[0].revision, saved.revision);
    assert_eq!(tree(world.data_dir().root()), before);
}

#[test]
fn a_read_that_cannot_open_the_lock_file_says_where() {
    let world = World::new();
    let memory = world.memory();
    // A directory where the lock file belongs: it cannot be opened for writing,
    // as a place banto may not write in cannot.
    fs::create_dir_all(world.memory_file(".lock")).unwrap();
    match memory.load_all_without_writing() {
        Err(StoreError::Io { path, .. }) => assert_eq!(path, world.memory_file(".lock")),
        other => panic!("{other:?}"),
    }
}

#[cfg(unix)]
#[test]
fn a_read_refuses_a_project_directory_or_lock_that_is_a_link() {
    let world = World::new();
    let outside = world.dir("outside");
    let dir = world.data_dir().project_memory_dir("p1").unwrap();
    fs::create_dir_all(dir.parent().unwrap()).unwrap();
    std::os::unix::fs::symlink(&outside, &dir).unwrap();
    let memory = world.memory();
    assert!(matches!(
        memory.load_all_without_writing(),
        Err(StoreError::Io { .. })
    ));

    fs::remove_file(&dir).unwrap();
    fs::create_dir(&dir).unwrap();
    std::os::unix::fs::symlink(outside.join("lock"), dir.join(".lock")).unwrap();
    assert!(matches!(
        memory.load_all_without_writing(),
        Err(StoreError::Io { .. })
    ));
    assert_eq!(fs::read_dir(&outside).unwrap().count(), 0);
}
