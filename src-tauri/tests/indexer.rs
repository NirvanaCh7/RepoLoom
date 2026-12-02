//! End-to-end checks for the local repository indexer.

use std::path::Path;
use std::process::Command;
use std::sync::atomic::AtomicBool;

use repoloom_lib::{db::Db, gitinfo, scanner};

fn git(dir: &Path, args: &[&str]) {
    let status = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .status()
        .expect("run git");
    assert!(status.success(), "git {args:?} failed");
}

#[test]
fn discovers_probes_and_indexes_a_repository() {
    let root = std::env::temp_dir().join(format!("repoloom-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();

    let repo = root.join("junk-dir");
    let nested = repo.join("packages").join("demo-repo");
    std::fs::create_dir_all(&nested).unwrap();
    // A vendored folder with a .git must be pruned, not indexed.
    let vendored = repo.join("node_modules").join("dep");
    std::fs::create_dir_all(&vendored).unwrap();
    git(&vendored, &["init", "-q"]);

    git(&nested, &["init", "-q", "-b", "main"]);
    git(&nested, &["config", "user.email", "test@example.com"]);
    git(&nested, &["config", "user.name", "RepoLoom Test"]);
    std::fs::write(nested.join("README.md"), "hello\n").unwrap();
    git(&nested, &["add", "."]);
    git(&nested, &["commit", "-q", "-m", "first commit"]);
    git(
        &nested,
        &[
            "remote",
            "add",
            "origin",
            "git@github.com:acme/demo-repo.git",
        ],
    );

    let cancel = AtomicBool::new(false);
    let found = scanner::discover(&root, 6, &cancel);
    assert_eq!(found.len(), 1, "expected exactly one repo, got {found:?}");
    assert_eq!(found[0], nested);

    let probe = gitinfo::probe(&found[0]).expect("probe should succeed");
    assert_eq!(probe.branch.as_deref(), Some("main"));
    assert_eq!(probe.remote_host.as_deref(), Some("github.com"));
    assert_eq!(probe.remote_owner.as_deref(), Some("acme"));
    assert_eq!(probe.remote_name.as_deref(), Some("demo-repo"));
    assert_eq!(probe.head_subject.as_deref(), Some("first commit"));
    assert_eq!(probe.dirty_files, 0);
    assert_eq!(probe.kind, "worktree");
    assert!(probe.last_commit_at.unwrap_or(0) > 0);
    assert!(probe.git_bytes > 0, "git dir size should be measured");
    assert!(
        probe.code_bytes > 0,
        "checked-out tracked files should be measured"
    );
    assert_eq!(
        probe.size_bytes,
        probe.git_bytes + probe.code_bytes + probe.untracked_bytes + probe.ignored_bytes
    );

    let db = Db::open(&root.join("index.db")).expect("open db");
    let root_row = db.add_root(root.to_str().unwrap(), 1).expect("add root");
    let (added, updated) = db
        .upsert_many(&[(probe, Some(root_row.id))], 1_700_000_000_000)
        .unwrap();
    assert_eq!((added, updated), (1, 0));

    let stats = db.stats().unwrap();
    assert_eq!(stats.total, 1);
    assert_eq!(stats.with_remote, 1);
    assert_eq!(db.get_setting("onboarded").unwrap(), None);
    db.set_setting("onboarded", "1").unwrap();
    assert_eq!(db.get_setting("onboarded").unwrap().as_deref(), Some("1"));

    let repos = db.list_repos(&Default::default()).unwrap();
    assert_eq!(repos.len(), 1);
    assert_eq!(repos[0].root_id, Some(root_row.id));
    assert!(repos[0].size_bytes > 0);
    assert_eq!(repos[0].remote_name.as_deref(), Some("demo-repo"));
    assert!(db.get_repo(repos[0].id).unwrap().is_some());

    let id = repos[0].id;
    let path = repos[0].path.clone();
    db.forget_repo(id, "index", 2).unwrap();
    assert!(db.get_repo(id).unwrap().is_none());
    assert!(db.ignored_set().unwrap().contains(&path));
    db.unignore(&path).unwrap();
    assert!(db.ignored_set().unwrap().is_empty());

    db.reset_all().unwrap();
    assert_eq!(db.stats().unwrap().total, 0);
    assert!(db.list_roots().unwrap().is_empty());
    assert_eq!(db.get_setting("onboarded").unwrap(), None);

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn tracks_dirty_state_and_missing_repositories() {
    let root = std::env::temp_dir().join(format!("repoloom-dirty-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let repo = root.join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    git(&repo, &["config", "user.email", "test@example.com"]);
    git(&repo, &["config", "user.name", "RepoLoom Test"]);
    std::fs::write(repo.join("file.txt"), "one\n").unwrap();
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-q", "-m", "init"]);

    std::fs::write(repo.join("file.txt"), "two\n").unwrap();
    std::fs::write(repo.join("untracked.txt"), "new\n").unwrap();

    let probe = gitinfo::probe(&repo).expect("probe");
    assert_eq!(probe.dirty_files, 2);

    let db = Db::open(&root.join("index.db")).unwrap();
    let root_row = db.add_root(root.to_str().unwrap(), 1).unwrap();
    db.upsert_many(&[(probe, Some(root_row.id))], 1_700_000_000_000)
        .unwrap();
    let listed = db.list_repos(&Default::default()).unwrap();
    assert_eq!(listed[0].dirty_files, 2);

    let mut found = std::collections::HashSet::new();
    found.insert(repo.to_string_lossy().into_owned());
    assert_eq!(db.mark_missing(&[root_row.id], &found).unwrap(), 0);

    let empty = std::collections::HashSet::new();
    assert_eq!(db.mark_missing(&[root_row.id], &empty).unwrap(), 1);
    let after = db.get_repo(listed[0].id).unwrap().unwrap();
    assert_eq!(after.status, "missing");

    let _ = std::fs::remove_dir_all(&root);
}
