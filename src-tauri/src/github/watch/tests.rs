use super::*;
use crate::github::{
    Service,
    api::Rate,
    tests::{Reply, account, job, repo, scripted},
};
use std::path::Path;
use tempfile::tempdir;

fn spec(kind: Kind) -> Spec {
    Spec {
        kind,
        name: "demo/project".into(),
        number: 9,
        topics: vec![Topic::Issue, Topic::Pull],
        minutes: 30,
        muted: false,
        note: "test".into(),
    }
}
fn sample(pull: bool, comments: u64) -> Value {
    let mut obj = json!({"id":444,"number":9,"repository_url":"https://api.github.com/repos/demo/project",
        "title":"Track me","state":"open","comments":comments,
        "user":{"login":"other"},"labels":[{"name":"docs"}],"updated_at":"2026-12-01T12:00:00Z"});
    if pull {
        obj["pull_request"] = json!({"merged_at":null});
    }
    obj
}
fn save(db: &Db, api: &Api<'_>, tracker: &mut Record) {
    let (mut next, pages) = fetch::check(api, tracker, Some(&account())).unwrap();
    next.finish(now_ms(), None);
    db.save_watch(&next, &pages, &[]).unwrap();
    *tracker = next;
}
const ISSUES: &str = "/repos/demo/project/issues?state=all&sort=updated&direction=desc&per_page=50";

#[test]
fn overlapping_watches_share_one_read_flag_and_survive_restart_and_unfollow() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("activity.db");
    let db = Db::open(&path).unwrap();
    let service = Service::default();
    let job = job(&service);
    let mut project = Record::new(7, spec(Kind::Repo)).unwrap();
    let mut single = Record::new(7, spec(Kind::Pull)).unwrap();
    db.insert_watch(&mut project).unwrap();
    db.insert_watch(&mut single).unwrap();
    let metadata = || Reply::get("/repos/demo/project", repo("demo/project", 77));
    let pull_url = "/repos/demo/project/pulls/9";
    let mut detail = sample(true, 1);
    detail["head"] = json!({"sha":"a".repeat(40)});
    let mut pushed = detail.clone();
    pushed["head"] = json!({"sha":"b".repeat(40)});
    let (api, server) = scripted(
        &job,
        vec![
            metadata(),
            Reply::get(ISSUES, json!([sample(true, 1)])).headers("ETag: \"list\""),
            Reply::get(pull_url, detail.clone()).headers("ETag: \"pull\""),
            metadata(),
            Reply::get(ISSUES, Value::Null)
                .conditional("\"list\"")
                .status(304),
            Reply::get(pull_url, pushed).conditional("\"pull\""),
            metadata(),
            Reply::get(ISSUES, json!([sample(true, 1)])).conditional("\"list\""),
            metadata(),
            Reply::get(ISSUES, json!([sample(true, 2)])),
        ],
    );
    save(&db, &api, &mut project);
    save(&db, &api, &mut single);
    let state = db.activity_view(7).unwrap();
    assert_eq!(state["items"].as_array().unwrap().len(), 1);
    assert_eq!(state["items"][0]["sources"].as_array().unwrap().len(), 2);
    let id = state["items"][0]["id"].as_i64().unwrap();
    let original = state["items"][0]["changedAt"].as_i64().unwrap();
    assert_eq!(db.watch_status(7).unwrap()["unread"], 0);
    save(&db, &api, &mut project);
    assert_eq!(db.watch_status(7).unwrap()["unread"], 0);
    save(&db, &api, &mut single);
    db.mark_activity(7, &[(id, original)], false).unwrap(); // stale request
    assert_eq!(db.watch_status(7).unwrap()["unread"], 1);
    let stamp = db.activity_view(7).unwrap()["items"][0]["changedAt"]
        .as_i64()
        .unwrap();
    db.mark_activity(8, &[(id, stamp)], false).unwrap();
    assert_eq!(db.watch_status(7).unwrap()["unread"], 1);
    db.mark_activity(7, &[(id, stamp)], false).unwrap();
    save(&db, &api, &mut project);
    assert_eq!(db.watch_status(7).unwrap()["unread"], 0);
    save(&db, &api, &mut project);
    server.join().unwrap();
    drop(db);
    let db = Db::open(&path).unwrap();
    assert_eq!(db.watch_status(7).unwrap()["unread"], 1);
    assert_eq!(db.watch_status(8).unwrap()["total"], 0);
    db.remove_watch(7, project.watch.id).unwrap();
    assert_eq!(db.activity_item(7, id).unwrap().comments, Some(2));
    assert!(db.activity_item(8, id).is_err());
    single.watch.spec.muted = true;
    db.save_watch(&single, &[], &[]).unwrap();
    assert_eq!(db.watch_status(7).unwrap()["unread"], 0);
    db.remove_watch(7, single.watch.id).unwrap();
    assert!(db.activity_item(7, id).is_err());
}

#[test]
fn related_search_merges_roles_and_does_not_replace_data_on_partial_failure() {
    let db = Db::open(Path::new(":memory:")).unwrap();
    let service = Service::default();
    let job = job(&service);
    let mut watch = Record::new(7, spec(Kind::Related)).unwrap();
    db.insert_watch(&mut watch).unwrap();
    let path = |query: &str| {
        format!(
            "/search/issues?q={}&sort=updated&order=desc&per_page=50",
            segment(query)
        )
    };
    let search = |query: &str| {
        Reply::get(
            &path(query),
            json!({"items":[sample(true,2)],"total_count":100,"incomplete_results":false}),
        )
        .headers("X-RateLimit-Remaining: 17\r\nX-RateLimit-Limit: 30")
    };
    let (api, server) = scripted(
        &job,
        vec![
            search("author:tester"),
            search("assignee:tester"),
            search("mentions:tester"),
            search("commenter:tester"),
            search("is:pr review-requested:tester"),
            Reply::get(&path("author:tester"), json!({"items":[]})),
            Reply::get(
                &path("assignee:tester"),
                json!({"items":[],"incomplete_results":true}),
            ),
        ],
    );
    save(&db, &api, &mut watch);
    assert!(watch.watch.truncated);
    assert_eq!(job.search_rate().remaining, Some(17));
    assert_eq!(job.rate(true).remaining, None);
    let view = db.activity_view(7).unwrap();
    assert_eq!(view["items"].as_array().unwrap().len(), 1);
    assert_eq!(view["items"][0]["sources"].as_array().unwrap().len(), 5);
    assert!(fetch::check(&api, &watch, Some(&account())).is_err());
    assert_eq!(db.activity_view(7).unwrap(), view);
    server.join().unwrap();
}

#[test]
fn due_schedule_respects_manual_mode_scope_errors_and_quota_reserve() {
    let db = Db::open(Path::new(":memory:")).unwrap();
    let service = Service::default();
    let mut job = job(&service);
    let mut record = Record::new(7, spec(Kind::Issue)).unwrap();
    db.insert_watch(&mut record).unwrap();
    assert!(db.due_watch(0, now_ms()).unwrap().is_none());
    assert!(db.due_watch(7, now_ms()).unwrap().is_some());
    let now = now_ms();
    record.finish(now, None);
    db.save_watch(&record, &[], &[]).unwrap();
    let next = now + 1_800_000;
    assert!(db.due_watch(7, next - 1).unwrap().is_none());
    assert!(db.due_watch(7, next).unwrap().is_some());
    for _ in 0..5 {
        record.finish(now, Some("offline".into()));
    }
    assert!(record.watch.next_at.unwrap() > next);
    let mut manual = spec(Kind::Issue);
    manual.minutes = 0;
    record.edit(manual).unwrap();
    db.save_watch(&record, &[], &[]).unwrap();
    assert!(db.due_watch(7, i64::MAX).unwrap().is_none());
    assert!(Record::new(0, spec(Kind::Related)).is_err());
    assert!(
        Record::new(
            0,
            Spec {
                minutes: 1,
                ..spec(Kind::Issue)
            }
        )
        .is_err()
    );
    let status = service
        .execute(&db, None, Request::WatchTick, &|_| panic!())
        .unwrap();
    assert_eq!(status["total"], 0);
    job.automatic = true;
    job.set_rate(
        true,
        Rate {
            remaining: Some(4),
            limit: Some(60),
            reset_at: Some(next),
            ..Default::default()
        },
    );
    let api = Api::fixture(&job, "http://127.0.0.1:1".into());
    assert!(api.get("/user").unwrap_err().message.contains("保留余量"));
}

#[test]
fn tracks_release_and_branch_tip_and_rejects_replaced_repository_identity() {
    let service = Service::default();
    let job = job(&service);
    let db = Db::open(Path::new(":memory:")).unwrap();
    let mut tracker = Record::new(
        0,
        Spec {
            topics: vec![Topic::Commit, Topic::Release],
            ..spec(Kind::Repo)
        },
    )
    .unwrap();
    db.insert_watch(&mut tracker).unwrap();
    let (api, server) = scripted(
        &job,
        vec![
            Reply::get("/repos/demo/project", repo("demo/project", 10)),
            Reply::get(
                "/repos/demo/project/releases?per_page=15",
                json!([
                    {"id":15,"tag_name":"v1","published_at":"2026-12-23T00:00:00Z"},
                    {"id":16,"tag_name":"draft","draft":true}
                ]),
            ),
            Reply::get(
                "/repos/demo/project/commits?per_page=1",
                json!([{"sha":"a".repeat(40),
            "commit":{"message":"first\nignored","committer":{"date":"2026-12-25T01:00:00Z"}}}]),
            ),
            Reply::get("/repos/demo/project", repo("demo/project", 11)),
        ],
    );
    save(&db, &api, &mut tracker);
    let view = db.activity_view(0).unwrap();
    assert_eq!(view["items"].as_array().unwrap().len(), 2);
    assert_eq!(view["items"][0]["title"], "first");
    assert_eq!(view["items"][1]["title"], "v1");
    assert!(
        fetch::check(&api, &tracker, None)
            .unwrap_err()
            .contains("ID")
    );
    server.join().unwrap();
    db.reset_all().unwrap();
    assert_eq!(db.watch_status(0).unwrap()["total"], 0);
}
#[test]
fn short_issue_link_recognizes_pr_and_reports_only_real_changes() {
    let db = Db::open(Path::new(":memory:")).unwrap();
    let service = Service::default();
    let job = job(&service);
    let mut tracker = Record::new(7, spec(Kind::Issue)).unwrap();
    db.insert_watch(&mut tracker).unwrap();
    let url = "/repos/demo/project/pulls/9";
    let mut detail = sample(true, 2);
    detail["head"] = json!({"sha":"a".repeat(40)});
    let mut changed = detail.clone();
    changed["head"] = json!({"sha":"b".repeat(40)});
    changed["merged"] = json!(true);
    changed["comments"] = json!(4);
    changed["title"] = json!("Updated");
    let (api, server) = scripted(
        &job,
        vec![
            Reply::get("/repos/demo/project/issues/9", sample(true, 2)),
            Reply::get(url, detail).headers("ETag: \"detail\""),
            Reply::get(url, changed).conditional("\"detail\""),
        ],
    );
    save(&db, &api, &mut tracker);
    assert_eq!(tracker.watch.spec.kind, Kind::Pull);
    let state = db.activity_view(7).unwrap();
    assert_eq!(state["items"][0]["change"], "");
    assert_eq!(state["summary"]["unread"], 0);
    save(&db, &api, &mut tracker);
    let state = db.activity_view(7).unwrap();
    assert_eq!(
        state["items"][0]["change"],
        "已合并 · PR 提交已更新 · 新增 2 条评论 · 标题变化"
    );
    assert_eq!(state["summary"]["unread"], 1);
    assert_eq!(state["watches"][0]["kind"], "pull");
    server.join().unwrap();
}

#[test]
fn changing_repository_topics_keeps_read_flags_for_remaining_kinds() {
    let db = Db::open(Path::new(":memory:")).unwrap();
    let service = Service::default();
    let job = job(&service);
    let mut tracker = Record::new(0, spec(Kind::Repo)).unwrap();
    db.insert_watch(&mut tracker).unwrap();
    let mut issue = sample(false, 0);
    issue["number"] = json!(10);
    let (api, server) = scripted(
        &job,
        vec![
            Reply::get("/repos/demo/project", repo("demo/project", 77)),
            Reply::get(ISSUES, json!([issue, sample(true, 2)])),
        ],
    );
    save(&db, &api, &mut tracker);
    server.join().unwrap();
    let items = db.activity_view(0).unwrap()["items"]
        .as_array()
        .unwrap()
        .clone();
    assert_eq!(items.len(), 2);
    let pull = items.iter().find(|i| i["kind"] == "pull").unwrap();
    db.mark_activity(
        0,
        &[(
            pull["id"].as_i64().unwrap(),
            pull["changedAt"].as_i64().unwrap(),
        )],
        true,
    )
    .unwrap();
    let edit = Spec {
        topics: vec![Topic::Pull],
        ..spec(Kind::Repo)
    };
    service
        .execute(
            &db,
            None,
            Request::ConfigureWatch {
                id: tracker.watch.id,
                spec: edit,
            },
            &|_| {},
        )
        .unwrap();
    let state = db.activity_view(0).unwrap();
    assert_eq!(state["items"].as_array().unwrap().len(), 1);
    assert_eq!(state["items"][0]["id"], pull["id"]);
    assert_eq!(state["summary"]["unread"], 1);
    assert!(
        !db.watch(0, tracker.watch.id)
            .unwrap()
            .cursors
            .contains_key("issues")
    );
}

#[test]
fn empty_repository_can_be_polled_until_first_commit() {
    let db = Db::open(Path::new(":memory:")).unwrap();
    let service = Service::default();
    let job = job(&service);
    let mut tracker = Record::new(
        0,
        Spec {
            topics: vec![Topic::Commit],
            ..spec(Kind::Repo)
        },
    )
    .unwrap();
    db.insert_watch(&mut tracker).unwrap();
    let meta = || Reply::get("/repos/demo/project", repo("demo/project", 77));
    let url = "/repos/demo/project/commits?per_page=1";
    let empty = || Reply::get(url, Value::Null).status(409);
    let (api, server) = scripted(
        &job,
        vec![
            meta(),
            empty(),
            meta(),
            empty(),
            meta(),
            Reply::get(
                url,
                json!([{"sha":"a".repeat(40),"commit":{"message":"init","committer":{"date":"2026-12-01T12:00:00Z"}}}]),
            ),
            meta(),
            empty(),
        ],
    );
    for _ in 0..2 {
        save(&db, &api, &mut tracker);
        assert_eq!(db.watch_status(0).unwrap()["unread"], 0);
    }
    save(&db, &api, &mut tracker);
    assert_eq!(db.watch_status(0).unwrap()["unread"], 1);
    assert!(fetch::check(&api, &tracker, None).is_err());
    assert_eq!(db.activity_view(0).unwrap()["items"][0]["title"], "init");
    server.join().unwrap();
}
