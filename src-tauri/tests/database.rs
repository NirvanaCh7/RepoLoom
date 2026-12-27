//! SQLite index checks independent of the filesystem and Git.
use std::path::Path;

use repoloom_lib::{db::Db, gitinfo::Probe, models::RepoQuery};

fn sample(n: usize) -> Probe {
    Probe {
        name: "demo".into(),
        path: format!("/workspace/{n}/demo"),
        kind: "worktree".into(),
        last_commit_at: Some(1_700_000_000_000),
        ..Default::default()
    }
}

#[test]
fn paging_is_stable_past_the_old_limit_and_recovers_after_removal() {
    let db = Db::open(Path::new(":memory:")).unwrap();
    let probes: Vec<_> = (0..1001).map(|i| (sample(i), None)).collect();
    db.upsert_many(&probes, 42).unwrap();
    for sort in ["recent", "name", "size", "dirty", "path"] {
        let mut query = RepoQuery {
            status: Some("active".into()),
            sort: Some(sort.into()),
            limit: Some(100),
            ..Default::default()
        };
        let mut seen = std::collections::HashSet::new();
        for offset in (0..=1000).step_by(100) {
            query.offset = Some(offset);
            let page = db.list_repo_page(&query).unwrap();
            assert_eq!(page.total, 1001);
            assert_eq!(page.offset, offset);
            assert_eq!(page.repos.len(), if offset == 1000 { 1 } else { 100 });
            for repo in page.repos {
                assert!(
                    seen.insert(repo.id),
                    "duplicate repo while sorting by {sort}"
                );
            }
        }
        assert_eq!(seen.len(), 1001);
    }

    let query = RepoQuery {
        limit: Some(100),
        offset: Some(1000),
        ..Default::default()
    };
    let last = db.list_repo_page(&query).unwrap();
    db.forget_repo(last.repos[0].id, "index", 44).unwrap();
    let page = db.list_repo_page(&query).unwrap();
    assert_eq!(
        (page.total, page.offset, page.repos.len()),
        (1000, 900, 100)
    );
}

#[test]
fn backup_picker_returns_all_active_repos_beyond_the_former_limit() {
    let db = Db::open(Path::new(":memory:")).unwrap();
    let probes: Vec<_> = (0..5003).map(|i| (sample(i), None)).collect();
    db.upsert_many(&probes, 42).unwrap();
    let all = db.list_backup_repos().unwrap();
    assert_eq!(all.len(), 5003);
    db.set_status(all[0].id, "missing").unwrap();
    db.set_status(all[1].id, "archived").unwrap();
    let active = db.list_backup_repos().unwrap();
    assert_eq!(active.len(), 5001);
    assert!(
        active
            .iter()
            .map(|r| r.id)
            .eq(all[2..].iter().map(|r| r.id))
    );
}

#[test]
fn search_matches_literals_and_returns_filtered_counts() {
    let db = Db::open(Path::new(":memory:")).unwrap();
    let root = db.add_root("/workspace", 1).unwrap();
    let mut repo = sample(0);
    repo.name = "a_b^c%".into();
    repo.remote_url = Some("https://git.example.test/group/repo.git".into());
    repo.head_sha = Some("fedcba1234".into());
    repo.head_author = Some("RepoLoom Tester".into());
    repo.dirty_files = 2;
    let mut other = sample(1);
    other.name = "axb^cy".into();
    db.upsert_many(&[(repo, Some(root.id)), (other, None)], 10)
        .unwrap();
    let all = db.list_repo_page(&Default::default()).unwrap();
    assert_eq!((all.total, all.with_remote), (2, 1));
    let id = all.repos.iter().find(|r| r.root_id.is_some()).unwrap().id;
    db.set_favorite(id, true).unwrap();
    for search in [
        "_",
        "%",
        "^c%",
        "git.example.test/group",
        "Fedcba",
        "tester",
    ] {
        let mut query = RepoQuery {
            search: Some(search.into()),
            ..Default::default()
        };
        let page = db.list_repo_page(&query).unwrap();
        assert_eq!((page.total, page.with_remote), (1, 1), "query {search}");
        assert_eq!(page.repos[0].id, id);
        query.status = Some("active".into());
        query.root_id = Some(root.id);
        query.dirty_only = true;
        query.favorite_only = true;
        assert_eq!(db.list_repo_page(&query).unwrap().total, 1);
        query.status = Some("missing".into());
        let empty = db.list_repo_page(&query).unwrap();
        assert_eq!((empty.total, empty.with_remote, empty.offset), (0, 0, 0));
    }
    db.set_status(id, "missing").unwrap();
    let stats = db.stats().unwrap();
    assert_eq!((stats.active, stats.dirty, stats.missing), (1, 0, 1));
}

mod common;

#[test]
fn upgrades_v010_once_preserving_index_and_user_data() {
    let dir = common::TestDir::new("upgrade");
    let path = dir.0.join("index.db");
    let old = rusqlite::Connection::open(&path).unwrap();
    old.execute_batch(include_str!("../src/schema/v0.sql"))
        .unwrap();
    old.execute_batch("
        INSERT INTO roots (id, path, created_at) VALUES (7, '/work', 1);
        INSERT INTO repos (id, path, name, favorite, notes, first_seen_at, last_seen_at, root_id, git_bytes, size_bytes)
        VALUES (42, '/work/demo', 'demo', 1, 'keep me', 1, 9, 7, 12, 12);
        INSERT INTO settings VALUES ('onboarded', '1');
        INSERT INTO ignored_repos VALUES ('/work/ignored', 'index', 2);
        INSERT INTO backup_sources (name, path, created_at) VALUES ('backup', '/storage', 3);
        INSERT INTO scans (started_at, finished_at, duration_ms) VALUES (3, 5, 2);
    ").unwrap();
    drop(old);
    for _ in 0..2 {
        let db = Db::open(&path).unwrap();
        let repo = db.get_repo(42).unwrap().unwrap();
        assert!(repo.favorite);
        assert_eq!(repo.notes.as_deref(), Some("keep me"));
        assert_eq!(repo.root_id, Some(7));
        assert_eq!(repo.git_bytes, 12);
        assert_eq!(db.stats().unwrap().last_scan_at, Some(5));
        assert_eq!(db.get_setting("onboarded").unwrap().as_deref(), Some("1"));
        assert!(db.ignored_set().unwrap().contains("/work/ignored"));
        assert_eq!(db.list_backup_sources().unwrap()[0].path, "/storage");
        assert_eq!(db.quick_check().unwrap(), "ok");
    }
    let conn = rusqlite::Connection::open(&path).unwrap();
    let version: i64 = conn
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap();
    assert_eq!(version, 3);
    let indexes: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM sqlite_schema WHERE name = 'idx_repos_recent'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(indexes, 1);
    drop(conn);

    // Foreign-key actions must remain enabled on every connection, even without migration.
    let db = Db::open(&path).unwrap();
    db.remove_root(7, false).unwrap();
    assert_eq!(db.get_repo(42).unwrap().unwrap().root_id, None);
    assert!(!db.toggle_favorite(42).unwrap());
    assert!(db.toggle_favorite(42).unwrap());
    assert!(db.toggle_favorite(999).is_err());
}

#[test]
fn migration_repairs_legacy_size_columns_and_rejects_unknown_versions() {
    let dir = common::TestDir::new("legacy");
    let path = dir.0.join("index.db");
    let conn = rusqlite::Connection::open(&path).unwrap();
    conn.execute_batch(include_str!("../src/schema/v0.sql"))
        .unwrap();
    conn.execute_batch(
        "
        ALTER TABLE repos DROP COLUMN ignored_bytes;
        ALTER TABLE repos DROP COLUMN untracked_bytes;
        INSERT INTO repos (path, name, first_seen_at, last_seen_at) VALUES ('/demo', 'demo', 1, 2);
    ",
    )
    .unwrap();
    drop(conn);
    let db = Db::open(&path).unwrap();
    let repo = db.list_repos(&Default::default()).unwrap().pop().unwrap();
    assert_eq!((repo.ignored_bytes, repo.untracked_bytes), (0, 0));
    drop(db);

    let conn = rusqlite::Connection::open(&path).unwrap();
    conn.pragma_update(None, "user_version", 999).unwrap();
    assert!(Db::open(&path).is_err());
    let version: i64 = conn
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .unwrap();
    assert_eq!(version, 999);
}

#[test]
fn failed_migration_never_leaves_a_partially_upgraded_database() {
    let dir = common::TestDir::new("failed-migration");
    let path = dir.0.join("index.db");
    let conn = rusqlite::Connection::open(&path).unwrap();
    conn.execute_batch("CREATE TABLE repos (id INTEGER PRIMARY KEY, path TEXT)")
        .unwrap();
    assert!(Db::open(&path).is_err());
    let version: i64 = conn
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .unwrap();
    assert_eq!(version, 0);
    let roots: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM sqlite_schema WHERE name = 'roots'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(roots, 0, "schema creation must be rolled back too");
}
#[test]
fn github_migration_is_atomic_and_preserves_v1_index() {
    let dir = common::TestDir::new("github-migration");
    let path = dir.0.join("index.db");
    let conn = rusqlite::Connection::open(&path).unwrap();
    conn.execute_batch(include_str!("../src/schema/v0.sql"))
        .unwrap();
    conn.execute_batch(
        "PRAGMA user_version = 1;
         INSERT INTO repos(id, path, name, notes, favorite, first_seen_at, last_seen_at)
         VALUES(42, '/src/demo', 'demo', 'keep this note', 1, 10, 20);
         CREATE TABLE github_archives (foreign_data TEXT);
         INSERT INTO github_archives VALUES ('keep this too');",
    )
    .unwrap();
    // Force the *last* v2 DDL statement to fail. Earlier steps must roll back.
    assert!(Db::open(&path).is_err());
    assert_eq!(
        conn.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
            .unwrap(),
        1
    );
    let partial: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM sqlite_schema WHERE type='table' AND name GLOB 'github_*'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(partial, 1);
    let original: String = conn
        .query_row("SELECT foreign_data FROM github_archives", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(original, "keep this too");
    conn.execute_batch("ALTER TABLE github_archives RENAME TO other_archives")
        .unwrap();
    drop(conn);
    for _ in 0..2 {
        let db = Db::open(&path).unwrap();
        let repo = db.get_repo(42).unwrap().unwrap();
        assert!(repo.favorite);
        assert_eq!(repo.notes.as_deref(), Some("keep this note"));
    }
}
#[test]
fn activity_migration_preserves_v2_records_and_rolls_back_on_collision() {
    let dir = common::TestDir::new("activity-migration");
    let path = dir.0.join("index.db");
    let conn = rusqlite::Connection::open(&path).unwrap();
    conn.execute_batch(include_str!("../src/schema/v0.sql"))
        .unwrap();
    conn.execute_batch(include_str!("../src/schema/v2.sql"))
        .unwrap();
    conn.execute_batch(
        "PRAGMA user_version=2;
         INSERT INTO github_pins VALUES ('demo/project', '保留', 'local', 123);
         INSERT INTO github_cache VALUES (0, 'usage', '{\"example\":1}');
         CREATE TABLE github_watch_items (prior TEXT);
         INSERT INTO github_watch_items VALUES ('old');",
    )
    .unwrap();
    let query_number = |sql: &str| conn.query_row(sql, [], |row| row.get::<_, i64>(0)).unwrap();
    assert!(Db::open(&path).is_err());
    assert_eq!(query_number("PRAGMA user_version"), 2);
    assert_eq!(
        query_number(
            "SELECT COUNT(*) FROM sqlite_schema WHERE name IN ('github_watches','github_items')"
        ),
        0
    );
    assert_eq!(
        query_number("SELECT COUNT(*) FROM github_watch_items WHERE prior='old'"),
        1
    );
    conn.execute_batch("ALTER TABLE github_watch_items RENAME TO old_table;")
        .unwrap();
    for _ in 0..2 {
        drop(Db::open(&path).unwrap());
        assert_eq!(query_number("PRAGMA user_version"), 3);
        assert_eq!(
            query_number("SELECT COUNT(*) FROM github_pins WHERE note='保留'"),
            1
        );
        assert_eq!(
            query_number(
                "SELECT json_extract(data,'$.example') FROM github_cache WHERE account=0 AND kind='usage'"
            ),
            1
        );
        assert_eq!(query_number("SELECT COUNT(*) FROM github_watches"), 0);
        assert_eq!(
            query_number("SELECT COUNT(*) FROM pragma_foreign_key_check"),
            0
        );
    }
}
