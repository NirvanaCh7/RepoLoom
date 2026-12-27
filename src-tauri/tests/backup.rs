//! The complete backup flow, using only temporary repositories and local paths.
mod common;
#[path = "backup/location.rs"]
mod location;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use common::TestDir;
use repoloom_lib::{
    backup::{self, BackupOptions},
    db::Db,
    gitinfo,
    models::{BackupRepo, BackupReport, BackupSource, BackupTargetKind},
};

fn git(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args([
            "-c",
            "commit.gpgsign=false",
            "-c",
            "tag.gpgsign=false",
            "-c",
            "core.autocrlf=false",
        ])
        .args(args)
        .env("GIT_AUTHOR_NAME", "RepoLoom Test")
        .env("GIT_AUTHOR_EMAIL", "test@example.org")
        .env("GIT_COMMITTER_NAME", "RepoLoom Test")
        .env("GIT_COMMITTER_EMAIL", "test@example.org")
        .env("GIT_ALLOW_PROTOCOL", "file")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "git {args:?} in {dir:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout)
        .unwrap()
        .trim_end()
        .to_string()
}

fn commit(dir: &Path, file: &str, content: &str) {
    fs::write(dir.join(file), content).unwrap();
    git(dir, &["add", "--", file]);
    git(dir, &["commit", "-qm", content]);
}

fn heads(dir: &Path) -> String {
    git(
        dir,
        &["for-each-ref", "--format=%(refname:strip=2)", "refs/heads"],
    )
}

fn head(dir: &Path) -> String {
    git(dir, &["rev-parse", "HEAD"])
}

struct Fixture {
    db: Db,
    source: BackupSource,
    repo: BackupRepo,
    original: PathBuf,
    root: PathBuf,
    target: PathBuf,
    options: BackupOptions,
    _dir: TestDir,
}

impl Fixture {
    fn new() -> Self {
        let dir = TestDir::new("backup");
        let original = dir.0.join("Demo");
        let root = dir.0.join("备份 disk");
        let target = root.join("Demo");
        fs::create_dir(&original).unwrap();
        fs::create_dir(&root).unwrap();
        git(&original, &["init", "-q", "-b", "topic/initial"]);
        let db = Db::open(Path::new(":memory:")).unwrap();
        let source = db
            .add_backup_source("local", root.to_str().unwrap(), 0)
            .unwrap();
        db.upsert_many(&[(gitinfo::probe(&original).unwrap(), None)], 1)
            .unwrap();
        let repo = db.list_backup_repos().unwrap().pop().unwrap();
        let options = BackupOptions {
            remote_name: "backup".into(),
            target_kind: BackupTargetKind::Worktree,
            push_mode: "all".into(),
            push_tags: false,
            update_existing: true,
            convert_non_bare: false,
            adopt_existing: false,
        };
        Self {
            db,
            source,
            repo,
            original,
            root,
            target,
            options,
            _dir: dir,
        }
    }

    fn seeded() -> Self {
        let fixture = Self::new();
        commit(&fixture.original, "readme", "initial");
        git(&fixture.original, &["branch", "extra"]);
        git(&fixture.original, &["tag", "v1"]);
        fixture
    }

    fn run(&self) -> BackupReport {
        let mut progress = vec![];
        let outcome = backup::apply_backup(
            &self.db,
            &self.source,
            std::slice::from_ref(&self.repo),
            &self.options,
            |index, total, result| progress.push((index, total, result.status.clone())),
        );
        assert_eq!(progress, vec![(1, 1, outcome.results[0].status.clone())]);
        assert_eq!(outcome.target_kind, self.options.target_kind);
        outcome
    }

    fn pushed(&self) -> BackupReport {
        let result = self.run();
        assert_eq!(
            (
                result.skipped,
                result.failed,
                result.pushed + result.up_to_date
            ),
            (0, 0, 1),
            "{result:?}"
        );
        result
    }

    fn skipped(&self, expected: &str) {
        let result = self.run();
        assert_eq!(
            (result.skipped, result.failed, result.pushed),
            (1, 0, 0),
            "{result:?}"
        );
        assert!(result.results[0].message.contains(expected), "{result:?}");
    }
}

#[test]
fn creates_bare_pushes_all_and_reuses_it() {
    let mut f = Fixture::seeded();
    f.options.target_kind = BackupTargetKind::Bare;
    let first = f.pushed();
    assert_eq!(first.created, 1);
    let target = f.root.join("Demo.git");
    assert!(gitinfo::is_bare_repo(&target));
    assert_eq!(heads(&target), "extra\ntopic/initial");
    assert_eq!(head(&target), head(&f.original));
    let remote = git(&f.original, &["remote", "get-url", "backup"]);
    assert_eq!(
        fs::canonicalize(remote).unwrap(),
        fs::canonicalize(&target).unwrap()
    );
    let second = f.pushed();
    assert_eq!((second.created, second.converted), (0, 0));
    assert_eq!((second.pushed, second.up_to_date), (0, 1));
    assert_eq!(second.results[0].action, "updated");
}

#[test]
fn ordinary_remote_checks_out_files_and_accepts_later_plain_git_push() {
    let mut f = Fixture::seeded();
    f.options.push_tags = true;
    fs::write(f.original.join("local only"), "uncommitted").unwrap();
    let first = f.pushed();
    assert_eq!((first.created, first.converted), (1, 0));
    assert!(f.target.join(".git").is_dir());
    assert_eq!(
        git(&f.target, &["rev-parse", "--is-bare-repository"]),
        "false"
    );
    assert_eq!(
        git(
            &f.target,
            &["config", "--local", "receive.denyCurrentBranch"]
        ),
        "updateInstead"
    );
    assert_eq!(
        git(&f.target, &["branch", "--show-current"]),
        "topic/initial"
    );
    assert_eq!(heads(&f.target), "extra\ntopic/initial");
    assert_eq!(git(&f.target, &["tag"]), "v1");
    assert_eq!(head(&f.target), head(&f.original));
    assert_eq!(
        fs::read_to_string(f.target.join("readme")).unwrap(),
        "initial"
    );
    assert!(!f.target.join("local only").exists());
    assert_eq!(git(&f.target, &["status", "--porcelain"]), "");
    commit(&f.original, "readme", "second");
    assert_eq!(f.pushed().created, 0);
    assert_eq!(
        fs::read_to_string(f.target.join("readme")).unwrap(),
        "second"
    );
    commit(&f.original, "readme", "third");
    git(&f.original, &["push", "-q", "backup", "topic/initial"]);
    assert_eq!(
        fs::read_to_string(f.target.join("readme")).unwrap(),
        "third"
    );
    assert_eq!(
        git(&f.original, &["branch", "--show-current"]),
        "topic/initial"
    );
    assert_eq!(git(&f.original, &["remote"]), "backup");
    assert_eq!(
        f.db.get_repo(f.repo.id)
            .unwrap()
            .unwrap()
            .remote_name
            .as_deref(),
        Some("Demo")
    );
}

#[test]
fn current_only_keeps_the_targets_existing_checkout_and_omits_tags() {
    let mut f = Fixture::seeded();
    f.options.push_mode = "current".into();
    f.pushed();
    assert_eq!(heads(&f.target), "topic/initial");
    assert_eq!(git(&f.target, &["tag"]), "");
    git(&f.original, &["switch", "-q", "extra"]);
    commit(&f.original, "readme", "other");
    let report = f.pushed();
    assert!(report.results[0].message.contains("仍在 topic/initial"));
    assert_eq!(
        git(&f.target, &["branch", "--show-current"]),
        "topic/initial"
    );
    assert_eq!(git(&f.target, &["rev-parse", "extra"]), head(&f.original));
    assert_eq!(
        fs::read_to_string(f.target.join("readme")).unwrap(),
        "initial"
    );
}

#[test]
fn ordinary_remote_supports_empty_repos_and_setup_without_push() {
    let mut f = Fixture::new();
    let empty = f.run();
    assert_eq!(
        (empty.created, empty.pushed, empty.failed),
        (1, 0, 0),
        "{empty:?}"
    );
    assert!(empty.results[0].message.contains("尚无提交"));
    commit(&f.original, "a", "hello");
    f.options.push_mode = "none".into();
    let setup = f.run();
    assert_eq!((setup.pushed, setup.failed), (0, 0));
    assert_eq!(heads(&f.target), "");
    assert!(!f.target.join("a").exists());
    f.options.push_mode = "all".into();
    f.pushed();
    assert_eq!(fs::read_to_string(f.target.join("a")).unwrap(), "hello");
}

#[test]
fn dirty_and_untracked_targets_are_left_untouched() {
    let f = Fixture::seeded();
    f.pushed();
    let before = head(&f.target);
    commit(&f.original, "readme", "new");
    fs::write(f.target.join("readme"), "draft").unwrap();
    f.skipped("未提交");
    git(&f.target, &["add", "readme"]);
    f.skipped("未提交");
    assert_eq!(git(&f.target, &["show", ":readme"]), "draft");
    git(&f.target, &["restore", "--staged", "--worktree", "readme"]);
    fs::write(f.target.join("notes.txt"), "private").unwrap();
    f.skipped("未跟踪");
    assert_eq!(
        fs::read_to_string(f.target.join("notes.txt")).unwrap(),
        "private"
    );
    assert_eq!(head(&f.target), before);
}

#[test]
fn ignores_unrelated_caches_but_preserves_colliding_ignored_files() {
    let f = Fixture::seeded();
    f.pushed();
    fs::write(f.target.join(".git/info/exclude"), "local.txt\ncache/\n").unwrap();
    fs::write(f.target.join("local.txt"), "private").unwrap();
    commit(&f.original, "readme", "safe change");
    f.pushed();
    let before = head(&f.target);
    fs::create_dir(f.target.join("cache")).unwrap();
    fs::write(f.target.join("cache/private"), "keep").unwrap();
    fs::create_dir(f.original.join("cache")).unwrap();
    commit(&f.original, "cache/incoming", "incoming");
    f.skipped("忽略");
    fs::remove_dir_all(f.target.join("cache")).unwrap();
    commit(&f.original, "local.txt", "incoming");
    f.skipped("忽略");
    assert_eq!(head(&f.target), before);
    assert_eq!(
        fs::read_to_string(f.target.join("local.txt")).unwrap(),
        "private"
    );
}

#[test]
fn existing_checkout_requires_opt_in_and_is_not_renamed() {
    let mut f = Fixture::seeded();
    git(
        &f.original,
        &["clone", "-q", "--no-local", ".", f.target.to_str().unwrap()],
    );
    let git_config = f.target.join(".git/config");
    let before = fs::read(&git_config).unwrap();
    commit(&f.original, "readme", "next");
    f.skipped("没有 RepoLoom 标记");
    assert_eq!(fs::read(&git_config).unwrap(), before);
    assert_eq!(git(&f.original, &["remote"]), "");
    f.options.adopt_existing = true;
    f.options.convert_non_bare = true; // an obsolete or malicious UI flag must have no effect
    let adopted = f.pushed();
    assert_eq!((adopted.created, adopted.converted), (0, 0));
    assert_eq!(fs::read_to_string(f.target.join("readme")).unwrap(), "next");
    assert_eq!(fs::read_dir(&f.root).unwrap().count(), 1);
    assert_eq!(
        git(&f.target, &["config", "--get", "receive.denyCurrentBranch"]),
        "updateInstead"
    );
    assert_eq!(git(&f.target, &["remote"]), "origin");
    f.options.adopt_existing = false;
    f.pushed();
}

#[test]
fn unrelated_history_is_not_claimed_or_modified_during_adoption() {
    let mut f = Fixture::seeded();
    git(&f.root, &["init", "-q", "-b", "topic/initial", "Demo"]);
    commit(&f.target, "personal", "unrelated");
    let before = fs::read(f.target.join(".git/config")).unwrap();
    let old = head(&f.target);
    f.options.adopt_existing = true;
    let report = f.run();
    assert_eq!((report.failed, report.pushed), (1, 0), "{report:?}");
    assert!(report.results[0].message.contains("试推送失败"));
    assert_eq!(head(&f.target), old);
    assert_eq!(fs::read(f.target.join(".git/config")).unwrap(), before);
    assert_eq!(git(&f.original, &["remote"]), "");
}

#[test]
fn rejects_non_fast_forward_without_publishing_other_branches_or_tags() {
    let mut f = Fixture::seeded();
    f.pushed();
    commit(&f.target, "readme", "target change");
    let version = head(&f.target);
    commit(&f.original, "readme", "source change");
    git(&f.original, &["branch", "unpublished"]);
    f.options.push_tags = true;
    let report = f.run();
    assert_eq!((report.failed, report.pushed), (1, 0), "{report:?}");
    assert_eq!(head(&f.target), version);
    assert_eq!(heads(&f.target), "extra\ntopic/initial");
    assert_eq!(git(&f.target, &["tag"]), "");
    assert_eq!(
        fs::read_to_string(f.target.join("readme")).unwrap(),
        "target change"
    );
}

#[test]
fn a_tag_conflict_keeps_the_checked_out_branch_and_files_intact() {
    let mut f = Fixture::seeded();
    commit(&f.original, "readme", "second");
    f.pushed();
    git(&f.target, &["tag", "v1"]);
    let before = head(&f.target);
    commit(&f.original, "readme", "third");
    f.options.push_tags = true;
    let report = f.run();
    assert_eq!((report.failed, report.pushed), (1, 0), "{report:?}");
    assert_eq!(head(&f.target), before);
    assert_eq!(git(&f.target, &["rev-parse", "refs/tags/v1"]), before);
    assert_eq!(
        fs::read_to_string(f.target.join("readme")).unwrap(),
        "second"
    );
}

#[test]
fn both_kinds_can_coexist_and_source_report_matches_both() {
    let mut f = Fixture::seeded();
    f.options.target_kind = BackupTargetKind::Bare;
    f.pushed();
    f.options.target_kind = BackupTargetKind::Worktree;
    f.skipped("已是 bare");
    f.options.remote_name = "backup-files".into();
    f.pushed();
    let report = backup::source_report(&f.db, &f.source).unwrap();
    assert_eq!(
        (
            report.matched,
            report.unmatched,
            report.monitored_without_source
        ),
        (2, 0, 0)
    );
    assert!(report.repos.iter().any(|r| r.bare));
    assert!(report.repos.iter().any(|r| !r.bare));
    for repo in report.repos {
        assert_eq!(repo.matched_repo_id, Some(f.repo.id));
        assert_eq!(repo.branch.as_deref(), Some("topic/initial"));
    }
}

#[test]
fn restore_from_either_kind_only_clones_committed_files_into_new_directories() {
    let mut f = Fixture::seeded();
    f.pushed();
    fs::write(f.target.join("readme"), "draft").unwrap();
    fs::write(f.target.join("private"), "keep local").unwrap();
    f.options.target_kind = BackupTargetKind::Bare;
    f.options.remote_name = "archive".into();
    f.pushed();

    for (name, from) in [("files", &f.target), ("archive", &f.root.join("Demo.git"))] {
        let parent = f.root.parent().unwrap().join(name);
        fs::create_dir(&parent).unwrap();
        let restored = PathBuf::from(backup::clone_from_source(&f.source, from, &parent).unwrap());
        assert_eq!(restored, fs::canonicalize(&parent).unwrap().join("Demo"));
        assert_eq!(head(&restored), head(&f.original));
        assert_eq!(
            fs::read_to_string(restored.join("readme")).unwrap(),
            "initial"
        );
        assert!(!restored.join("private").exists());
        fs::write(restored.join("readme"), "keep").unwrap();
        assert!(backup::clone_from_source(&f.source, from, &parent).is_err());
        assert_eq!(fs::read_to_string(restored.join("readme")).unwrap(), "keep");
        assert!(backup::clone_from_source(&f.source, from, from).is_err());
    }
    assert!(backup::clone_from_source(&f.source, &f.original, &f.root).is_err());
}

#[test]
fn receive_setting_reads_only_the_selected_targets_local_policy_without_writing() {
    let mut f = Fixture::seeded();
    git(&f.root, &["init", "-q", "-b", "topic/initial", "Demo"]);
    let config = f.target.join(".git/config");
    let before = fs::read(&config).unwrap();
    let inspect = || backup::receive_setting(&f.source, &f.target).unwrap();
    assert_eq!(inspect(), None);
    assert_eq!(fs::read(&config).unwrap(), before);
    f.options.adopt_existing = true;
    let result = f.pushed();
    assert_eq!(inspect().as_deref(), Some("updateInstead"));
    assert!(
        result.results[0]
            .message
            .contains("receive.denyCurrentBranch=updateInstead")
    );
    git(
        &f.target,
        &["config", "--local", "receive.denyCurrentBranch", "refuse"],
    );
    let changed = fs::read(&config).unwrap();
    assert_eq!(inspect().as_deref(), Some("refuse"));
    assert_eq!(fs::read(&config).unwrap(), changed);
    assert!(backup::receive_setting(&f.source, &f.original).is_err());
    assert!(backup::receive_setting(&f.source, &f.target.join(".git")).is_err());
    git(&f.root, &["init", "-q", "--bare", "archive.git"]);
    assert!(backup::receive_setting(&f.source, &f.root.join("archive.git")).is_err());
}

#[test]
fn respects_a_change_to_the_target_receive_policy() {
    let f = Fixture::seeded();
    f.pushed();
    git(
        &f.target,
        &["config", "--local", "receive.denyCurrentBranch", "refuse"],
    );
    commit(&f.original, "readme", "second");
    f.skipped("receive.denyCurrentBranch=refuse");
    assert_eq!(
        git(
            &f.target,
            &["config", "--local", "receive.denyCurrentBranch"]
        ),
        "refuse"
    );
    assert_eq!(
        fs::read_to_string(f.target.join("readme")).unwrap(),
        "initial"
    );
}

#[test]
fn relative_local_remote_is_resolved_from_the_original_repo() {
    let f = Fixture::seeded();
    git(
        &f.original,
        &["remote", "add", "backup", "../备份 disk/custom"],
    );
    f.pushed();
    assert_eq!(head(&f.root.join("custom")), head(&f.original));
    assert!(!f.target.exists());
    assert_eq!(backup::source_report(&f.db, &f.source).unwrap().matched, 1);
}

#[test]
fn encoded_file_urls_match_the_directory_git_actually_writes_to() {
    let f = Fixture::seeded();
    let dest = f.root.join("repo #1 中文");
    let url = tauri::Url::from_file_path(&dest).unwrap();
    git(&f.original, &["remote", "add", "backup", url.as_str()]);
    f.pushed();
    assert_eq!(head(&dest), head(&f.original));
    assert_eq!(backup::source_report(&f.db, &f.source).unwrap().matched, 1);
    git(
        &f.original,
        &["remote", "set-url", "backup", dest.to_str().unwrap()],
    );
    f.pushed();
    assert_eq!(backup::source_report(&f.db, &f.source).unwrap().matched, 1);
    assert_eq!(fs::read_dir(&f.root).unwrap().count(), 1);
}

#[test]
fn an_existing_remote_must_stay_inside_the_selected_source() {
    let f = Fixture::seeded();
    git(&f.original, &["remote", "add", "backup", "../outside"]);
    f.skipped("之外");
    assert!(!f.root.parent().unwrap().join("outside").exists());
    git(
        &f.original,
        &["remote", "set-url", "backup", "../备份 disk/Demo"],
    );
    git(
        &f.original,
        &["remote", "set-url", "--push", "backup", "../elsewhere"],
    );
    f.skipped("推送地址");
    assert!(!f.target.exists());
    assert!(!f.root.parent().unwrap().join("elsewhere").exists());
    git(
        &f.original,
        &[
            "remote",
            "set-url",
            "--add",
            "--push",
            "backup",
            "../备份 disk/more",
        ],
    );
    f.skipped("多个地址");
    assert_eq!(fs::read_dir(&f.root).unwrap().count(), 0);
}

#[test]
fn nonlocal_remotes_and_an_existing_remote_with_updates_disabled_are_skipped() {
    let mut f = Fixture::seeded();
    git(
        &f.original,
        &[
            "remote",
            "add",
            "backup",
            "https://example.invalid/test.git",
        ],
    );
    f.skipped("非本地");
    git(
        &f.original,
        &["remote", "set-url", "backup", "../备份 disk/Demo"],
    );
    f.options.update_existing = false;
    f.skipped("已存在");
    assert!(!f.target.exists());
}

#[test]
fn a_registered_repo_can_itself_be_the_destination_for_one_source() {
    let mut f = Fixture::seeded();
    git(&f.root, &["init", "-q", "-b", "topic/initial"]);
    f.options.adopt_existing = true;
    f.pushed();
    assert_eq!(head(&f.root), head(&f.original));
    assert!(!f.target.exists());
    let report = backup::apply_backup(
        &f.db,
        &f.source,
        &[f.repo.clone(), f.repo.clone()],
        &f.options,
        |_, _, _| {},
    );
    assert_eq!((report.pushed, report.skipped), (0, 2));
}

#[test]
fn same_name_different_origin_is_not_adopted() {
    let mut f = Fixture::seeded();
    f.pushed();
    let original_version = head(&f.target);
    let other = f.root.parent().unwrap().join("second");
    git(
        &f.original,
        &["clone", "-q", "--no-local", ".", other.to_str().unwrap()],
    );
    f.repo.path = other.to_string_lossy().into_owned();
    f.options.adopt_existing = true;
    f.skipped("另一个仓库");
    assert_eq!(head(&f.target), original_version);
    assert_eq!(git(&other, &["remote"]), "origin");
}

#[test]
fn explicit_bare_conversion_retains_the_previous_worktree_with_local_edits() {
    let mut f = Fixture::seeded();
    f.options.target_kind = BackupTargetKind::Bare;
    let ordinary = f.root.join("Demo.git");
    git(
        &f.original,
        &["clone", "-q", "--no-local", ".", ordinary.to_str().unwrap()],
    );
    fs::write(ordinary.join("readme"), "local draft").unwrap();
    f.skipped("非裸仓库");
    f.options.convert_non_bare = true;
    let report = f.pushed();
    assert_eq!(report.converted, 1);
    assert!(gitinfo::is_bare_repo(&ordinary));
    assert_eq!(git(&ordinary, &["remote"]), "");
    let retained = fs::read_dir(&f.root)
        .unwrap()
        .flatten()
        .find(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .starts_with(".Demo.git.worktree-")
        })
        .unwrap()
        .path();
    assert_eq!(
        fs::read_to_string(retained.join("readme")).unwrap(),
        "local draft"
    );
    assert!(retained.join(".git").is_dir());
}

#[test]
fn detached_current_and_unmanaged_files_are_not_overwritten() {
    let mut f = Fixture::seeded();
    git(&f.original, &["checkout", "-q", "--detach"]);
    f.options.push_mode = "current".into();
    f.skipped("detached HEAD");
    assert!(!f.target.exists());
    fs::create_dir(&f.target).unwrap();
    fs::write(f.target.join("untouched"), "keep").unwrap();
    f.options.push_mode = "all".into();
    f.options.adopt_existing = true;
    f.skipped("非空");
    assert_eq!(
        fs::read_to_string(f.target.join("untouched")).unwrap(),
        "keep"
    );
    assert_eq!(git(&f.original, &["remote"]), "");
}

#[cfg(unix)]
#[test]
fn symlink_outside_the_source_is_skipped() {
    let f = Fixture::seeded();
    let outside = f.root.parent().unwrap().join("outside");
    fs::create_dir(&outside).unwrap();
    std::os::unix::fs::symlink(&outside, &f.target).unwrap();
    f.skipped("之外");
    assert_eq!(fs::read_dir(outside).unwrap().count(), 0);
    assert_eq!(git(&f.original, &["remote"]), "");
}

#[test]
fn first_push_to_an_adopted_empty_target_aligns_head_and_restores_files() {
    for bare in [false, true] {
        let mut f = Fixture::seeded();
        let target = if bare {
            f.options.target_kind = BackupTargetKind::Bare;
            git(&f.root, &["init", "--bare", "-q", "-b", "old", "Demo.git"]);
            f.root.join("Demo.git")
        } else {
            git(&f.root, &["init", "-q", "-b", "old", "Demo"]);
            f.target.clone()
        };
        f.options.adopt_existing = true;
        let outcome = f.pushed();
        assert_eq!(
            git(&target, &["symbolic-ref", "--short", "HEAD"]),
            "topic/initial",
            "{outcome:?}"
        );
        assert_eq!(head(&target), head(&f.original));
        if !bare {
            assert_eq!(
                fs::read_to_string(target.join("readme")).unwrap(),
                "initial"
            );
        }
        let parent = f.root.parent().unwrap().join("restored");
        fs::create_dir(&parent).unwrap();
        let restored = backup::clone_from_source(&f.source, &target, &parent).unwrap();
        assert_eq!(head(Path::new(&restored)), head(&f.original));
        assert_eq!(
            fs::read_to_string(Path::new(&restored).join("readme")).unwrap(),
            "initial"
        );
    }
}

#[test]
fn setup_only_leaves_empty_head_alone_until_first_push_and_checks_ignored_files() {
    let mut f = Fixture::seeded();
    git(&f.root, &["init", "-q", "-b", "other", "Demo"]);
    f.options.adopt_existing = true;
    f.options.push_mode = "none".into();
    let result = f.run();
    assert_eq!((result.failed, result.skipped, result.pushed), (0, 0, 0));
    assert_eq!(
        git(&f.target, &["symbolic-ref", "--short", "HEAD"]),
        "other"
    );
    f.options.push_mode = "current".into();
    f.options.adopt_existing = false;
    fs::write(f.target.join(".git/info/exclude"), "readme\n").unwrap();
    fs::write(f.target.join("readme"), "private file").unwrap();
    f.skipped("忽略");
    assert_eq!(
        git(&f.target, &["symbolic-ref", "--short", "HEAD"]),
        "other"
    );
    assert_eq!(
        fs::read_to_string(f.target.join("readme")).unwrap(),
        "private file"
    );
    fs::remove_file(f.target.join("readme")).unwrap();
    f.pushed();
    assert_eq!(
        git(&f.target, &["symbolic-ref", "--short", "HEAD"]),
        "topic/initial"
    );
    assert_eq!(
        fs::read_to_string(f.target.join("readme")).unwrap(),
        "initial"
    );
}

#[test]
fn a_redirected_new_remote_is_rejected_before_changing_either_repo() {
    let f = Fixture::seeded();
    let root = fs::canonicalize(&f.root).unwrap();
    let mut prefix = root.to_str().unwrap().to_owned();
    if cfg!(windows) {
        prefix = prefix.trim_start_matches(r"\\?\").replace('\\', "/");
    }
    git(
        &f.original,
        &[
            "config",
            "url.https://example.invalid/.pushInsteadOf",
            &prefix,
        ],
    );
    let before = fs::read(f.original.join(".git/config")).unwrap();
    f.skipped("推送地址");
    assert_eq!(fs::read(f.original.join(".git/config")).unwrap(), before);
    assert!(!f.target.exists());
}

#[cfg(unix)]
#[test]
fn rejected_first_push_restores_unborn_head_and_existing_receive_policy() {
    use std::os::unix::fs::PermissionsExt;
    let mut f = Fixture::seeded();
    git(&f.root, &["init", "-q", "-b", "old", "Demo"]);
    git(
        &f.target,
        &["config", "--local", "receive.denyCurrentBranch", "refuse"],
    );
    let hooks = f.target.join(".git/hooks");
    fs::create_dir_all(&hooks).unwrap();
    git(
        &f.target,
        &[
            "config",
            "--local",
            "core.hooksPath",
            hooks.to_str().unwrap(),
        ],
    );
    let hook = hooks.join("pre-receive");
    fs::write(&hook, "#!/bin/sh\nexit 1\n").unwrap();
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
    f.options.adopt_existing = true;
    let result = f.run();
    assert_eq!((result.failed, result.pushed), (1, 0), "{result:?}");
    assert_eq!(git(&f.target, &["symbolic-ref", "--short", "HEAD"]), "old");
    assert_eq!(
        backup::receive_setting(&f.source, &f.target)
            .unwrap()
            .as_deref(),
        Some("refuse")
    );
    assert!(
        !fs::read_to_string(f.target.join(".git/config"))
            .unwrap()
            .to_lowercase()
            .contains("sourcerepo")
    );
    assert_eq!(heads(&f.target), "");
    fs::remove_file(hook).unwrap();
    f.pushed();
    assert_eq!(head(&f.target), head(&f.original));
}

#[test]
fn unchanged_refs_and_a_tag_only_update_are_reported_separately() {
    let mut f = Fixture::seeded();
    let first = f.pushed();
    assert_eq!((first.pushed, first.up_to_date), (1, 0));
    let unchanged = f.pushed();
    assert_eq!((unchanged.pushed, unchanged.up_to_date), (0, 1));
    assert!(unchanged.results[0].up_to_date && !unchanged.results[0].pushed);
    f.options.push_tags = true;
    let tag = f.pushed();
    assert_eq!((tag.pushed, tag.up_to_date), (1, 0));
    assert_eq!(git(&f.target, &["tag"]), "v1");
    assert_eq!(f.pushed().up_to_date, 1);
}

#[cfg(unix)]
#[test]
fn a_checkout_hook_that_skips_sync_never_produces_a_false_success() {
    use std::os::unix::fs::PermissionsExt;
    let f = Fixture::seeded();
    f.pushed();
    let hooks = f.target.join(".git/hooks");
    fs::create_dir_all(&hooks).unwrap();
    git(
        &f.target,
        &[
            "config",
            "--local",
            "core.hooksPath",
            hooks.to_str().unwrap(),
        ],
    );
    let hook = hooks.join("push-to-checkout");
    fs::write(&hook, "#!/bin/sh\nexit 0\n").unwrap();
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
    commit(&f.original, "readme", "next");
    let result = f.run();
    assert_eq!((result.failed, result.pushed), (1, 1), "{result:?}");
    assert!(result.results[0].message.contains("无法确认工作区"));
    assert_eq!(head(&f.original), head(&f.target));
    assert_eq!(
        fs::read_to_string(f.target.join("readme")).unwrap(),
        "initial"
    );
}

#[test]
fn stopping_a_batch_finishes_one_target_and_leaves_pending_repos_untouched_for_retry() {
    use std::sync::atomic::{AtomicBool, Ordering};

    let f = Fixture::seeded();
    let mut repos = vec![f.repo.clone()];
    for (id, name) in [(71, "Second"), (7020, "Third")] {
        let path = f.root.parent().unwrap().join(name);
        git(
            &f.original,
            &["clone", "-q", "--no-local", ".", path.to_str().unwrap()],
        );
        let mut repo = f.repo.clone();
        repo.id = id;
        repo.name = name.into();
        repo.path = path.to_string_lossy().into_owned();
        repos.push(repo);
    }

    let cancel = AtomicBool::new(true);
    let run = |cancel: &AtomicBool| {
        backup::apply_backup_until_cancelled(
            &f.db,
            &f.source,
            &repos,
            &f.options,
            cancel,
            |index, total, result| {
                assert_eq!((index, total, result.status.as_str()), (1, 3, "ok"));
                cancel.store(true, Ordering::Relaxed);
            },
        )
    };
    let before = run(&cancel);
    assert!(before.results.is_empty());
    assert_eq!(before.pending_repo_ids, vec![f.repo.id, 71, 7020]);
    assert!(!f.target.exists());
    assert_eq!(git(&f.original, &["remote"]), "");

    cancel.store(false, Ordering::Relaxed);
    let partial = run(&cancel);
    assert_eq!((partial.pushed, partial.failed, partial.skipped), (1, 0, 0));
    assert_eq!(partial.pending_repo_ids, vec![71, 7020]);
    assert_eq!(head(&f.original), head(&f.target));
    let pending: Vec<_> = repos
        .into_iter()
        .filter(|repo| partial.pending_repo_ids.contains(&repo.id))
        .collect();
    for repo in &pending {
        assert!(!f.root.join(&repo.name).exists());
        assert_eq!(git(Path::new(&repo.path), &["remote"]), "origin");
    }
    let rest = backup::apply_backup(&f.db, &f.source, &pending, &f.options, |_, _, _| {});
    assert_eq!(
        (rest.pushed, rest.created, rest.results.len()),
        (2, 2, 2),
        "{rest:?}"
    );
    assert!(rest.pending_repo_ids.is_empty());
    for repo in &pending {
        assert_eq!(head(&f.root.join(&repo.name)), head(&f.original));
    }
}

#[test]
fn native_push_to_a_managed_remote_preserves_dirty_tracked_files_and_syncs_once_clean() {
    let mut f = Fixture::seeded();
    let quoted = f.root.join("O'Brien #1 备份");
    git(
        &f.original,
        &["remote", "add", "backup-files", quoted.to_str().unwrap()],
    );
    f.options.remote_name = "backup-files".into();
    f.pushed();
    let old = head(&quoted);
    fs::write(quoted.join("readme"), "local draft").unwrap();
    commit(&f.original, "readme", "new commit");
    let pushed = Command::new("git")
        .arg("-C")
        .arg(&f.original)
        .args(["push", "-q", "backup-files", "topic/initial"])
        .env("GIT_ALLOW_PROTOCOL", "file")
        .output()
        .unwrap();
    assert!(!pushed.status.success());
    assert_eq!(head(&quoted), old);
    assert_eq!(
        fs::read_to_string(quoted.join("readme")).unwrap(),
        "local draft"
    );
    fs::write(quoted.join("readme"), "initial").unwrap();
    git(
        &f.original,
        &["push", "-q", "backup-files", "topic/initial"],
    );
    assert_eq!(head(&quoted), head(&f.original));
    assert_eq!(
        fs::read_to_string(quoted.join("readme")).unwrap(),
        "new commit"
    );
    assert_eq!(
        backup::receive_setting(&f.source, &quoted)
            .unwrap()
            .as_deref(),
        Some("updateInstead")
    );
    assert_eq!(backup::source_report(&f.db, &f.source).unwrap().matched, 1);
}
