//! What a sync writes in `projects.toml`, against a real filesystem.

use std::fs;

use banto_io::data_dir::DataDir;
use banto_io::memory::{NamespaceRecord, record_remote_namespace, remote_namespace};

const INDEX: &str = "version = 1\n\
    [projects.p1]\nroot = \"/code/app\"\n\
    [projects.p2]\nroot = \"/code/other\"\nremote_namespace = \"host/by/hand\"\n";

#[test]
fn a_projects_folder_is_recorded_once_and_never_changed() {
    let temp = tempfile::tempdir().unwrap();
    let data_dir = DataDir::new(temp.path().join("data"));
    assert_eq!(remote_namespace(&data_dir, "p1").unwrap(), None);
    assert!(!data_dir.root().exists(), "a reader makes nothing");

    fs::create_dir_all(data_dir.memories_dir()).unwrap();
    fs::write(data_dir.project_index_path(), INDEX).unwrap();
    let record = |id: &str, namespace: &str| record_remote_namespace(&data_dir, id, namespace);
    let index = || fs::read_to_string(data_dir.project_index_path()).unwrap();

    assert_eq!(
        record("p2", "github.com/a/b").unwrap(),
        NamespaceRecord::Another("host/by/hand".to_string())
    );
    assert_eq!(
        record("p2", "host/by/hand").unwrap(),
        NamespaceRecord::Recorded
    );
    assert_eq!(
        record("p9", "github.com/a/b").unwrap(),
        NamespaceRecord::NoProject
    );
    assert_eq!(index(), INDEX, "nothing to record writes nothing");

    assert_eq!(
        record("p1", "github.com/a/b").unwrap(),
        NamespaceRecord::Recorded
    );
    assert_eq!(
        remote_namespace(&data_dir, "p1").unwrap().as_deref(),
        Some("github.com/a/b")
    );
    assert_eq!(
        remote_namespace(&data_dir, "p2").unwrap().as_deref(),
        Some("host/by/hand")
    );
}
