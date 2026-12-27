//! Local loopback checks for the mixed bare/worktree backup directory.
#![cfg(any(target_os = "macos", windows))]

mod common;

use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

use common::TestDir;
use repoloom_lib::{models::BackupSource, server};

fn source(path: &Path) -> BackupSource {
    BackupSource {
        id: 1,
        name: "local".to_string(),
        path: std::fs::canonicalize(path)
            .unwrap()
            .to_string_lossy()
            .into_owned(),
        created_at: 1,
        repo_count: 0,
    }
}

fn init(root: &Path, bare: bool) {
    let mut cmd = Command::new("git");
    cmd.arg("init").arg("-q");
    if bare {
        cmd.arg("--bare");
    }
    assert!(cmd.arg(root).status().unwrap().success());
}

fn reachable(url: &str) -> bool {
    Command::new("git")
        .args(["ls-remote", "--", url])
        .env("GIT_ALLOW_PROTOCOL", "git")
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .unwrap()
        .success()
}

fn local_port() -> u16 {
    TcpListener::bind(("127.0.0.1", 0))
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

#[test]
fn mixed_source_exports_only_bare_repositories_and_releases_the_port() {
    let dir = TestDir::new("service");
    let root = dir.0.join("备份 disk");
    init(&root.join("Demo"), false);
    let src = source(&root);
    assert!(server::start(&src, "test", "127.0.0.1", local_port(), false).is_err());
    init(&root.join("Demo.git"), true);
    let port = local_port();
    let runtime = server::start(&src, "local", "127.0.0.1", port, false).unwrap();
    let base = format!("git://127.0.0.1:{port}");
    let expected = format!("{base}/Demo.git");
    assert_eq!(runtime.status.urls, vec![expected.clone()]);
    assert!(!runtime.status.allow_write);
    assert!(reachable(&expected));
    assert!(!reachable(&format!("{base}/Demo")));
    assert!(!reachable(&format!("{base}/Demo/.git")));
    assert!(reachable(&expected));
    let stopped = server::stop(runtime);
    assert!(!stopped.running && stopped.pid.is_none());
    assert!(
        TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), Duration::from_millis(300))
            .is_err()
    );
}

#[test]
fn registered_bare_root_is_usable_and_a_port_conflict_is_reported() {
    let dir = TestDir::new("service-root");
    let bare = dir.0.join("Solo.git");
    init(&bare, true);
    let src = source(&bare);
    let busy = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = busy.local_addr().unwrap().port();
    assert!(server::start(&src, "test", "127.0.0.1", port, false).is_err());
    drop(busy);
    let runtime = server::start(&src, "test", "127.0.0.1", port, false).unwrap();
    let url = format!("git://127.0.0.1:{port}/Solo.git");
    assert_eq!(runtime.status.urls, vec![url.clone()]);
    assert!(reachable(&url));
    drop(runtime);
    assert!(
        TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), Duration::from_millis(300))
            .is_err()
    );
}
