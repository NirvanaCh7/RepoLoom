//! All network operations run in a fresh clone or a disposable bare repository.
//! We never add a remote to the user's working tree or push its current HEAD.
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use tempfile::TempDir;

use super::{
    Job,
    api::{Api, valid_oid},
    models::{CloneSnapshot, Repository, SavedRef, slug},
    parent_dir, process,
};
use crate::{backup::git_path, db::Db, gitinfo, now_ms, tools};

const GIT_TIMEOUT: Duration = Duration::from_secs(3600);

// A fixed git-credential helper. No input is evaluated, and the secret is
// neither present in arguments nor written to a Git config/credential store.
const HELPER: &str = r#"!f() {
  test "$1" = get || exit 0
  host= protocol=
  while IFS='=' read -r key value; do
    case "$key" in host) host=$value;; protocol) protocol=$value;; esac
  done
  if test "$protocol" = https && test "$host" = github.com; then
    printf 'username=x-access-token\npassword=%s\n\n' "$REPOLOOM_GIT_TOKEN"
  fi
}; f"#;

fn git(cwd: &Path, secret: Option<&str>) -> Result<Command, String> {
    let bin = tools::git_bin().ok_or("未找到 Git，请先安装 Git")?;
    let mut cmd = Command::new(bin);
    cmd.current_dir(cwd);
    // Isolate inherited -c options, trace output, helpers, URL rewrites, hooks
    // and filters. User config remains intact for later use of a local clone.
    for (name, _) in std::env::vars_os() {
        let key = name.to_string_lossy().to_ascii_uppercase();
        if key.starts_with("GIT_")
            || key.starts_with("GH_")
            || matches!(
                key.as_str(),
                "GITHUB_TOKEN" | "REPOLOOM_GIT_TOKEN" | "REPOLOOM_BILLING_TOKEN" | "SSH_ASKPASS"
            )
        {
            cmd.env_remove(name);
        }
    }
    if let Some(path) = tools::tool_path() {
        cmd.env("PATH", path);
    }
    if let Some(parent) = cwd.parent() {
        cmd.env("GIT_CEILING_DIRECTORIES", parent);
    }
    cmd.env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_ATTR_NOSYSTEM", "1")
        .env(
            "GIT_CONFIG_GLOBAL",
            if cfg!(windows) { "NUL" } else { "/dev/null" },
        )
        .env("GIT_ALLOW_PROTOCOL", "https")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_LFS_SKIP_SMUDGE", "1")
        .env("GIT_NO_LAZY_FETCH", "1")
        .env("GIT_NO_REPLACE_OBJECTS", "1")
        .env("LC_ALL", "C")
        .args([
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "credential.helper=",
            "-c",
            "http.followRedirects=false",
            "-c",
            "http.lowSpeedLimit=16",
            "-c",
            "http.lowSpeedTime=100",
            "-c",
            "fetch.recurseSubmodules=false",
            "-c",
            "submodule.recurse=false",
            "-c",
            "gc.auto=0",
        ]);
    if let Some(secret) = secret {
        cmd.arg("-c")
            .arg(format!("credential.helper={HELPER}"))
            .env("REPOLOOM_GIT_TOKEN", secret);
    }
    Ok(cmd)
}

fn execute(cmd: Command, job: &Job<'_>, label: &str) -> Result<(), String> {
    process::run(cmd, job, None, GIT_TIMEOUT, label).map(|_| ())
}

fn url(name: &str) -> Result<String, String> {
    Ok(format!("https://github.com/{}.git", slug(name)?))
}

fn transport(cwd: &Path, api: &Api<'_>) -> Result<Command, String> {
    #[cfg(test)]
    if api.mock.is_some() {
        // A scripted API can only push to a disposable local endpoint.
        let root = api.git_root.as_deref().ok_or("no Git fixture configured")?;
        let mut cmd = git(cwd, None)?;
        cmd.env("GIT_ALLOW_PROTOCOL", "file").arg("-c").arg(format!(
            "url.{}/.insteadOf=https://github.com/",
            git_path(root)
        ));
        return Ok(cmd);
    }
    git(cwd, api.secret())
}

fn clone(api: &Api<'_>, repo: &Repository, dest: &Path, bare: bool) -> Result<(), String> {
    let parent = TempDir::new().map_err(|e| e.to_string())?;
    let mut cmd = transport(parent.path(), api)?;
    cmd.args([
        "clone",
        "--no-local",
        "--template=",
        "--no-recurse-submodules",
        "--origin",
        "origin",
    ]);
    if bare {
        cmd.arg("--bare");
    }
    cmd.arg("--")
        .arg(url(&repo.name)?)
        .arg(git_path(dest).as_ref());
    execute(
        cmd,
        api.job,
        "Git 克隆失败，请检查网络、磁盘空间、仓库权限和默认分支",
    )
}

fn refs(dir: &Path, job: &Job<'_>) -> Result<Vec<SavedRef>, String> {
    let mut cmd = git(dir, None)?;
    cmd.args([
        "for-each-ref",
        "--format=%(objectname) %(refname) %(symref)",
        "refs/remotes/origin/",
        "refs/tags/",
    ]);
    let output = process::run(cmd, job, None, GIT_TIMEOUT, "读取克隆引用失败")?;
    let mut refs = Vec::new();
    for line in std::str::from_utf8(&output)
        .map_err(|_| "不支持非 UTF-8 分支名")?
        .lines()
    {
        let mut parts = line.splitn(3, ' ');
        let oid = parts.next().unwrap_or_default();
        let raw = parts.next().unwrap_or_default();
        if !parts.next().unwrap_or_default().is_empty() {
            continue;
        }
        let name = if let Some(branch) = raw.strip_prefix("refs/remotes/origin/") {
            format!("refs/heads/{branch}")
        } else if raw.starts_with("refs/tags/") {
            raw.to_string()
        } else {
            continue;
        };
        if !valid_oid(oid) {
            return Err("克隆记录中有无效的 Git 对象 ID".into());
        }
        refs.push(SavedRef {
            name,
            oid: oid.into(),
        });
    }
    Ok(refs)
}

pub(super) fn local_clone(
    api: &Api<'_>,
    db: &Db,
    input: &str,
    dir: &str,
    lfs: bool,
) -> Result<String, String> {
    let parent = parent_dir(dir)?;
    let repo = api.repo(input)?;
    let (_, name) = repo.name.split_once('/').ok_or("仓库名无效")?;
    let path = parent.join(name);
    if lfs {
        require_lfs()?;
    }
    fs::create_dir(&path).map_err(|e| format!("请选一个没有同名目录的位置，{e}"))?;
    api.job.progress("正在克隆全部分支和标签");
    if let Err(err) = clone(api, &repo, &path, false) {
        let _ = fs::remove_dir(&path); // only if Git left the new directory empty
        return Err(err);
    }
    let saved = refs(&path, api.job)
        .map_err(|e| format!("仓库已克隆到 {}，未能保存引用记录。{e}", path.display()))?;
    let branch = gitinfo::read_head(&path.join(".git"))
        .0
        .unwrap_or(repo.branch);
    let snapshot = CloneSnapshot {
        path: path.to_str().ok_or("克隆路径无效")?.into(),
        source: repo.name.clone(),
        source_id: repo.id,
        branch,
        license: repo.license,
        refs: saved,
        saved_at: now_ms(),
    };
    let lfs_result = if lfs {
        api.job.progress("正在下载当前工作区的 LFS 对象");
        lfs_command(api, &path, &repo.name, &["pull", "origin"])
    } else {
        Ok(())
    };
    api.job.progress("正在保存克隆记录并更新本地索引");
    let probe =
        gitinfo::probe(&path).ok_or_else(|| format!("已克隆至 {}，但索引失败", path.display()))?;
    db.github_save_clone(probe, &snapshot)
        .map_err(|e| format!("已克隆至 {}，保存记录失败。{e}", path.display()))?;
    lfs_result.map_err(|e| format!("Git 克隆已保存，{e}。可在本地仓库重试 git lfs pull"))?;
    Ok(snapshot.path)
}

pub(super) struct Stage {
    _temp: TempDir,
    dir: PathBuf,
}

impl Stage {
    fn new() -> Result<Self, String> {
        let tmp = TempDir::new().map_err(|e| e.to_string())?;
        Ok(Self {
            dir: tmp.path().join("stage.git"),
            _temp: tmp,
        })
    }

    pub fn from_snapshot(job: &Job<'_>, snapshot: &CloneSnapshot) -> Result<Self, String> {
        job.progress("正在本地准备克隆时的分支与标签");
        if snapshot.refs.is_empty() {
            return Err("这个克隆没有可推送的提交".into());
        }
        let objects = Path::new(&snapshot.path).join(".git/objects");
        if !objects.is_dir() {
            return Err("原始克隆已移动或缺失，未创建远端".into());
        }
        let path = git_path(&objects);
        if path.contains(['\n', '\r']) {
            return Err("本地路径含换行符".into());
        }
        let stage = Self::new()?;
        let mut init = git(stage._temp.path(), None)?;
        init.args(["init", "--bare", "--template="])
            .arg(format!("--initial-branch={}", snapshot.branch))
            .arg("stage.git");
        execute(init, job, "无法准备临时 Git 仓库")?;
        let info = stage.dir.join("objects/info");
        fs::create_dir_all(&info).map_err(|e| e.to_string())?;
        let alternates = info.join("alternates");
        fs::write(&alternates, format!("{path}\n")).map_err(|e| e.to_string())?;
        let mut input = String::new();
        for saved in &snapshot.refs {
            if !valid_oid(&saved.oid)
                || !["refs/heads/", "refs/tags/"]
                    .iter()
                    .any(|p| saved.name.starts_with(p))
                || saved
                    .name
                    .chars()
                    .any(|c| c.is_control() || c.is_whitespace())
            {
                return Err("克隆记录中的引用无效".into());
            }
            input.push_str(&format!("create {} {}\n", saved.name, saved.oid));
        }
        let mut update = git(&stage.dir, None)?;
        update.args(["update-ref", "--stdin"]);
        process::run(
            update,
            job,
            Some(input.into_bytes()),
            GIT_TIMEOUT,
            "克隆时的 Git 对象已缺失，请重新克隆",
        )?;
        // Copy only objects reachable from the immutable saved refs. After
        // this point no authenticated process can see the user's Git config.
        let mut repack = git(&stage.dir, None)?;
        repack.args(["repack", "-a"]);
        execute(repack, job, "准备源码失败，请检查克隆完整性和磁盘空间")?;
        fs::remove_file(&alternates).map_err(|e| e.to_string())?;
        let mut check = git(&stage.dir, None)?;
        check.args(["fsck", "--connectivity-only", "--no-dangling"]);
        execute(check, job, "源码对象不完整，已停止创建仓库")?;
        Ok(stage)
    }

    pub fn from_upstream(api: &Api<'_>, repo: &Repository) -> Result<Self, String> {
        api.job.progress("正在拉取上游到临时裸仓库");
        let stage = Self::new()?;
        clone(api, repo, &stage.dir, true)?;
        Ok(stage)
    }

    pub fn fetch_lfs(&self, api: &Api<'_>, source: &str) -> Result<(), String> {
        require_lfs()?;
        api.job.progress("正在下载全部分支和标签引用的 LFS 对象");
        lfs_command(api, &self.dir, source, &["fetch", "--all", "origin"])
    }
    pub fn push_lfs(&self, api: &Api<'_>, target: &str) -> Result<(), String> {
        api.job.progress("正在上传 LFS 对象到私有仓库");
        lfs_command(api, &self.dir, target, &["push", "--all", "origin"])
    }
    pub fn push(&self, api: &Api<'_>, target: &str) -> Result<(), String> {
        api.job.progress("正在原子推送分支和标签");
        self.push_refs(api.job, transport(&self.dir, api)?, &url(target)?)
    }
    fn push_refs(&self, job: &Job<'_>, mut cmd: Command, target: &str) -> Result<(), String> {
        cmd.args([
            "push",
            "--atomic",
            "--no-follow-tags",
            "--recurse-submodules=no",
            "--",
            target,
            "refs/heads/*:refs/heads/*",
            "refs/tags/*:refs/tags/*",
        ]);
        execute(
            cmd,
            job,
            "私有推送失败。请检查写入及 workflow 权限、分支保护、文件大小或非快进冲突。未强推或删除远端引用",
        )
    }
}

fn require_lfs() -> Result<(), String> {
    if tools::which("git-lfs").is_none() {
        return Err("未找到 git-lfs，请安装后重试或仅保存 Git 指针".into());
    }
    Ok(())
}

fn lfs_command(api: &Api<'_>, dir: &Path, repo: &str, args: &[&str]) -> Result<(), String> {
    let remote = url(repo)?;
    let endpoint = format!("{remote}/info/lfs");
    let mut cmd = git(dir, api.secret())?;
    cmd.env_remove("GIT_LFS_SKIP_SMUDGE");
    for key in [
        "lfs.url",
        "lfs.pushurl",
        "remote.origin.lfsurl",
        "remote.origin.lfspushurl",
    ] {
        cmd.arg("-c").arg(format!("{key}={endpoint}"));
    }
    cmd.arg("-c")
        .arg(format!("remote.origin.url={remote}"))
        .arg("-c")
        .arg(format!("remote.origin.pushurl={remote}"))
        .args([
            "-c",
            "lfs.basictransfersonly=true",
            "-c",
            "lfs.skipdownloaderrors=false",
            "lfs",
        ])
        .args(args);
    execute(cmd, api.job, "LFS 传输失败，请检查 Git LFS、访问权限和额度")
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::github::{
        Request, Service,
        models::Collection,
        remote,
        tests::{Reply, account, job, repo, scripted},
    };
    use serde_json::{Value, json};

    fn local(cwd: &Path, args: &[&str]) -> String {
        let result = git(cwd, None)
            .unwrap()
            .args([
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.invalid",
            ])
            .args(args)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{args:?} failed: {}",
            String::from_utf8_lossy(&result.stderr)
        );
        String::from_utf8(result.stdout).unwrap().trim().into()
    }

    #[test]
    fn ephemeral_helper_is_not_an_argument_and_only_authenticates_github_https() {
        let tmp = TempDir::new().unwrap();
        let service = Service::default();
        let job = job(&service);
        let call = |protocol: &str, host: &str| {
            let mut cmd = git(tmp.path(), Some("test-credential-value")).unwrap();
            cmd.args(["credential", "fill"]);
            assert!(
                cmd.get_args()
                    .all(|arg| !arg.to_string_lossy().contains("test-credential-value"))
            );
            let input = format!("protocol={protocol}\nhost={host}\n\n");
            process::run(
                cmd,
                &job,
                Some(input.into_bytes()),
                Duration::from_secs(8),
                "no credentials",
            )
        };
        let output = call("https", "github.com").unwrap();
        assert!(
            std::str::from_utf8(&output)
                .unwrap()
                .contains("password=test-credential-value")
        );
        assert!(call("http", "github.com").is_err());
        assert!(call("https", "github.com.example.invalid").is_err());
    }

    #[test]
    fn clone_publish_retry_and_sync_copy_only_original_refs_and_preserve_divergent_targets() {
        let tmp = TempDir::new().unwrap();
        let base = tmp.path().canonicalize().unwrap();
        let root = base.join("mock");
        let source = root.join("other/source.git");
        let target = root.join("tester/safe.git");
        let local_root = base.join("本地 clone");
        for dir in [&local_root, &source, &target] {
            fs::create_dir_all(dir).unwrap();
        }
        local(&source, &["init", "--initial-branch=main"]);
        local(&source, &["commit", "--allow-empty", "-m", "initial"]);
        local(&source, &["branch", "topic"]);
        local(&source, &["tag", "v1"]);
        local(&target, &["init", "--bare", "--initial-branch=main"]);
        let initial = local(&source, &["rev-parse", "HEAD"]);

        let db = Db::open(&base.join("index.db")).unwrap();
        let service = Service::default();
        let job = job(&service);
        db.github_connect(&account()).unwrap();
        let repo_url = "/repos/tester/safe";
        let actions = "/repos/tester/safe/actions/permissions";
        let private = json!({"id":28,"owner":{"id":7},"full_name":"tester/safe","default_branch":"main",
            "fork":false,"archived":false,"private":true,"visibility":"private"});
        let source_repo = || Reply::get("/repos/other/source", repo("other/source", 5));
        let target_repo = || Reply::get(repo_url, private.clone());
        let permissions = |enabled| Reply::get(actions, json!({"enabled":enabled}));
        let disable = || {
            Reply::get(actions, Value::Null)
                .write("PUT", Some(json!({"enabled":false})))
                .status(204)
        };
        let (mut api, server) = scripted(
            &job,
            vec![
                source_repo(),
                Reply::get("/user/repos", private.clone())
                    .write(
                        "POST",
                        Some(json!({
                            "name":"safe","private":true,"auto_init":false
                        })),
                    )
                    .status(201),
                target_repo(),
                disable(),
                target_repo(),
                permissions(true),
                target_repo(),
                disable(),
                target_repo(),
                permissions(false),
                source_repo(),
                target_repo(),
                permissions(false),
                source_repo(),
                target_repo(),
                permissions(false),
                source_repo(),
                Reply::get(repo_url, repo("tester/safe", 28)),
            ],
        );
        api.git_root = Some(root);
        let call = |request| remote(&api, &db, Some(&account()), request);
        let path = call(Request::Clone {
            name: "other/source".into(),
            dir: local_root.to_string_lossy().into(),
            lfs: false,
        })
        .unwrap();
        let local_dir = Path::new(path.as_str().unwrap());
        let cfg = fs::read_to_string(local_dir.join(".git/config")).unwrap();
        assert!(cfg.contains("https://github.com/other/source.git"));
        assert!(!cfg.contains("example-test-only") && !cfg.contains("credential.helper"));
        let snapshot = db.github_clone(path.as_str().unwrap()).unwrap();
        assert_eq!(snapshot.refs.len(), 3);
        assert_eq!(db.github_links().unwrap()[0].ref_count, Some(3));
        local(
            local_dir,
            &["commit", "--allow-empty", "-m", "must stay private on disk"],
        );
        local(local_dir, &["tag", "local-only"]);
        local(local_dir, &["branch", "mine"]);
        let local_sha = local(local_dir, &["rev-parse", "HEAD"]);
        let request = serde_json::from_value(json!({
            "action": "publish",
            "options": {
                "path": path, "source": "other/source", "savedAt": snapshot.saved_at,
                "target": "safe", "lfs": false
            }
        }))
        .unwrap();
        let error = call(request).unwrap_err();
        assert!(error.contains("Actions"), "{error}");
        assert!(local(&target, &["for-each-ref"]).is_empty());
        let copy = db.github_copies(7).unwrap().remove(0);
        assert!(copy.synced_at.is_none() && copy.last_error.is_some());
        assert!(db.github_save_copy(8, &copy).is_err());
        let sync = |disable| {
            call(Request::SyncCopy {
                id: copy.target_id,
                lfs: false,
                disable,
            })
        };
        sync(true).unwrap();
        assert_eq!(local(&target, &["rev-parse", "HEAD"]), initial);
        let refs = local(&target, &["for-each-ref", "--format=%(refname)"]);
        assert!(refs.contains("refs/heads/topic") && refs.contains("refs/tags/v1"));
        assert!(!refs.contains("mine") && !refs.contains("local-only") && !refs.contains("HEAD"));
        assert_eq!(local(local_dir, &["rev-parse", "HEAD"]), local_sha);
        assert_eq!(
            fs::read_to_string(local_dir.join(".git/config")).unwrap(),
            cfg
        );
        assert!(
            !git(&target, None)
                .unwrap()
                .args(["cat-file", "-e", &local_sha])
                .status()
                .unwrap()
                .success()
        );
        assert!(
            db.github_read::<Value>(7, Collection::Repos.key())
                .unwrap()
                .is_some()
        );
        assert!(db.github_copies(8).unwrap().is_empty());

        local(&source, &["commit", "--allow-empty", "-m", "fast forward"]);
        local(&source, &["branch", "-D", "topic"]);
        let updated = local(&source, &["rev-parse", "HEAD"]);
        sync(false).unwrap();
        assert_eq!(local(&target, &["rev-parse", "HEAD"]), updated);
        assert_eq!(local(&target, &["rev-parse", "topic"]), initial);
        local(&source, &["reset", "--hard", &initial]);
        local(&source, &["commit", "--allow-empty", "-m", "replacement"]);
        local(&source, &["tag", "v2"]);
        let result = sync(false).unwrap_err();
        assert!(result.contains("非快进"), "{result}");
        assert_eq!(local(&target, &["rev-parse", "HEAD"]), updated);
        assert_eq!(local(&target, &["tag", "-l"]), "v1");
        assert!(sync(false).unwrap_err().contains("独立私有仓库"));
        assert_eq!(local(&target, &["rev-parse", "HEAD"]), updated);
        assert_eq!(db.github_copies(7).unwrap().len(), 1);
        server.join().unwrap();
    }
}
