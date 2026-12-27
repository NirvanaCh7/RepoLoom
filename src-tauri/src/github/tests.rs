use super::*;
use crate::{gitinfo::Probe, now_ms};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;
use tempfile::tempdir;

pub(super) fn job(service: &Service) -> Job<'_> {
    Job {
        automatic: false,
        service,
        cancel: Arc::default(),
        report: &|_| {},
    }
}
pub(super) fn account() -> Account {
    Account {
        id: 7,
        login: "tester".into(),
        source: "fixture".into(),
        checked_at: 10,
    }
}

pub(super) fn repo(name: &str, id: i64) -> Value {
    json!({"id":id,"full_name":name,"private":false,"visibility":"public","fork":false,
        "owner":{"id":7},"default_branch":"main","license":{"spdx_id":"MIT"}})
}

pub(super) struct Reply {
    method: &'static str,
    path: String,
    status: u16,
    headers: String,
    body: Vec<u8>,
    expected: Option<Value>,
    etag: Option<String>,
}
impl Reply {
    pub fn get(path: &str, data: Value) -> Self {
        Self {
            method: "GET",
            path: path.into(),
            status: 200,
            headers: String::new(),
            body: serde_json::to_vec(&data).unwrap(),
            expected: None,
            etag: None,
        }
    }
    pub fn status(mut self, status: u16) -> Self {
        self.status = status;
        if status == 304 || status == 204 {
            self.body = vec![]
        }
        self
    }
    pub fn write(mut self, method: &'static str, expected: Option<Value>) -> Self {
        self.method = method;
        self.expected = expected;
        self
    }
    pub fn bytes(mut self, bytes: Vec<u8>) -> Self {
        self.body = bytes;
        self
    }
    pub fn headers(mut self, headers: &str) -> Self {
        self.headers = format!("{headers}\r\n");
        self
    }
    pub fn conditional(mut self, tag: &str) -> Self {
        self.etag = Some(tag.to_string());
        self
    }
}

// Git subprocesses can take longer than an HTTP timeout on a busy Windows
// runner. Wait for the test to finish instead of timing the gap between calls.
// Dropping the sender also releases the listener if the test unwinds.
pub(super) struct ScriptedServer {
    finish: mpsc::Sender<()>,
    worker: thread::JoinHandle<Result<(), String>>,
}

impl ScriptedServer {
    pub(super) fn join(self) -> Result<(), String> {
        drop(self.finish);
        self.worker.join().expect("loopback fixture failed")
    }
}

// Listen only on loopback. Every request must match this exact sequence and
// the synthetic credential. No native user credentials or live writes in tests.
pub(super) fn scripted<'a>(job: &'a Job<'a>, items: Vec<Reply>) -> (Api<'a>, ScriptedServer) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    listener.set_nonblocking(true).unwrap();
    let api = Api::fixture(job, format!("http://{}", listener.local_addr().unwrap()));
    let (finish, done) = mpsc::channel();
    let worker = thread::spawn(move || {
        for response in items {
            let (mut stream, _) = loop {
                match listener.accept() {
                    Ok(conn) => break conn,
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        if !matches!(
                            done.recv_timeout(Duration::from_millis(2)),
                            Err(mpsc::RecvTimeoutError::Timeout)
                        ) {
                            return Err(format!("expected {} {}", response.method, response.path));
                        }
                    }
                    Err(e) => panic!("{e}"),
                }
            };
            stream.set_nonblocking(false).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            let mut req = BufReader::new(&stream);
            let mut first = String::new();
            req.read_line(&mut first).unwrap();
            assert_eq!(
                first.trim(),
                format!("{} {} HTTP/1.1", response.method, response.path)
            );
            let mut headers = std::collections::HashMap::new();
            loop {
                let mut line = String::new();
                req.read_line(&mut line).unwrap();
                if line.trim().is_empty() {
                    break;
                }
                let (name, value) = line.split_once(':').unwrap();
                headers.insert(name.to_ascii_lowercase(), value.trim().to_string());
            }
            assert_eq!(headers["authorization"], "Bearer example-test-only");
            assert_eq!(headers["x-github-api-version"], "2026-03-10");
            assert_eq!(headers.get("if-none-match"), response.etag.as_ref());
            let len = headers
                .get("content-length")
                .map_or(0, |v| v.parse::<usize>().unwrap());
            let mut bytes = vec![0u8; len];
            req.read_exact(&mut bytes).unwrap();
            if let Some(body) = response.expected {
                assert_eq!(serde_json::from_slice::<Value>(&bytes).unwrap(), body);
            } else {
                assert!(bytes.is_empty())
            }
            write!(
                stream,
                "HTTP/1.1 {} Test\r\nConnection: close\r\nContent-Length: {}\r\n{}\r\n",
                response.status,
                response.body.len(),
                response.headers
            )
            .unwrap();
            stream.write_all(&response.body).unwrap();
        }
        Ok(())
    });
    (api, ScriptedServer { finish, worker })
}

#[test]
fn closing_script_reports_the_first_missing_request() {
    let service = Service::default();
    let job = job(&service);
    let (_api, server) = scripted(&job, vec![Reply::get("/user", Value::Null)]);
    assert_eq!(server.join().unwrap_err(), "expected GET /user");
}

#[test]
fn canonicalize_only_github_repository_names() {
    for input in [
        "A/b",
        "git@github.com:A/b.git",
        "https://GitHub.com/A/b/",
        "ssh://git@github.com/A/b.git",
        "github.com/A/b",
    ] {
        assert_eq!(slug(input).unwrap(), "A/b");
    }
    for input in [
        "",
        "user",
        "../x",
        "file:///a/b",
        "a/b.git.git",
        "-a/b",
        "a/..",
        "a/b/c",
        "git@gitlab.com:a/b",
        "https://foo@github.com/a/b",
        "a/--upload-pack",
        "a/b#main",
        "a/b?token=secret",
        "a/b\nx",
        "a/%2F",
        "a/b\\c",
    ] {
        assert!(slug(input).is_err(), "{input:?}");
    }
    assert!(
        serde_json::from_value::<Request>(
            json!({"action":"pin","name":"a/b","note":"","tags":"","token":"x"})
        )
        .is_err()
    );
    assert!(
        serde_json::from_value::<Request>(json!({"action":"fetch","url":"https://example.org"}))
            .is_err()
    );
    assert!(api::archive_url("https://codeload.github.com/o/r/legacy.zip/abc?token=test").is_ok());
    for url in [
        "https://evil.test",
        "https://codeload.github.com.example.com/file",
        "http://codeload.github.com/o/r",
        "https://x@codeload.github.com/x",
        "https://codeload.github.com:9000/x",
    ] {
        assert!(api::archive_url(url).is_err())
    }
}

#[test]
fn offline_pins_persist_case_insensitively_without_login_or_remote_credentials() {
    let temp = tempdir().unwrap();
    let path = temp.path().join("v1.db");
    let conn = rusqlite::Connection::open(&path).unwrap();
    conn.execute_batch(include_str!("../schema/v0.sql"))
        .unwrap();
    conn.pragma_update(None, "user_version", 1).unwrap();
    drop(conn);
    let service = Service::default();
    let db = Db::open(&path).unwrap();
    db.upsert_many(
        &[(
            Probe {
                path: "/src/example".into(),
                name: "test".into(),
                kind: "worktree".into(),
                remote_host: Some("GitHub.com".into()),
                remote_owner: Some("Demo".into()),
                remote_name: Some("R".into()),
                remote_url: Some("https://never-forward-this@github.com/Demo/R.git".into()),
                ..Default::default()
            },
            None,
        )],
        1,
    )
    .unwrap();
    let result = service
        .execute(
            &db,
            None,
            Request::Pin {
                name: "git@github.com:Demo/R.git".into(),
                tags: "test".into(),
                note: "ok".into(),
            },
            &|_| panic!(),
        )
        .unwrap();
    assert_eq!(result, "Demo/R");
    db.github_pin("demo/r", "local only", "two").unwrap();
    db.github_connect(&account()).unwrap();
    db.github_write(7, "usage", &json!({"source":"cached"}))
        .unwrap();
    db.github_disconnect().unwrap();
    assert!(db.github_read::<Value>(7, "usage").unwrap().is_none());
    drop(db);
    let db = Db::open(&path).unwrap();
    let view = service
        .execute(&db, None, Request::Snapshot, &|_| panic!())
        .unwrap();
    assert_eq!(view["pins"].as_array().unwrap().len(), 1);
    assert_eq!(view["pins"][0]["note"], "local only");
    assert_eq!(view["links"][0]["name"], "Demo/R");
    assert_eq!(view["stars"], json!([]));
    assert!(view["account"].is_null());
    assert!(!view.to_string().contains("never-forward-this"));
    db.github_unpin("DEMO/R").unwrap();
    assert!(db.github_pins().unwrap().is_empty());
    db.github_pin("a/b", "", "").unwrap();
    db.reset_all().unwrap();
    assert!(db.github_pins().unwrap().is_empty());
}

#[test]
fn refresh_is_paginated_conditional_and_atomic_with_account_isolation() {
    let service = Service::default();
    let job = job(&service);
    let db = Db::open(Path::new(":memory:")).unwrap();
    let account = account();
    db.github_connect(&account).unwrap();
    let prefix = "/user/starred?sort=created&direction=desc&per_page=100&page=";
    let one = format!("{prefix}1");
    let two = format!("{prefix}2");
    let (api, server) = scripted(
        &job,
        vec![
            Reply::get(&one, json!([repo("demo/a", 1)]))
                .headers("ETag: \"first\"\r\nLink: <https://bad.test/page>; rel=\"next\""),
            Reply::get(&two, json!([repo("demo/b", 2)])).headers("ETag: \"second\""),
            Reply::get(&one, Value::Null)
                .status(304)
                .conditional("\"first\""),
            Reply::get(&two, json!([repo("demo/c", 3)]))
                .conditional("\"second\"")
                .headers("ETag: \"third\""),
            Reply::get(&one, json!([repo("demo/lost", 4)]))
                .conditional("\"first\"")
                .headers("Link: <x>; rel=\"next\""),
            Reply::get(&two, json!({"message":"example-test-only"}))
                .status(503)
                .conditional("\"third\""),
        ],
    );
    let refresh = || repositories::refresh(&api, &db, &account, Collection::Stars);
    refresh().unwrap();
    let view = snapshot(&job, &db).unwrap();
    assert_eq!(view["stars"][1]["name"], "demo/b");
    refresh().unwrap();
    let err = refresh().unwrap_err();
    assert!(err.contains("503") && !err.contains("example-test-only"));
    let view = snapshot(&job, &db).unwrap();
    assert_eq!(view["stars"][0]["name"], "demo/a");
    assert_eq!(view["stars"][1]["name"], "demo/c");
    assert!(!view.to_string().contains("example-test-only"));
    db.github_connect(&Account { id: 99, ..account }).unwrap();
    assert_eq!(snapshot(&job, &db).unwrap()["stars"], json!([]));
    server.join().unwrap();
}

#[test]
fn account_revalidates_with_github_and_tracks_authenticated_quota_separately() {
    let service = Service::default();
    let job = job(&service);
    let db = Db::open(Path::new(":memory:")).unwrap();
    let quota = "ETag: \"profile\"\r\nX-RateLimit-Limit: 5000\r\nX-RateLimit-Remaining: 4998\r\nX-RateLimit-Reset: 1950000000";
    let current = || Reply::get("/user", json!({"login":"tester","id":7})).headers(quota);
    let (api, server) = scripted(
        &job,
        vec![
            current(),
            Reply::get("/user", Value::Null)
                .status(304)
                .conditional("\"profile\"")
                .headers(quota),
            Reply::get("/user", Value::Null)
                .status(401)
                .conditional("\"profile\""),
            Reply::get("/user", json!({"login":"another","id":8}))
                .conditional("\"profile\"")
                .headers("ETag: \"new\""),
            current(),
        ],
    );
    db.github_connect(&api.account().unwrap()).unwrap();
    assert_eq!(api.account().unwrap().id, 7);
    let view = snapshot(&job, &db).unwrap();
    assert_eq!(view["rate"]["limit"], 5000);
    assert_eq!(view["rate"]["remaining"], 4998);
    assert_eq!(view["rate"]["resetAt"], 1950000000000_i64);
    assert!(view["rate"]["observedAt"].is_number());
    assert!(view["guestRate"]["remaining"].is_null());
    assert!(api.account().unwrap_err().contains("401"));
    assert_eq!(api.account().unwrap().id, 8);
    service
        .execute(&db, Some(7), Request::Disconnect, &|_| {})
        .unwrap();
    assert!(job.rate(true).remaining.is_none());
    assert_eq!(api.account().unwrap().id, 7);
    server.join().unwrap();
}

#[test]
fn limits_and_network_failures_do_not_leak_response_bodies() {
    let service = Service::default();
    let job = job(&service);
    let (api, worker) = scripted(
        &job,
        vec![
            Reply::get("/user", json!({"message":"example-test-only"}))
                .status(429)
                .headers("Retry-After: 120\r\nX-RateLimit-Remaining: 0"),
        ],
    );
    let err = api.account().unwrap_err();
    assert!(err.contains("429") && !err.contains("example-test-only"));
    worker.join().unwrap();
    assert!(job.rate(true).retry_at.unwrap() > now_ms() + 90_000);
    assert!(api.account().unwrap_err().contains("秒后重试"));
    job.set_rate(true, Rate::default());
    assert!(api.account().unwrap_err().contains("连接"));
    assert!(job.rate(false).retry_at.is_none());
}

#[test]
fn star_on_and_off_never_changes_private_bookmark_or_another_repo() {
    let service = Service::default();
    let job = job(&service);
    let db = Db::open(Path::new(":memory:")).unwrap();
    db.github_connect(&account()).unwrap();
    db.github_pin("demo/example", "private", "pin").unwrap();
    let lookup = || Reply::get("/repos/demo/example", repo("demo/example", 17));
    let change = |method| {
        Reply::get("/user/starred/demo/example", Value::Null)
            .status(204)
            .write(method, None)
    };
    let (api, worker) = scripted(
        &job,
        vec![
            lookup(),
            lookup(),
            change("PUT"),
            lookup(),
            change("DELETE"),
        ],
    );
    assert!(repositories::star(&api, &db, &account(), "demo/example", Some(999), true).is_err());
    for include in [true, false] {
        repositories::star(&api, &db, &account(), "demo/example", Some(17), include).unwrap();
        let state = snapshot(&job, &db).unwrap();
        assert_eq!(state["pins"][0]["note"], "private");
        assert_eq!(
            state["stars"].as_array().unwrap().len(),
            usize::from(include)
        );
        assert!(state["starsSynced"].is_null());
    }
    worker.join().unwrap();
}
#[test]
fn native_fork_sync_checks_identity_and_branch_and_never_forces_conflict() {
    let service = Service::default();
    let job = job(&service);
    let db = Db::open(Path::new(":memory:")).unwrap();
    let mut fork = repo("tester/fork", 20);
    fork["fork"] = json!(true);
    fork["default_branch"] = json!("release/one");
    fork["parent"] = json!({"full_name":"up/repo","default_branch":"main"});
    let lookup = || Reply::get("/repos/tester/fork", fork.clone());
    let action = |code| {
        Reply::get(
            "/repos/tester/fork/merge-upstream",
            json!({"merge_type":"fast-forward"}),
        )
        .status(code)
        .write("POST", Some(json!({"branch":"release/one"})))
    };
    let (api, worker) = scripted(
        &job,
        vec![
            lookup(),
            lookup(),
            lookup(),
            Reply::get(
                "/repos/up/repo/compare/main...tester:release%2Fone?per_page=1",
                json!({"ahead_by":2,"behind_by":4}),
            ),
            lookup(),
            action(409),
            lookup(),
            action(200),
        ],
    );
    let sync =
        |id, branch| repositories::sync_fork(&api, &db, &account(), "tester/fork", id, branch);
    assert!(sync(25, "main").unwrap_err().contains("归属"));
    assert!(sync(20, "main").unwrap_err().contains("默认分支"));
    let info = repositories::compare(&api, &account(), "tester/fork", 20).unwrap();
    assert_eq!(info["ahead"], 2);
    assert_eq!(info["behind"], 4);
    assert!(sync(20, "release/one").unwrap_err().contains("冲突"));
    assert!(sync(20, "release/one").unwrap().contains("快进"));
    worker.join().unwrap();
}

#[test]
fn reports_preserve_units_dates_repo_and_distinguish_unknown_from_zero() {
    let service = Service::default();
    let job = job(&service);
    let input = "\u{feff}date,product,sku,quantity,unit_type,gross_amount,discount_amount,net_amount,repository\n\
    2026-11-12,Actions,\"runner, Mac\",8,minutes,2,2,0,example/repo\n\
    2026-11-12,Git LFS,storage,3.5,GiB-hours,0.4,0.3,0.1,example/two\n\
    2026-11-13,Git LFS,storage,0.5,GiB-hours,0.4,0.3,,example/three\n\
    2026-11-13,Git LFS,storage,8,GiB,2,1,1,example/two\n\
    2026-12-20,Copilot,credit,5,credits,10,0,10,example/other";
    let report = as_json(usage::import(&job, input).unwrap()).unwrap();
    assert_eq!(report["rows"].as_array().unwrap().len(), 3);
    assert_eq!(report["rows"][0]["net"], 0.0);
    assert_eq!(report["rows"][0]["sku"], "runner, Mac");
    assert_eq!(report["period"], "2026-11-12 – 2026-11-13");
    assert_eq!(report["details"][0]["repository"], "example/repo");
    assert_eq!(report["rows"][2]["quantity"], 4.0);
    assert!(report["rows"][2]["net"].is_null());
    assert!(!report.to_string().contains("Copilot"));
    for invalid in [
        "garbage",
        "{\"data\":[]}",
        "product,quantity\nGit LFS,NaN",
        "sku,net_amount\nactions_linux,unusable",
    ] {
        assert!(usage::import(&job, invalid).is_err());
    }
}

#[test]
fn report_preserves_org_for_short_names_without_double_prefixing_full_names() {
    let service = Service::default();
    let job = job(&service);
    let input = "product,quantity,repository,organization\nActions,1,main,alpha\nActions,1,beta/main,beta\nActions,1,,alpha";
    let report = as_json(usage::import(&job, input).unwrap()).unwrap();
    assert_eq!(report["details"][0]["repository"], "alpha/main");
    assert_eq!(report["details"][1]["repository"], "beta/main");
    assert_eq!(report["details"].as_array().unwrap().len(), 2);
    assert_eq!(report["rows"][0]["quantity"], 3.0);
}

#[test]
fn billing_prefers_official_details_then_summary_with_real_scope_diagnostics() {
    let service = Service::default();
    let job = job(&service);
    let user = "/users/tester/settings/billing/usage";
    let org = "/organizations/demo/settings/billing/usage";
    let month = "?year=2026&month=12";
    let error = |endpoint| {
        Reply::get(endpoint, json!({"message":"secret"}))
            .status(404)
            .headers("X-Accepted-OAuth-Scopes: user\r\nX-OAuth-Scopes: repo, workflow")
    };
    let (api, worker) = scripted(
        &job,
        vec![
            Reply::get(
                &format!("{user}{month}"),
                json!({"usageItems":[{"product":"Actions","sku":"actions_linux","repositoryName":"tester/abc","date":"2026-12-08","quantity":42,"unitType":"minutes","netAmount":0}]}),
            ),
            Reply::get(&format!("{org}{month}"), json!({})).status(403),
            Reply::get(
                &format!("{org}/summary{month}"),
                json!({"usageItems":[{"product":"GitLFS","sku":"git_lfs_bandwidth","grossQuantity":5,"unitType":"GiB","netAmount":1.23}]}),
            ),
            error(&format!("{user}{month}")),
            error(&format!("{user}/summary{month}")),
        ],
    );
    let query = |org| usage::query(&api, &account(), org, 2026, 12);
    assert!(query("../../").is_err());
    let details = as_json(query("").unwrap()).unwrap();
    assert_eq!(details["scope"], "tester");
    assert_eq!(details["details"][0]["repository"], "tester/abc");
    assert_eq!(details["rows"][0]["net"], 0.0);
    let summary = as_json(query("demo").unwrap()).unwrap();
    assert_eq!(summary["source"], "API 汇总");
    assert_eq!(summary["rows"][0]["quantity"], 5.0);
    let message = query("").unwrap_err();
    assert!(message.contains("OAuth user") && !message.contains("secret"));
    worker.join().unwrap();
}

#[test]
fn runner_times_include_attempts_and_storage_omissions_stay_unknown() {
    let service = Service::default();
    let job = job(&service);
    let path = "/repos/tester/demo/actions";
    let replies = vec![
        Reply::get("/repos/tester/demo", repo("tester/demo", 1)),
        Reply::get(
            &format!("{path}/runs?created=2024-02-01..2024-02-29&per_page=10&page=1"),
            json!({"total_count":1,"workflow_runs":[{"id":30,"run_attempt":2,"name":"CI"}]}),
        ),
        Reply::get(
            &format!("{path}/runs/30/jobs?filter=all&per_page=100"),
            json!({"total_count":2,"jobs":[
                {"labels":["macos-latest"],"name":"mac","run_attempt":1,"started_at":"2024-02-29T10:00:12Z","completed_at":"2024-02-29T10:10:10Z","conclusion":"failure"},
                {"labels":["macos-latest"],"name":"mac","run_attempt":2,"conclusion":"skipped"}
            ]}),
        ),
        Reply::get(
            &format!("{path}/cache/usage"),
            json!({"active_caches_size_in_bytes":0}),
        ),
        Reply::get(
            &format!("{path}/artifacts?per_page=100"),
            json!({"total_count":103,"artifacts":[]}),
        ),
    ];
    let (api, worker) = scripted(&job, replies);
    let result = actions::runs(&api, "tester/demo", 2024, 2, 1).unwrap();
    assert_eq!(result["public"], true);
    assert_eq!(result["runs"][0]["jobs"][0]["seconds"], 598);
    assert!(result["runs"][0]["jobs"][1]["seconds"].is_null());
    assert_eq!(result["cacheBytes"], 0);
    assert!(result["artifactsBytes"].is_null());
    worker.join().unwrap();
}

#[test]
fn local_lfs_estimates_do_not_double_count_shared_worktrees() {
    use std::fs;
    let service = Service::default();
    let db = Db::open(Path::new(":memory:")).unwrap();
    let dir = tempdir().unwrap();
    let paths = [
        dir.path().join("a"),
        dir.path().join("b"),
        dir.path().join("missing"),
    ];
    let objects = paths[0].join(".git/lfs/objects/fa/12");
    fs::create_dir_all(&objects).unwrap();
    fs::write(objects.join("fa12".repeat(16)), b"some content").unwrap();
    fs::write(objects.join("temporary"), b"not included").unwrap();
    fs::create_dir_all(paths[1].join(".git")).unwrap();
    fs::write(paths[1].join(".git/commondir"), "../../a/.git\n").unwrap();
    let probes = paths
        .iter()
        .map(|path| {
            (
                Probe {
                    path: path.to_string_lossy().into(),
                    ..Default::default()
                },
                None,
            )
        })
        .collect::<Vec<_>>();
    db.upsert_many(&probes, 1).unwrap();
    let result = service
        .execute(&db, None, Request::LocalLfs, &|_| {})
        .unwrap();
    assert_eq!(result["checked"], 1);
    assert_eq!(result["unreadable"], 1);
    assert_eq!(result["bytes"], 12);
    assert_eq!(result["objects"], 1);
    assert!(result.get("net").is_none());
}

#[test]
fn job_lock_cancels_in_flight_and_releases_on_drop() {
    let service = Service::default();
    let mut job = job(&service);
    job.cancel = service.begin().unwrap();
    assert!(service.begin().is_err());
    assert!(service.cancel().unwrap());
    assert!(job.check().is_err());
    drop(job);
    assert!(!service.cancel().unwrap());
    assert!(service.begin().is_ok());
}
fn zip_bytes(sha: &str, files: &[(&str, &[u8])]) -> Vec<u8> {
    use zip::{ZipWriter, write::SimpleFileOptions};
    let mut writer = ZipWriter::new(std::io::Cursor::new(Vec::new()));
    writer.set_comment(sha).unwrap();
    for (name, data) in files {
        writer
            .start_file(
                format!("repo-{}/{name}", &sha[..7]),
                SimpleFileOptions::default(),
            )
            .unwrap();
        writer.write_all(data).unwrap();
    }
    writer.finish().unwrap().into_inner()
}

#[test]
fn zip_review_compares_real_contents_even_after_force_push_and_keeps_the_good_copy() {
    use std::fs;
    let db = Db::open(Path::new(":memory:")).unwrap();
    let dir = tempdir().unwrap();
    let service = Service::default();
    let job = job(&service);
    let old = "a".repeat(40);
    let new = "b".repeat(40);
    let initial = zip_bytes(
        &old,
        &[
            ("delete.rs", b"source\n"),
            ("same", b"ok"),
            ("src/main.rs", b"safe\n"),
        ],
    );
    let next = zip_bytes(
        &new,
        &[
            ("src/main.rs", b"replacement\n"),
            ("same", b"ok"),
            ("z.bin", b"\0\0\xff"),
        ],
    );
    let lookup = || Reply::get("/repos/demo/code", repo("demo/code", 9));
    let sha = |v: &str| {
        Reply::get("/repos/demo/code/commits/main", Value::Null).bytes(v.as_bytes().to_vec())
    };
    let archive = |value: &str, bytes: &Vec<u8>| {
        Reply::get(&format!("/repos/demo/code/zipball/{value}"), Value::Null).bytes(bytes.clone())
    };
    let (api, worker) = scripted(
        &job,
        vec![
            lookup(),
            sha(&old),
            archive(&old, &initial),
            lookup(),
            sha(&old),
            lookup(),
            sha(&new),
            Reply::get(
                &format!("/repos/demo/code/compare/{old}...{new}?per_page=1"),
                json!({}),
            )
            .status(404),
            lookup(),
            archive(&new, &next),
            lookup(),
            archive(&new, &next),
            lookup(),
        ],
    );
    let base = dir.path().to_str().unwrap();
    archive::download(&api, &db, "demo/code", base).unwrap();
    let saved = db.github_archives().unwrap().remove(0);
    assert_eq!(fs::read(&saved.path).unwrap(), initial);
    let unchanged = archive::check(&api, &db, saved.clone()).unwrap();
    assert_eq!(unchanged["status"], "identical");
    let update = archive::check(&api, &db, saved.clone()).unwrap();
    assert_eq!(update["status"], "unavailable");
    assert!(archive::stage(&api, &db, &saved.path, &old).is_err());
    for accept in [false, true] {
        let review = archive::stage(&api, &db, &saved.path, &new).unwrap();
        let ticket = review["ticket"].as_u64().unwrap();
        let changes = review["changes"].as_array().unwrap();
        assert_eq!(changes.len(), 3);
        assert_eq!(changes[0]["kind"], "removed");
        assert_eq!(changes[1]["kind"], "modified");
        assert_eq!(changes[1]["path"], "src/main.rs");
        assert_eq!(changes[2]["kind"], "added");
        assert_eq!(changes[2]["after"]["binary"], true);
        let patch = archive::patch(&job, ticket, 1).unwrap();
        assert!(
            patch["patch"]
                .as_str()
                .unwrap()
                .contains("-safe\n+replacement")
        );
        assert!(archive::patch(&job, ticket, 2).unwrap()["warning"].is_string());
        assert!(archive::finish(&job, &db, ticket + 1, true).is_err());
        if !accept {
            let mut edited = initial.clone();
            edited[0] = 0;
            fs::write(&saved.path, &edited).unwrap();
            assert!(archive::finish(&job, &db, ticket, true).is_err());
            assert_eq!(fs::read(&saved.path).unwrap(), edited);
            fs::write(&saved.path, &initial).unwrap();
        }
        archive::finish(&job, &db, ticket, accept).unwrap();
        assert_eq!(fs::read_dir(base).unwrap().count(), 1 + usize::from(accept));
        assert_eq!(fs::read(&saved.path).unwrap(), initial);
        assert!(archive::patch(&job, ticket, 1).is_err());
    }
    let entries = db.github_archives().unwrap();
    assert_eq!(entries.len(), 2);
    assert_eq!(fs::read(&entries[0].path).unwrap(), next);
    assert!(
        archive::download(&api, &db, "demo/code", base)
            .unwrap_err()
            .contains("对比")
    );
    worker.join().unwrap();
}

#[test]
fn zip_rejects_traversal_truncation_ambiguous_names_and_invalid_comment() {
    let service = Service::default();
    let job = job(&service);
    let db = Db::open(Path::new(":memory:")).unwrap();
    let dir = tempdir().unwrap();
    let sha = "0".repeat(40);
    let mut broken = zip_bytes(&sha, &[("hello", b"test")]);
    broken.truncate(broken.len() - 2);
    for bytes in [
        broken,
        zip_bytes(&sha, &[("../other", b"payload")]),
        zip_bytes(&sha, &[("file\u{202e}exe", b"payload")]),
        zip_bytes(&"a".repeat(40), &[("mismatch", b"x")]),
    ] {
        let (api, worker) = scripted(
            &job,
            vec![
                Reply::get("/repos/demo/src", repo("demo/src", 77)),
                Reply::get("/repos/demo/src/commits/main", Value::Null)
                    .bytes(sha.as_bytes().to_vec()),
                Reply::get(&format!("/repos/demo/src/zipball/{sha}"), Value::Null).bytes(bytes),
            ],
        );
        assert!(archive::download(&api, &db, "demo/src", dir.path().to_str().unwrap()).is_err());
        assert!(db.github_archives().unwrap().is_empty());
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
        worker.join().unwrap();
    }
}
