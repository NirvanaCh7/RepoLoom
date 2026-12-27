use super::*;
use backup::{Convert, Link, Restore, manifest};
use repoloom_lib::models::SourceRepo;

const FULL: manifest::Options = manifest::Options {
    include_remotes: true,
    keep_missing: true,
};
const INVENTORY: manifest::Options = manifest::Options {
    include_remotes: false,
    keep_missing: false,
};

fn only(f: &Fixture) -> SourceRepo {
    let r = backup::source_report(&f.db, &f.source).unwrap();
    assert_eq!(r.repos.len(), 1, "{r:?}");
    r.repos.into_iter().next().unwrap()
}

fn publish_manifest(f: &Fixture) -> String {
    let p = manifest::preview(&f.db, &f.source, FULL).unwrap();
    manifest::save(&f.db, &f.source, FULL, &p.fingerprint).unwrap();
    backup::source_report(&f.db, &f.source)
        .unwrap()
        .manifest
        .revision
        .unwrap()
}

fn convert(f: &Fixture) -> Convert {
    let row = only(f);
    Convert {
        path: row.path,
        to_bare: !row.bare,
        expected_head: row.head,
        expected_branch: row.branch,
    }
}

fn link(f: &Fixture) -> Link {
    let row = only(f);
    Link {
        repo_id: f.repo.id,
        local_path: f.repo.path.clone(),
        path: row.path,
        expected_head: row.head,
        remote_name: "backup".into(),
    }
}

fn remote(dir: &Path, name: &str, url: &str) {
    git(dir, &["remote", "add", name, url]);
}

#[test]
fn moved_location_restores_origin_upstream_and_tracking_offline_then_can_push_backup() {
    let mut f = Fixture::seeded();
    let url = "https://example.org/forks/sample.git";
    let push = "ssh://git@example.org:2222/forks/sample.git";
    remote(&f.original, "origin", url);
    remote(&f.original, "upstream", "git@example.org:main/sample.git");
    for (key, value) in [
        ("remote.origin.pushurl", push),
        ("branch.topic/initial.remote", "upstream"),
        ("branch.topic/initial.merge", "refs/heads/main"),
        ("remote.pushDefault", "origin"),
    ] {
        git(&f.original, &["config", "--local", key, value]);
    }
    f.pushed();
    let marker = git(&f.target, &["config", "--local", "repoloom.sourceRepo"]);
    assert!(marker.starts_with("v2:") && !marker.contains(['/', '\\']));
    let revision = publish_manifest(&f);
    let entry = only(&f).saved.unwrap();
    assert_eq!(entry.push_remote.as_deref(), Some("origin"));
    assert_eq!(entry.tracking.unwrap().remote, "upstream");
    let next = f.root.with_file_name("another device");
    fs::rename(&f.root, &next).unwrap();
    f.source.path = next.to_string_lossy().into_owned();
    let target = next.join("Demo");
    let parent = f.root.with_file_name("restored");
    fs::create_dir(&parent).unwrap();
    let row = only(&f);
    let mut request = Restore {
        path: row.path,
        dest_parent: parent.to_string_lossy().into_owned(),
        expected_head: row.head,
        revision: Some(revision),
        remotes: vec!["origin".into()],
        pull_remote: Some("upstream".into()),
        push_remote: Some("origin".into()),
    };
    assert!(backup::restore_repository(&f.source, &request).is_err());
    assert!(!parent.join("Demo").exists());
    request.remotes.push("upstream".into());
    let restored = PathBuf::from(backup::restore_repository(&f.source, &request).unwrap());
    assert_eq!(git(&restored, &["remote"]), "backup\norigin\nupstream");
    assert_eq!(git(&restored, &["remote", "get-url", "origin"]), url);
    assert_eq!(
        git(&restored, &["remote", "get-url", "--push", "origin"]),
        push
    );
    assert_eq!(
        git(&restored, &["config", "branch.topic/initial.remote"]),
        "upstream"
    );
    assert_eq!(
        git(&restored, &["config", "branch.topic/initial.merge"]),
        "refs/heads/main"
    );
    assert_eq!(
        git(&restored, &["config", "branch.topic/initial.pushRemote"]),
        "origin"
    );
    assert_eq!(
        fs::canonicalize(git(&restored, &["remote", "get-url", "backup"])).unwrap(),
        fs::canonicalize(&target).unwrap()
    );
    commit(&restored, "readme", "new device");
    f.repo.path = restored.to_string_lossy().into_owned();
    f.pushed();
    assert_eq!(head(&target), head(&restored));
    assert_eq!(
        git(&target, &["config", "--local", "repoloom.sourceRepo"]),
        marker
    );
}

#[test]
fn preview_avoids_credentials_local_paths_helpers_and_ambiguous_urls() {
    let f = Fixture::seeded();
    remote(&f.original, "origin", "git@example.org:team/repo.git");
    for (name, url) in [
        ("other", "../somewhere"),
        ("sensitive", "https://user:pass@example.org/p.git"),
        ("private", "https://example.org/r.git?token=data"),
        ("multi", "https://example.org/a.git"),
        ("nested", "https://example.org/b.git"),
        ("insecure", "http://example.org/no.git"),
    ] {
        remote(&f.original, name, url);
    }
    git(
        &f.original,
        &[
            "config",
            "--add",
            "remote.multi.url",
            "https://example.org/c.git",
        ],
    );
    git(
        &f.original,
        &[
            "config",
            "--add",
            "remote.nested.pushurl",
            "file:///tmp/test",
        ],
    );
    f.pushed();
    let plan = manifest::preview(&f.db, &f.source, FULL).unwrap();
    assert_eq!(
        (plan.total, plan.with_remotes, plan.skipped_remotes),
        (1, 1, 6)
    );
    assert!(plan.json.contains("git@example.org:team/repo.git"));
    for pattern in [
        "somewhere",
        "token",
        "user:pass",
        "https://",
        "file:",
        "repoloom.sourceRepo",
        "备份 disk",
        f.original.to_str().unwrap(),
    ] {
        assert!(!plan.json.contains(pattern), "unexpected {pattern}");
    }
    let path = f.root.join(manifest::FILENAME);
    assert!(!path.exists());
    assert!(
        !manifest::preview(&f.db, &f.source, INVENTORY)
            .unwrap()
            .json
            .contains("example.org")
    );
    git(
        &f.original,
        &[
            "remote",
            "set-url",
            "origin",
            "https://example.org/changed.git",
        ],
    );
    assert!(manifest::save(&f.db, &f.source, FULL, &plan.fingerprint).is_err());
    assert!(!path.exists());
}

#[test]
fn invalid_manifests_do_not_replace_or_execute_anything_and_cannot_escape_location() {
    let f = Fixture::seeded();
    remote(&f.original, "origin", "https://example.org/team/repo.git");
    f.pushed();
    let plan = manifest::preview(&f.db, &f.source, FULL).unwrap();
    let path = f.root.join(manifest::FILENAME);
    for invalid in [
        "{}".to_string(),
        plan.json.replace("Demo", "../Demo"),
        plan.json.replace("Demo", "C:\\\\outside"),
        plan.json.replace("https://example.org", "file:///outside"),
        plan.json.replace("origin", "-upload"),
        plan.json
            .replace("https://example.org", "https://a:b@example.org"),
        plan.json.replace("\"version\": 1", "\"version\": 2"),
        " ".repeat(2 * 1024 * 1024 + 1),
    ] {
        fs::write(&path, &invalid).unwrap();
        let report = backup::source_report(&f.db, &f.source).unwrap();
        assert!(report.manifest.error.is_some());
        assert!(report.repos[0].saved.is_none());
        assert!(manifest::save(&f.db, &f.source, FULL, &plan.fingerprint).is_err());
        assert!(fs::read_to_string(&path).unwrap() == invalid);
    }
}

#[test]
fn incomplete_locations_and_changed_manifests_are_never_silently_replaced() {
    let f = Fixture::seeded();
    remote(
        &f.original,
        "origin",
        "https://example.org/group/source.git",
    );
    f.pushed();
    let rev = publish_manifest(&f);
    let p = manifest::preview(&f.db, &f.source, FULL).unwrap();
    let file = f.root.join(manifest::FILENAME);
    let changed = p.json.replace("group/source", "fork/source");
    fs::write(&file, &changed).unwrap();
    assert!(manifest::save(&f.db, &f.source, FULL, &p.fingerprint).is_err());
    let parent = f.root.with_file_name("fresh");
    fs::create_dir(&parent).unwrap();
    let request = Restore {
        path: only(&f).path,
        dest_parent: parent.to_string_lossy().into_owned(),
        expected_head: Some(head(&f.target)),
        revision: Some(rev),
        remotes: vec!["origin".into()],
        pull_remote: None,
        push_remote: None,
    };
    assert!(backup::restore_repository(&f.source, &request).is_err());
    assert!(!parent.join("Demo").exists());
    fs::rename(&f.target, f.root.with_file_name("offline")).unwrap();
    let report = backup::source_report(&f.db, &f.source).unwrap();
    assert_eq!(report.manifest.missing, vec!["Demo"]);
    assert!(manifest::preview(&f.db, &f.source, FULL).is_err());
    assert_eq!(fs::read_to_string(&file).unwrap(), changed);
    fs::rename(&f.root, f.root.with_file_name("unmounted")).unwrap();
    assert!(backup::source_report(&f.db, &f.source).is_err());
}
#[test]
fn legacy_backup_can_be_linked_explicitly_on_another_machine_without_a_push() {
    let mut f = Fixture::seeded();
    f.pushed();
    let old = head(&f.target);
    git(
        &f.target,
        &["config", "repoloom.sourceRepo", "/former/device/path"],
    );
    let second = f.root.with_file_name("second").join("Demo");
    fs::create_dir(second.parent().unwrap()).unwrap();
    git(
        &f.original,
        &["clone", "-q", "--no-local", ".", second.to_str().unwrap()],
    );
    commit(&second, "work", "pending");
    f.db.upsert_many(&[(gitinfo::probe(&second).unwrap(), None)], 2)
        .unwrap();
    f.repo =
        f.db.list_backup_repos()
            .unwrap()
            .into_iter()
            .find(|r| r.id != f.repo.id)
            .unwrap();
    let report = only(&f);
    assert_eq!(report.relations.len(), 2);
    assert!(
        report
            .relations
            .iter()
            .any(|r| r.repo_id == f.repo.id && r.remote.is_none() && r.verified)
    );
    let request = link(&f);
    backup::link_repository(&f.db, &f.source, &request).unwrap();
    backup::link_repository(&f.db, &f.source, &request).unwrap();
    assert_eq!(git(&second, &["remote"]), "backup\norigin");
    assert_eq!(head(&f.target), old);
    assert_eq!(
        git(&f.target, &["config", "repoloom.sourceRepo"]),
        "/former/device/path"
    );
    let report = only(&f);
    assert!(
        report
            .relations
            .iter()
            .any(|r| r.repo_id == f.repo.id && r.bound)
    );
    assert_eq!(
        report
            .relations
            .iter()
            .filter(|r| r.remote.is_some())
            .count(),
        2
    );
    f.pushed();
    assert_eq!(head(&f.target), head(&second));
    git(&f.target, &["config", "repoloom.sourceRepo", "different"]);
    f.skipped("另一个仓库");
}

#[test]
fn linking_rechecks_history_addresses_and_selected_paths() {
    let f = Fixture::seeded();
    f.pushed();
    let mut request = link(&f);
    git(&f.original, &["remote", "remove", "backup"]);
    assert!(only(&f).relations[0].verified);
    for bad in ["--mirror", "bad/path", "a.lock", ""] {
        request.remote_name = bad.into();
        assert!(backup::link_repository(&f.db, &f.source, &request).is_err());
    }
    request.remote_name = "backup".into();
    remote(&f.original, "backup", "https://example.org/original.git");
    assert!(backup::link_repository(&f.db, &f.source, &request).is_err());
    assert_eq!(
        git(&f.original, &["remote", "get-url", "backup"]),
        "https://example.org/original.git"
    );
    git(
        &f.original,
        &["remote", "set-url", "backup", f.target.to_str().unwrap()],
    );
    git(
        &f.original,
        &[
            "remote",
            "set-url",
            "--push",
            "backup",
            "https://example.org/conflict.git",
        ],
    );
    assert_eq!(backup::source_report(&f.db, &f.source).unwrap().matched, 0);
    assert!(backup::link_repository(&f.db, &f.source, &request).is_err());
    git(&f.original, &["remote", "remove", "backup"]);
    fs::rename(&f.target, f.root.with_file_name("genuine")).unwrap();
    git(&f.root, &["init", "-q", "-b", "main", "Demo"]);
    commit(&f.target, "file", "unrelated");
    assert!(!only(&f).relations[0].verified);
    assert!(backup::link_repository(&f.db, &f.source, &request).is_err());
    request.expected_head = Some(head(&f.target));
    assert!(backup::link_repository(&f.db, &f.source, &request).is_err());
    assert_eq!(git(&f.original, &["remote"]), "");
}

#[test]
fn direct_roundtrip_keeps_path_refs_stash_reflog_config_and_lfs_and_retains_drafts() {
    let mut f = Fixture::seeded();
    f.options.push_tags = true;
    f.pushed();
    let first = head(&f.target);
    remote(
        &f.target,
        "upstream",
        "https://example.org/another/project.git",
    );
    git(&f.target, &["notes", "add", "-m", "note"]);
    for content in ["first draft", "second draft"] {
        fs::write(f.target.join("readme"), content).unwrap();
        git(&f.target, &["stash", "push", "-qm", content]);
    }
    let refs = git(&f.target, &["show-ref"]);
    let stashes = git(&f.target, &["stash", "list"]);
    let object = f.target.join(".git/lfs/objects/ab/cd/blob");
    fs::create_dir_all(object.parent().unwrap()).unwrap();
    fs::write(&object, "test lfs").unwrap();
    fs::write(f.target.join("readme"), "dirty").unwrap();
    fs::write(f.target.join("local.txt"), "not tracked").unwrap();
    let request = convert(&f);
    let bare = backup::convert_repository(&f.source, &request).unwrap();
    assert!(bare.bare);
    assert!(gitinfo::is_bare_repo(&f.target));
    assert!(backup::convert_repository(&f.source, &request).is_err());
    let retained = PathBuf::from(&bare.retained);
    assert_eq!(
        fs::read_to_string(retained.join("readme")).unwrap(),
        "dirty"
    );
    assert_eq!(
        fs::read_to_string(retained.join("local.txt")).unwrap(),
        "not tracked"
    );
    assert_eq!(git(&f.target, &["show-ref"]), refs);
    assert_eq!(head(&f.target), first);
    let restored = backup::convert_repository(&f.source, &convert(&f)).unwrap();
    assert!(!restored.bare);
    assert!(gitinfo::is_bare_repo(Path::new(&restored.retained)));
    assert_eq!(git(&f.target, &["show-ref"]), refs);
    assert_eq!(git(&f.target, &["stash", "list"]), stashes);
    assert_eq!(git(&f.target, &["notes", "show"]), "note");
    assert_eq!(git(&f.target, &["remote"]), "upstream");
    assert_eq!(fs::read_to_string(&object).unwrap(), "test lfs");
    assert_eq!(
        fs::read_to_string(f.target.join("readme")).unwrap(),
        "initial"
    );
    assert_eq!(git(&f.target, &["status", "--porcelain"]), "");
    assert_eq!(
        backup::receive_setting(&f.source, &f.target)
            .unwrap()
            .as_deref(),
        Some("updateInstead")
    );
    commit(&f.original, "readme", "after roundtrip");
    f.pushed();
    assert_eq!(head(&f.target), head(&f.original));
}

#[test]
fn conversions_reject_outside_paths_stale_head_locks_and_incomplete_objects() {
    let f = Fixture::seeded();
    f.pushed();
    let mut request = convert(&f);
    request.path = fs::canonicalize(&f.original)
        .unwrap()
        .to_string_lossy()
        .into_owned();
    assert!(backup::convert_repository(&f.source, &request).is_err());
    let old = convert(&f);
    commit(&f.target, "readme", "other head");
    assert!(backup::convert_repository(&f.source, &old).is_err());
    let now = convert(&f);
    let lock = f.target.join(".git/index.lock");
    fs::write(&lock, "busy").unwrap();
    assert!(backup::convert_repository(&f.source, &now).is_err());
    fs::remove_file(lock).unwrap();
    let sha = head(&f.target);
    let object = f
        .target
        .join(".git/objects")
        .join(&sha[..2])
        .join(&sha[2..]);
    fs::remove_file(object).unwrap();
    assert!(backup::convert_repository(&f.source, &now).is_err());
    assert!(f.target.join(".git").is_dir());
    assert_eq!(fs::read_dir(&f.root).unwrap().count(), 1);
}

#[test]
fn deep_backup_location_scanning_does_not_enlarge_server_exports() {
    let f = Fixture::seeded();
    let deep = f.root.join("team/a/b/c");
    fs::create_dir_all(&deep).unwrap();
    git(&deep, &["init", "-q", "--bare", "-b", "main", "Demo.git"]);
    assert!(backup::find_source_repos(&f.root, 3).is_empty());
    let row = only(&f);
    assert_eq!(row.relative_path, "team/a/b/c/Demo.git");
    assert!(row.bare);
    assert!(row.head.is_none());
    publish_manifest(&f);
    let request = convert(&f);
    let result = backup::convert_repository(&f.source, &request).unwrap();
    assert!(!result.bare);
    assert!(deep.join("Demo.git/.git").is_dir());
    assert!(only(&f).saved.unwrap().bare); // snapshots are never modified in the background
}

#[cfg(unix)]
#[test]
fn symlinked_manifest_and_metadata_are_not_followed() {
    let f = Fixture::seeded();
    f.pushed();
    let path = f.root.join(manifest::FILENAME);
    let untouched = f.original.join("untouched");
    fs::write(&untouched, "keep").unwrap();
    std::os::unix::fs::symlink(&untouched, &path).unwrap();
    assert!(manifest::preview(&f.db, &f.source, FULL).is_err());
    let request = convert(&f);
    std::os::unix::fs::symlink(&untouched, f.target.join(".git/linked")).unwrap();
    assert!(backup::convert_repository(&f.source, &request).is_err());
    assert_eq!(fs::read_to_string(untouched).unwrap(), "keep");
}
#[test]
fn private_and_public_remotes_restore_independently_without_contacting_either_site() {
    let f = Fixture::seeded();
    remote(
        &f.original,
        "origin",
        "https://example.org/official/app.git",
    );
    remote(
        &f.original,
        "private",
        "git@example.org:me/internal-app.git",
    );
    git(
        &f.original,
        &["config", "--local", "remote.pushDefault", "private"],
    );
    f.pushed();
    let revision = publish_manifest(&f);
    let row = only(&f);
    let entry = row.saved.as_ref().unwrap();
    assert!(entry.tracking.is_none());
    assert_eq!(entry.push_remote.as_deref(), Some("private"));
    let parent = f.root.with_file_name("destination");
    fs::create_dir(&parent).unwrap();
    let mut request = Restore {
        path: row.path,
        dest_parent: parent.to_string_lossy().into_owned(),
        expected_head: row.head,
        revision: Some(revision),
        remotes: vec!["origin".into(), "private".into()],
        pull_remote: Some("origin".into()),
        push_remote: Some("private".into()),
    };
    let restored = PathBuf::from(backup::restore_repository(&f.source, &request).unwrap());
    assert_eq!(git(&restored, &["remote"]), "backup\norigin\nprivate");
    assert_eq!(
        git(&restored, &["config", "branch.topic/initial.remote"]),
        "origin"
    );
    assert_eq!(
        git(&restored, &["config", "branch.topic/initial.pushRemote"]),
        "private"
    );
    assert_eq!(
        git(&restored, &["config", "branch.topic/initial.merge"]),
        "refs/heads/topic/initial"
    );
    let offline = parent.with_file_name("offline");
    fs::create_dir(&offline).unwrap();
    request.dest_parent = offline.to_string_lossy().into_owned();
    request.push_remote = None;
    request.pull_remote = None;
    request.remotes.clear();
    let clone = PathBuf::from(backup::restore_repository(&f.source, &request).unwrap());
    assert_eq!(git(&clone, &["remote"]), "backup");
    assert_eq!(git(&clone, &["config", "push.default"]), "nothing");
    assert_eq!(
        git(
            &clone,
            &["for-each-ref", "--format=%(upstream)", "refs/heads"]
        ),
        ""
    );
}
#[test]
fn partial_refresh_preserves_other_devices_remotes_and_installs_exact_preview_bytes() {
    let f = Fixture::seeded();
    remote(
        &f.original,
        "origin",
        "https://example.org/team/community.git",
    );
    remote(&f.original, "private", "git@example.org:me/restricted.git");
    f.pushed();
    publish_manifest(&f);
    git(&f.original, &["remote", "remove", "private"]);
    let preview = manifest::preview(&f.db, &f.source, FULL).unwrap();
    assert!(
        preview
            .changes
            .iter()
            .any(|note| note.contains("沿用") && note.contains("private"))
    );
    assert!(preview.json.contains("restricted.git"));
    let replace = manifest::Options {
        keep_missing: false,
        ..FULL
    };
    let other = manifest::preview(&f.db, &f.source, replace).unwrap();
    assert!(
        other
            .changes
            .iter()
            .any(|note| note.contains("移除") && note.contains("private"))
    );
    assert!(!other.json.contains("restricted.git"));
    assert!(manifest::save(&f.db, &f.source, replace, &preview.fingerprint).is_err());
    manifest::save(&f.db, &f.source, FULL, &preview.fingerprint).unwrap();
    assert_eq!(
        fs::read_to_string(f.root.join(manifest::FILENAME)).unwrap(),
        preview.json
    );
    assert!(manifest::save(&f.db, &f.source, replace, &other.fingerprint).is_err());
}

#[test]
fn unlinked_backup_can_supply_reviewable_urls_but_not_local_paths() {
    let f = Fixture::seeded();
    f.pushed();
    git(&f.original, &["remote", "remove", "backup"]);
    remote(&f.target, "origin", "https://example.org/existing/demo.git");
    remote(&f.target, "disk", "../another");
    let plan = manifest::preview(&f.db, &f.source, FULL).unwrap();
    assert_eq!(plan.with_remotes, 1);
    assert!(plan.changes[0].contains("备份库本身"));
    assert!(plan.json.contains("existing/demo"));
    assert!(!plan.json.contains("../another"));
}
#[test]
fn stale_catalog_addresses_require_proven_ancestry_and_a_current_revision() {
    let f = Fixture::seeded();
    remote(
        &f.original,
        "origin",
        "https://example.org/team/project.git",
    );
    f.pushed();
    let revision = publish_manifest(&f);
    commit(&f.original, "recent", "next");
    f.pushed();
    let row = only(&f);
    assert!(row.previous_snapshot);
    let parent = f.root.with_file_name("next");
    fs::create_dir(&parent).unwrap();
    let mut request = Restore {
        path: row.path,
        dest_parent: parent.to_string_lossy().into_owned(),
        expected_head: row.head,
        revision: Some(revision),
        remotes: vec!["origin".into()],
        pull_remote: Some("origin".into()),
        push_remote: None,
    };
    let next = PathBuf::from(backup::restore_repository(&f.source, &request).unwrap());
    assert_eq!(head(&next), head(&f.target));
    assert_eq!(git(&next, &["remote"]), "backup\norigin");
    assert_eq!(git(&next, &["config", "push.default"]), "nothing");

    // A different project with an identical path and branch must not inherit these URLs.
    fs::rename(&f.target, f.root.with_file_name("original")).unwrap();
    git(&f.root, &["init", "-q", "-b", "topic/initial", "Demo"]);
    commit(&f.target, "different", "different project");
    let other = f.root.with_file_name("replacement");
    fs::create_dir(&other).unwrap();
    request.dest_parent = other.to_string_lossy().into_owned();
    let other_row = only(&f);
    assert!(!other_row.previous_snapshot);
    assert!(manifest::preview(&f.db, &f.source, FULL).is_err());
    request.expected_head = other_row.head;
    assert!(backup::restore_repository(&f.source, &request).is_err());
    assert!(!other.join("Demo").exists());
}

#[test]
fn diverged_checkouts_can_link_on_shared_commits_but_are_never_force_pushed() {
    let f = Fixture::seeded();
    f.pushed();
    git(&f.original, &["remote", "remove", "backup"]);
    commit(&f.target, "readme", "from another device");
    let saved = head(&f.target);
    commit(&f.original, "readme", "local");
    assert!(only(&f).relations[0].verified);
    backup::link_repository(&f.db, &f.source, &link(&f)).unwrap();
    assert_eq!(head(&f.target), saved);
    let attempted = f.run();
    assert_eq!(attempted.pushed, 0);
    assert_eq!(head(&f.target), saved);
}

#[test]
fn registered_backup_worktrees_are_visible_without_becoming_their_own_sources() {
    let f = Fixture::seeded();
    git(&f.root, &["init", "-q", "-b", "main", "build"]);
    let nested = f.root.join("build");
    f.db.upsert_many(&[(gitinfo::probe(&nested).unwrap(), None)], 1)
        .unwrap();
    let row = only(&f);
    assert!(row.indexed && row.relations.is_empty());
    assert_eq!(row.name, "build");
}
