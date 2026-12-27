//! A small, local-first git daemon managed by RepoLoom.
//!
//! Read-only by default; write access is opt-in because `git://` has no auth.

use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::time::Duration;

#[cfg(unix)]
use std::os::unix::process::CommandExt;

use crate::backup;
use crate::gitinfo::git_path;
use crate::models::{BackupSource, GitServerStatus};
use crate::tools;

pub struct ServerRuntime {
    child: Child,
    pub status: GitServerStatus,
}

impl ServerRuntime {
    pub fn has_exited(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(Some(_)))
    }

    /// Signal the whole process group. `git daemon` forks `git-daemon`; killing
    /// only the parent leaves the listener orphaned and still bound to the port.
    #[cfg(unix)]
    fn signal_group(&mut self, signal: i32) {
        unsafe {
            libc::kill(-(self.child.id() as i32), signal);
        }
    }

    #[cfg(unix)]
    fn group_alive(&self) -> bool {
        unsafe { libc::kill(-(self.child.id() as i32), 0) == 0 }
    }

    fn stop_group(&mut self) {
        #[cfg(unix)]
        {
            self.signal_group(libc::SIGTERM);
            for _ in 0..20 {
                let child_gone = matches!(self.child.try_wait(), Ok(Some(_)));
                if child_gone && !self.group_alive() {
                    return;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            self.signal_group(libc::SIGKILL);
        }
        #[cfg(windows)]
        {
            let pid = self.child.id().to_string();
            let taskkill = std::env::var_os("SystemRoot")
                .map(std::path::PathBuf::from)
                .map(|root| root.join("System32").join("taskkill.exe"))
                .unwrap_or_else(|| std::path::PathBuf::from("taskkill.exe"));
            // /T kills git-daemon and any git-upload-pack descendants.
            let _ = tools::command(taskkill)
                .args(["/T", "/F", "/PID", pid.as_str()])
                .status();
            let _ = self.child.wait();
        }
        #[cfg(all(not(unix), not(windows)))]
        {
            let _ = self.child.kill();
        }
    }
}

impl Drop for ServerRuntime {
    fn drop(&mut self) {
        if self.status.running {
            self.stop_group();
            let _ = self.child.wait();
        }
    }
}

fn urls_for(source: &Path, paths: &[PathBuf], host: &str, port: u16) -> Vec<String> {
    paths
        .iter()
        .filter_map(|path| {
            let rel = path.strip_prefix(source).ok()?;
            let rel = rel.to_string_lossy().replace('\\', "/");
            Some(format!("git://{host}:{port}/{rel}"))
        })
        .collect()
}

pub fn start(
    source: &BackupSource,
    display_name: &str,
    bind: &str,
    port: u16,
    allow_write: bool,
) -> Result<ServerRuntime, String> {
    let source_path = Path::new(&source.path);
    if !source_path.is_dir() {
        return Err("备份目录不存在".into());
    }
    if port == 0 {
        return Err("端口无效".into());
    }
    let bind = if bind.trim().is_empty() {
        "127.0.0.1"
    } else {
        bind.trim()
    };
    match bind {
        "127.0.0.1" | "0.0.0.0" | "::" => {}
        other => {
            return Err(format!(
                "监听地址仅支持 127.0.0.1、0.0.0.0、::，收到 {other}"
            ));
        }
    }

    let git = tools::git_bin().ok_or_else(|| "未找到可用的 git".to_string())?;
    // The list presented to the user is also the daemon's exact allowlist.
    // A worktree or its .git directory must not be served from a mixed source.
    let exports: Vec<_> = backup::find_source_repos(source_path, 3)
        .into_iter()
        .filter_map(|(_, path, bare)| bare.then_some(path))
        .collect();
    if exports.is_empty() {
        return Err("此备份位置没有可共享的 bare 仓库，带工作区的仓库仅用于本地备份".into());
    }
    let base = if exports[0] == source_path {
        source_path
            .parent()
            .ok_or_else(|| "备份位置路径无效".to_string())?
    } else {
        source_path
    };
    let mut cmd = tools::command(git);
    cmd.arg("daemon")
        .arg("--reuseaddr")
        .arg("--export-all")
        .arg("--strict-paths")
        .arg("--informative-errors")
        .arg(format!("--base-path={}", git_path(base)))
        .arg(format!("--listen={bind}"))
        .arg(format!("--port={port}"));
    if allow_write {
        cmd.arg("--enable=receive-pack");
    }
    for path in &exports {
        cmd.arg(git_path(path).as_ref());
    }
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(unix)]
    cmd.process_group(0);
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("启动 git daemon 失败: {e}"))?;

    std::thread::sleep(Duration::from_millis(300));
    if let Ok(Some(status)) = child.try_wait() {
        #[cfg(unix)]
        unsafe {
            libc::kill(-(child.id() as i32), libc::SIGKILL);
        }
        return Err(format!(
            "git daemon 已退出（端口 {port} 可能被占用）: {status}"
        ));
    }

    let host = if bind == "0.0.0.0" || bind == "::" {
        "127.0.0.1"
    } else {
        bind
    };
    let urls = urls_for(base, &exports, host, port);
    let status = GitServerStatus {
        running: true,
        name: display_name.trim().to_string(),
        source_id: Some(source.id),
        source_name: Some(source.name.clone()),
        bind: Some(bind.to_string()),
        port: Some(port),
        allow_write,
        pid: Some(child.id()),
        urls,
    };
    Ok(ServerRuntime { child, status })
}

pub fn stop(mut runtime: ServerRuntime) -> GitServerStatus {
    runtime.stop_group();
    let _ = runtime.child.wait();
    runtime.status.running = false;
    runtime.status.pid = None;
    runtime.status.clone()
}
