//! End-to-end checks for the local repository indexer.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::AtomicBool;

use repoloom_lib::{db::Db, gitinfo, scanner};

fn git(dir: &Path, args: &[&str]) {
    let status = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["-c", "commit.gpgsign=false", "-c", "tag.gpgsign=false"])
        .args(args)
        .status()
        .expect("run git");
    assert!(status.success(), "git {args:?} failed");
}

mod common;
use common::TestDir;

impl TestDir {
    fn repo(&self, name: &str) -> PathBuf {
        let path = self.0.join(name);
        fs::create_dir_all(&path).unwrap();
        git(&path, &["init", "-q", "-b", "main"]);
        git(&path, &["config", "user.email", "test@example.com"]);
        git(&path, &["config", "user.name", "RepoLoom Test"]);
        path
    }
}

#[test]
fn mixed_directories_do_not_double_count_ignored_files() {
    let dir = TestDir::new("sizes");
    let repo = dir.repo("repo");
    fs::write(repo.join(".gitignore"), b"*.log\nbuild/\n").unwrap();
    fs::write(repo.join("before"), b"hello").unwrap();
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-qm", "initial"]);
    git(&repo, &["mv", "before", "after rename"]);
    fs::create_dir_all(repo.join("mixed/build")).unwrap();
    fs::write(repo.join("mixed/untracked file"), [1; 11]).unwrap();
    fs::write(repo.join("mixed/ignored.log"), [2; 312]).unwrap();
    fs::write(repo.join("mixed/build/out"), [3; 19]).unwrap();
    fs::create_dir(repo.join("only-ignored")).unwrap();
    fs::write(repo.join("only-ignored/cache.log"), [4; 13]).unwrap();

    let p = gitinfo::probe(&repo).unwrap();
    assert_eq!(p.dirty_files, 2, "one rename and one untracked directory");
    assert_eq!(
        p.code_bytes,
        fs::metadata(repo.join(".gitignore")).unwrap().len() as i64 + 5
    );
    assert_eq!(p.untracked_bytes, 11);
    assert_eq!(p.ignored_bytes, 312 + 19 + 13);
}

#[test]
fn indexes_real_ref_counts_on_first_scan_and_rescan() {
    let dir = TestDir::new("refs");
    let repo = dir.repo("repo");
    let empty = gitinfo::probe(&repo).unwrap();
    assert_eq!((empty.branch_count, empty.tag_count), (0, 0));
    let db = Db::open(&dir.0.join("index.db")).unwrap();
    db.upsert_many(&[(empty, None)], 1).unwrap();
    git(&repo, &["commit", "--allow-empty", "-qm", "initial"]);
    git(&repo, &["branch", "other"]);
    git(&repo, &["tag", "v1"]);
    git(&repo, &["pack-refs", "--all"]);
    git(&repo, &["tag", "v2"]);
    git(&repo, &["checkout", "-q", "--detach"]);
    let p = gitinfo::probe(&repo).unwrap();
    assert_eq!(p.branch, None);
    assert_eq!((p.branch_count, p.tag_count), (2, 2));
    db.upsert_many(&[(p, None)], 2).unwrap();
    let stored = db.list_repos(&Default::default()).unwrap().pop().unwrap();
    assert_eq!((stored.branch_count, stored.tag_count), (2, 2));
}

#[test]
fn linked_worktree_reads_its_branch_and_shared_remotes() {
    let dir = TestDir::new("worktree");
    let repo = dir.repo("repo");
    git(&repo, &["commit", "--allow-empty", "-qm", "initial"]);
    git(
        &repo,
        &[
            "remote",
            "add",
            "origin",
            "https://example.org/org/shared.git",
        ],
    );
    git(
        &repo,
        &["worktree", "add", "-q", "-b", "topic", "../linked"],
    );
    let p = gitinfo::probe(&dir.0.join("linked")).unwrap();
    assert_eq!(p.branch.as_deref(), Some("topic"));
    assert_eq!(p.remote_name.as_deref(), Some("shared"));
    assert_eq!(p.branch_count, 2);
}

#[test]
fn discovers_probes_and_indexes_a_repository() {
    let dir = TestDir::new("test");
    let root = &dir.0;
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
    let found = scanner::discover(root, 6, &cancel);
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
}

#[test]
fn tracks_dirty_state_and_missing_repositories() {
    let dir = TestDir::new("dirty");
    let root = &dir.0;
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
}

#[test]
fn canceling_a_partial_scan_keeps_the_entire_previous_snapshot() {
    use std::sync::atomic::Ordering;

    let dir = TestDir::new("cancel");
    let first = dir.repo("a/first");
    let second = dir.repo("b/second");
    let db = Db::open(&dir.0.join("index.db")).unwrap();
    for repo in [&first, &second] {
        db.add_root(repo.parent().unwrap().to_str().unwrap(), 1)
            .unwrap();
    }
    let cancel = AtomicBool::new(false);
    let initial = scanner::scan(&db, None, &cancel, |_| {}).unwrap();
    assert_eq!(initial.added, 2);
    let before = db.stats().unwrap().last_scan_at;
    let roots = db.list_roots().unwrap();
    fs::write(first.join("new"), "change").unwrap();
    fs::remove_dir_all(&second).unwrap();

    // Cancel after completing a probe in the first root, before visiting the second.
    let summary = scanner::scan(&db, None, &cancel, |progress| {
        if progress.phase == "probe" && progress.current > 0 {
            cancel.store(true, Ordering::Relaxed);
        }
    })
    .unwrap();
    assert!(summary.canceled);
    assert_eq!((summary.added, summary.updated, summary.missing), (0, 0, 0));
    assert_eq!(db.stats().unwrap().last_scan_at, before);
    assert_eq!(db.stats().unwrap().dirty, 0);
    assert_eq!(db.stats().unwrap().active, 2);
    for (new, old) in db.list_roots().unwrap().iter().zip(roots) {
        assert_eq!(new.last_scan_at, old.last_scan_at);
    }
    assert!(scanner::discover(&first, 1, &cancel).is_empty());

    cancel.store(false, Ordering::Relaxed);
    let complete = scanner::scan(&db, None, &cancel, |_| {}).unwrap();
    assert_eq!((complete.updated, complete.missing), (1, 1));
    assert_eq!(db.stats().unwrap().dirty, 1);
}

#[test]
fn overlapping_and_inaccessible_roots_do_not_duplicate_or_lose_repos() {
    let dir = TestDir::new("overlap");
    let repo = dir.repo("parent/child/repo");
    let db = Db::open(&dir.0.join("index.db")).unwrap();
    let child = repo.parent().unwrap();
    let parent = child.parent().unwrap();
    db.add_root(parent.to_str().unwrap(), 1).unwrap();
    let nested = db.add_root(child.to_str().unwrap(), 2).unwrap();
    let cancel = AtomicBool::new(false);
    let scan = || scanner::scan(&db, None, &cancel, |_| {}).unwrap();
    let initial = scan();
    assert_eq!((initial.found, initial.added, initial.updated), (1, 1, 0));
    assert_eq!(
        db.list_repos(&Default::default()).unwrap()[0].root_id,
        Some(nested.id)
    );
    let original = db.list_roots().unwrap()[1].last_scan_at;
    fs::rename(child, dir.0.join("offline")).unwrap();
    let skipped = scan();
    assert_eq!(skipped.incomplete_roots, vec![nested.path]);
    assert_eq!(skipped.missing, 0);
    assert_eq!(db.stats().unwrap().active, 1);
    assert_eq!(db.list_roots().unwrap()[1].last_scan_at, original);
    fs::create_dir_all(child).unwrap();
    assert_eq!(
        scan().missing,
        1,
        "an accessible empty root is authoritative"
    );
}

#[test]
fn rescans_update_dirty_status_refs_and_new_commits_but_preserve_user_fields() {
    let dir = TestDir::new("rescan");
    let repo = dir.repo("repo");
    git(&repo, &["commit", "--allow-empty", "-qm", "first"]);
    let db = Db::open(&dir.0.join("index.db")).unwrap();
    db.add_root(dir.0.to_str().unwrap(), 1).unwrap();
    let scan = || {
        scanner::scan(&db, None, &AtomicBool::new(false), |_| {}).unwrap();
        db.list_repos(&Default::default()).unwrap().pop().unwrap()
    };
    let initial = scan();
    db.set_notes(initial.id, "keep").unwrap();
    db.set_favorite(initial.id, true).unwrap();
    git(&repo, &["tag", "v1"]);
    fs::write(repo.join("untracked"), "new").unwrap();
    let same_head = scan();
    assert_eq!(same_head.head_sha, initial.head_sha);
    assert_eq!(same_head.head_subject, initial.head_subject);
    assert_eq!(
        (
            same_head.tag_count,
            same_head.dirty_files,
            same_head.untracked_bytes
        ),
        (1, 1, 3)
    );
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-qm", "second"]);
    let changed = scan();
    assert_ne!(changed.head_sha, initial.head_sha);
    assert_eq!(changed.head_subject.as_deref(), Some("second"));
    assert!(changed.favorite);
    assert_eq!(changed.notes.as_deref(), Some("keep"));
    assert_eq!(changed.dirty_files, 0);
}

#[test]
fn a_failed_scan_write_rolls_back_the_snapshot_and_timestamps() {
    let dir = TestDir::new("rollback");
    dir.repo("new");
    let file = dir.0.join("index.db");
    let db = Db::open(&file).unwrap();
    db.add_root(dir.0.to_str().unwrap(), 1).unwrap();
    let conn = rusqlite::Connection::open(file).unwrap();
    conn.execute_batch(
        "CREATE TRIGGER fail_scan BEFORE INSERT ON scans BEGIN SELECT RAISE(ABORT, 'test'); END;",
    )
    .unwrap();
    let cancel = AtomicBool::new(false);
    assert!(scanner::scan(&db, None, &cancel, |_| {}).is_err());
    assert_eq!(db.stats().unwrap().total, 0);
    assert_eq!(db.list_roots().unwrap()[0].last_scan_at, None);
    conn.execute_batch("DROP TRIGGER fail_scan").unwrap();
    scanner::scan(&db, None, &cancel, |_| {}).unwrap();
    let (start, end, duration): (i64, i64, i64) = conn
        .query_row(
            "SELECT started_at, finished_at, duration_ms FROM scans",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .unwrap();
    assert_eq!(end - start, duration);
    assert_eq!(db.stats().unwrap().last_scan_at, Some(end));
}

#[test]
fn a_partial_scan_respects_paused_nested_roots_even_before_their_first_scan() {
    let dir = TestDir::new("paused");
    let repo = dir.repo("child/demo");
    let db = Db::open(&dir.0.join("index.db")).unwrap();
    let parent = db.add_root(dir.0.to_str().unwrap(), 1).unwrap();
    let cancel = AtomicBool::new(false);
    let scan = |ids: Option<&[i64]>| scanner::scan(&db, ids, &cancel, |_| {}).unwrap();
    assert_eq!(scan(None).added, 1);
    let child = db
        .add_root(repo.parent().unwrap().to_str().unwrap(), 2)
        .unwrap();
    db.set_root_enabled(child.id, false).unwrap();
    fs::write(repo.join("new"), b"x").unwrap();
    let skipped = scan(None);
    assert_eq!((skipped.found, skipped.missing), (0, 0));
    assert_eq!(db.stats().unwrap().active, 1);
    assert_eq!(db.stats().unwrap().dirty, 0);

    assert_eq!(scan(Some(&[child.id])).updated, 1);
    assert_eq!(db.stats().unwrap().dirty, 1);
    assert_eq!(scan(Some(&[parent.id])).found, 0);
    assert_eq!(
        db.list_repos(&Default::default()).unwrap()[0].root_id,
        Some(child.id)
    );
}

#[test]
fn broken_git_metadata_does_not_turn_an_indexed_repo_into_a_missing_repo() {
    let dir = TestDir::new("broken");
    let repo = dir.repo("repo");
    let db = Db::open(&dir.0.join("index.db")).unwrap();
    let root = db.add_root(dir.0.to_str().unwrap(), 1).unwrap();
    let scan = || scanner::scan(&db, None, &AtomicBool::new(false), |_| {}).unwrap();
    assert_eq!(scan().added, 1);
    fs::write(repo.join(".git/HEAD"), "invalid").unwrap();
    let summary = scan();
    assert_eq!(summary.incomplete_roots, vec![root.path]);
    assert_eq!((summary.updated, summary.missing), (0, 0));
    let stored = db.list_repos(&Default::default()).unwrap().pop().unwrap();
    assert_eq!(stored.status, "active");
    assert_eq!(stored.branch.as_deref(), Some("main"));
}

#[test]
fn counts_bare_refs_without_touching_a_worktree() {
    let dir = TestDir::new("bare");
    let repo = dir.repo("original");
    git(&repo, &["commit", "--allow-empty", "-qm", "initial"]);
    git(&repo, &["tag", "release"]);
    git(&repo, &["clone", "-q", "--bare", ".", "../copy.git"]);
    // Backup checks use canonical paths, which carry a verbatim prefix on Windows.
    let copy = fs::canonicalize(dir.0.join("copy.git")).unwrap();
    assert!(gitinfo::is_bare_repo(&copy));
    let p = gitinfo::probe(&copy).unwrap();
    assert_eq!(p.kind, "bare");
    assert_eq!(p.name, "copy");
    assert_eq!(p.branch.as_deref(), Some("main"));
    assert_eq!((p.branch_count, p.tag_count), (1, 1));
    assert_eq!(p.head_subject.as_deref(), Some("initial"));
    assert!(p.git_bytes > 0);
    assert_eq!(p.size_bytes, p.git_bytes);
    assert_eq!(p.dirty_files, 0);
}

#[test]
fn recognizes_ahead_and_behind_without_network_access() {
    let dir = TestDir::new("diverged");
    let repo = dir.repo("repo");
    git(&repo, &["commit", "--allow-empty", "-qm", "base"]);
    git(&repo, &["checkout", "-qb", "upstream"]);
    git(&repo, &["commit", "--allow-empty", "-qm", "their change"]);
    git(&repo, &["checkout", "-q", "main"]);
    git(&repo, &["branch", "-q", "--set-upstream-to=upstream"]);
    git(&repo, &["commit", "--allow-empty", "-qm", "my change"]);
    git(&repo, &["commit", "--allow-empty", "-qm", "another change"]);
    let p = gitinfo::probe(&repo).unwrap();
    assert_eq!((p.ahead, p.behind), (2, 1));
    assert_eq!(p.dirty_files, 0);
}

#[cfg(unix)]
#[test]
fn sizes_use_raw_git_filenames_and_do_not_follow_directory_symlinks() {
    use std::os::unix::fs::symlink;
    let dir = TestDir::new("raw-paths");
    let repo = dir.repo("repo");
    // APFS requires valid UTF-8 filenames. Exercise a literal newline on both platforms.
    #[cfg(target_os = "macos")]
    let name = "odd\nname-测试";
    #[cfg(not(target_os = "macos"))]
    let name = <std::ffi::OsStr as std::os::unix::ffi::OsStrExt>::from_bytes(b"odd\nname-\xff");
    fs::write(repo.join(name), b"12345").unwrap();
    git(&repo, &["add", "."]);
    let outside = dir.0.join("outside");
    fs::create_dir(&outside).unwrap();
    fs::write(outside.join("large"), [1; 1024]).unwrap();
    symlink(&outside, repo.join("link")).unwrap();
    let p = gitinfo::probe(&repo).unwrap();
    assert_eq!(p.code_bytes, 5);
    assert_eq!(
        p.untracked_bytes,
        fs::symlink_metadata(repo.join("link")).unwrap().len() as i64
    );
    assert_eq!(p.dirty_files, 2);
}
#[test]
fn startup_rechecks_deep_children_and_discovers_shallow_nested_repositories() {
    let dir = TestDir::new("nested");
    let parent = dir.repo("parent");
    dir.repo("parent/apps/editor");
    let deep = dir.repo("parent/packages/engine/core");
    dir.repo("parent/node_modules/ignored");
    let db = Db::open(Path::new(":memory:")).unwrap();
    db.add_root(parent.to_str().unwrap(), 1).unwrap();
    let scan = |startup| {
        scanner::scan_with_mode(&db, None, &AtomicBool::new(false), startup, |_| {}).unwrap()
    };
    assert_eq!(scan(true).found, 2);
    assert_eq!(scan(false).found, 3);
    let again = scan(true);
    assert_eq!(
        (again.found, again.missing),
        (3, 0),
        "unborn repositories must survive startup"
    );
    git(&deep, &["commit", "--allow-empty", "-qm", "first"]);
    assert_eq!(scan(true).found, 3);
    assert!(
        db.list_repos(&Default::default())
            .unwrap()
            .iter()
            .any(|r| { r.name == "core" && r.head_subject.as_deref() == Some("first") })
    );
    fs::remove_dir_all(deep).unwrap();
    assert_eq!(scan(true).missing, 1);
}

#[test]
fn initialized_submodules_bypass_depth_shortcut_but_respect_registered_roots() {
    let dir = TestDir::new("modules");
    let parent = dir.repo("parent");
    let module = dir.repo("module");
    git(&module, &["commit", "--allow-empty", "-qm", "initial"]);
    let path = "vendor/group/子模块 demo";
    git(
        &parent,
        &[
            "-c",
            "protocol.file.allow=always",
            "submodule",
            "add",
            "-q",
            "--",
            "../module",
            path,
        ],
    );
    assert!(parent.join(path).join(".git").is_file());
    dir.repo("parent/vendor/other");
    let db = Db::open(Path::new(":memory:")).unwrap();
    db.add_root(parent.to_str().unwrap(), 1).unwrap();
    let scan = |startup| {
        scanner::scan_with_mode(&db, None, &AtomicBool::new(false), startup, |_| {}).unwrap()
    };
    assert_eq!(scan(true).found, 2);
    assert_eq!(scan(false).found, 2);
    let child = db
        .add_root(parent.join("vendor").to_str().unwrap(), 2)
        .unwrap();
    assert_eq!(scan(false).found, 3);
    db.set_root_enabled(child.id, false).unwrap();
    let next = scan(true);
    assert_eq!((next.found, next.missing), (1, 0));
    fs::write(parent.join(".gitmodules"),
        "[submodule \"outside\"]\n path = ../module\n[submodule \"uninitialized\"]\n path = vendor/missing\n"
    ).unwrap();
    assert_eq!(scan(true).found, 1);
    assert!(!parent.join("vendor/missing").exists());
}
