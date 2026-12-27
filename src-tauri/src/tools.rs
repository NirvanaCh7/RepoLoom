pub(crate) mod backup_check;

use std::collections::HashSet;
use std::env;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;

use crate::db::Db;
use crate::models::{DoctorReport, ToolCheck};

/// Cache of the resolved git binary. `None` inside means "not resolved yet".
static GIT_BIN: Mutex<Option<Option<PathBuf>>> = Mutex::new(None);

fn is_executable(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        path.metadata()
            .map(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
            .unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        path.is_file()
    }
}

/// Home directory across platforms. Windows GUI apps often omit `HOME`.
pub fn home_dir() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        if let Some(profile) = env::var_os("USERPROFILE").map(PathBuf::from) {
            return Some(profile);
        }
        if let (Some(drive), Some(path)) = (env::var_os("HOMEDRIVE"), env::var_os("HOMEPATH")) {
            return Some(PathBuf::from(format!(
                "{}{}",
                drive.to_string_lossy(),
                path.to_string_lossy()
            )));
        }
    }
    env::var_os("HOME").map(PathBuf::from)
}

/// PATH plus the usual install locations, because a GUI app inherits a minimal PATH.
fn search_dirs() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some(path) = env::var_os("PATH") {
        dirs.extend(env::split_paths(&path));
    }
    for extra in [
        "/opt/homebrew/bin",
        "/usr/local/bin",
        "/usr/bin",
        "/bin",
        "/usr/sbin",
        "/sbin",
    ] {
        dirs.push(PathBuf::from(extra));
    }
    if let Some(home) = home_dir() {
        for sub in [".local/bin", ".cargo/bin", ".volta/bin", ".bun/bin"] {
            dirs.push(home.join(sub));
        }
    }
    #[cfg(target_os = "windows")]
    {
        // Git for Windows ships git-lfs under mingw64/bin; cmd/ is what PATH usually has.
        for var in ["ProgramFiles", "ProgramW6432", "ProgramFiles(x86)"] {
            if let Some(base) = env::var_os(var) {
                let base = PathBuf::from(base).join("Git");
                dirs.push(base.join("cmd"));
                dirs.push(base.join("mingw64").join("bin"));
            }
        }
        if let Some(local) = env::var_os("LOCALAPPDATA") {
            dirs.push(
                PathBuf::from(local)
                    .join("Programs")
                    .join("Git")
                    .join("cmd"),
            );
        }
    }
    let mut seen = HashSet::new();
    dirs.retain(|dir| dir.is_dir() && seen.insert(dir.clone()));
    dirs
}

fn candidate_names(name: &str) -> Vec<String> {
    #[cfg(target_os = "windows")]
    {
        vec![format!("{name}.exe"), name.to_string()]
    }
    #[cfg(not(target_os = "windows"))]
    {
        vec![name.to_string()]
    }
}

pub fn which(name: &str) -> Option<PathBuf> {
    let names = candidate_names(name);
    search_dirs().into_iter().find_map(|dir| {
        names
            .iter()
            .map(|name| dir.join(name))
            .find(|candidate| is_executable(candidate))
    })
}

pub(crate) fn tool_path() -> Option<std::ffi::OsString> {
    let dirs = search_dirs();
    env::join_paths(dirs).ok()
}

/// Local Git, hooks, editors and diagnostics do not need the workspace's
/// tokens. An authenticated transfer adds its own scoped helper explicitly.
pub(crate) fn command(program: impl AsRef<std::ffi::OsStr>) -> Command {
    let mut cmd = Command::new(program);
    for name in [
        "GH_TOKEN",
        "GITHUB_TOKEN",
        "REPOLOOM_BILLING_TOKEN",
        "REPOLOOM_GIT_TOKEN",
    ] {
        cmd.env_remove(name);
    }
    cmd
}

fn run(bin: &Path, args: &[&str]) -> Option<(bool, String, String)> {
    let mut command = command(bin);
    command
        .args(args)
        .env("LC_ALL", "C")
        .env("GIT_TERMINAL_PROMPT", "0");
    // GUI apps inherit a minimal PATH; hand the augmented one to subprocesses so
    // git can find helpers such as git-lfs installed outside /usr/bin.
    if let Some(path) = tool_path() {
        command.env("PATH", path);
    }
    let output = command.output().ok()?;
    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    Some((output.status.success(), stdout, stderr))
}

fn resolve_git() -> Option<PathBuf> {
    let candidate = which("git")?;
    match run(&candidate, &["--version"]) {
        Some((true, stdout, _)) if stdout.starts_with("git version") => Some(candidate),
        _ => None,
    }
}

pub fn git_bin() -> Option<PathBuf> {
    let mut cache = GIT_BIN.lock().unwrap();
    if cache.is_none() {
        *cache = Some(resolve_git());
    }
    cache.clone().flatten()
}

pub fn refresh_git() {
    *GIT_BIN.lock().unwrap() = None;
}

fn check(
    id: &str,
    label: &str,
    required: bool,
    status: &str,
    version: Option<String>,
    path: Option<&Path>,
    detail: Option<String>,
) -> ToolCheck {
    ToolCheck {
        id: id.to_string(),
        label: label.to_string(),
        status: status.to_string(),
        required,
        version,
        path: path.map(|p| p.to_string_lossy().into_owned()),
        detail,
    }
}

fn git_check() -> ToolCheck {
    let candidate = which("git");
    let Some(bin) = candidate.clone() else {
        return check(
            "git",
            "Git",
            true,
            "missing",
            None,
            None,
            Some("未找到 git，无法读取仓库状态。请安装 Xcode 命令行工具或 Homebrew git。".into()),
        );
    };

    match run(&bin, &["--version"]) {
        Some((true, stdout, _)) if stdout.starts_with("git version") => {
            let version = stdout
                .trim_start_matches("git version ")
                .split_whitespace()
                .next()
                .unwrap_or("")
                .to_string();
            check(
                "git",
                "Git",
                true,
                "ok",
                Some(version),
                Some(&bin),
                Some("扫描、状态与历史读取的正常来源".into()),
            )
        }
        Some((_, _, stderr)) => {
            let detail = if stderr.contains("xcode-select")
                || stderr.contains("command line developer tools")
            {
                "git 是 Xcode 占位程序，需要安装命令行工具：xcode-select --install".to_string()
            } else if stderr.is_empty() {
                "git 无法正常运行".to_string()
            } else {
                format!("git 无法运行：{stderr}")
            };
            check(
                "git",
                "Git",
                true,
                "missing",
                None,
                Some(&bin),
                Some(detail),
            )
        }
        None => check(
            "git",
            "Git",
            true,
            "missing",
            None,
            Some(&bin),
            Some("git 无法执行".into()),
        ),
    }
}

fn git_identity_check(git: Option<&Path>) -> ToolCheck {
    let Some(bin) = git else {
        return check(
            "git-identity",
            "Git 提交身份",
            false,
            "warn",
            None,
            None,
            Some("依赖 git，暂无法检查".into()),
        );
    };
    let name = run(bin, &["config", "--global", "user.name"])
        .filter(|outcome| outcome.0)
        .map(|outcome| outcome.1)
        .unwrap_or_default();
    let email = run(bin, &["config", "--global", "user.email"])
        .filter(|outcome| outcome.0)
        .map(|outcome| outcome.1)
        .unwrap_or_default();

    if name.is_empty() || email.is_empty() {
        check(
            "git-identity",
            "Git 提交身份",
            false,
            "warn",
            None,
            None,
            Some("未配置 global user.name / user.email，新建提交可能失败".into()),
        )
    } else {
        check(
            "git-identity",
            "Git 提交身份",
            false,
            "ok",
            None,
            None,
            Some(format!("{name} <{email}>")),
        )
    }
}

fn gh_check() -> ToolCheck {
    let bin = which("gh");
    let version = bin
        .as_ref()
        .and_then(|b| run(b, &["--version"]))
        .and_then(|(ok, out, _)| {
            ok.then(|| {
                out.split_whitespace()
                    .nth(2)
                    .unwrap_or_default()
                    .trim_start_matches('v')
                    .to_owned()
            })
        });
    // Startup diagnostics stay offline. Never capture or forward gh's raw token.
    let env_key = ["GH_TOKEN", "GITHUB_TOKEN"]
        .into_iter()
        .find(|k| std::env::var(k).is_ok_and(|v| !v.trim().is_empty()));
    let available = env_key.is_some()
        || bin.as_ref().is_some_and(|b| {
            command(b)
                .args(["auth", "token", "--hostname", "github.com"])
                .env("GH_PROMPT_DISABLED", "1")
                .env("GH_NO_UPDATE_NOTIFIER", "1")
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status()
                .is_ok_and(|s| s.success())
        });
    let detail = if available {
        format!(
            "检测到 {} 凭据，在 GitHub 工作台连接后验证。账单与写入权限取决于账号授权",
            env_key.unwrap_or("gh")
        )
    } else if bin.is_some() {
        "请运行 gh auth login -h github.com。隐秘 Star、公开源码下载和用量报告导入可直接使用"
            .to_string()
    } else {
        "未安装 gh。可设置 GH_TOKEN 连接 GitHub，或直接使用隐秘 Star、公开源码下载和用量报告导入"
            .to_string()
    };
    check(
        "gh",
        "GitHub CLI (gh)",
        false,
        if available { "ok" } else { "warn" },
        version,
        bin.as_deref(),
        Some(detail),
    )
}

fn lfs_version(stdout: &str) -> Option<String> {
    stdout
        .lines()
        .next()?
        .strip_prefix("git-lfs/")?
        .split_whitespace()
        .next()
        .map(|value| value.to_string())
}

fn lfs_missing_hint() -> String {
    #[cfg(target_os = "macos")]
    {
        "未找到 git-lfs：macOS 自带的 git 不含 LFS，可运行 brew install git-lfs 安装；它只影响本地 LFS 文件操作，用量统计仍走 gh / GitHub API".to_string()
    }
    #[cfg(target_os = "windows")]
    {
        "未找到 git-lfs：Git for Windows 通常自带 LFS，可重新安装 Git for Windows 或单独安装；它只影响本地 LFS 文件操作，用量统计仍走 gh / GitHub API".to_string()
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        "未找到 git-lfs：请用系统包管理器安装；它只影响本地 LFS 文件操作，用量统计仍走 gh / GitHub API".to_string()
    }
}

fn git_lfs_check(git: Option<&Path>) -> ToolCheck {
    // Resolve git-lfs directly first: `git lfs` only works when git-lfs is inside
    // git's exec-path or on PATH, which a GUI-launched app often lacks.
    if let Some(bin) = which("git-lfs")
        && let Some((true, stdout, _)) = run(&bin, &["version"])
    {
        return check(
            "git-lfs",
            "Git LFS",
            false,
            "ok",
            lfs_version(&stdout),
            Some(&bin),
            Some(
                "已安装：用于本地 LFS 指针与文件检出/拉取；存储与带宽用量由 gh / GitHub API 查询"
                    .into(),
            ),
        );
    }

    if let Some(bin) = git
        && let Some((true, stdout, _)) = run(bin, &["lfs", "version"])
    {
        return check(
            "git-lfs",
            "Git LFS",
            false,
            "ok",
            lfs_version(&stdout),
            Some(bin),
            Some(
                "已安装：用于本地 LFS 指针与文件检出/拉取；存储与带宽用量由 gh / GitHub API 查询"
                    .into(),
            ),
        );
    }

    check(
        "git-lfs",
        "Git LFS",
        false,
        "warn",
        None,
        None,
        Some(lfs_missing_hint()),
    )
}

#[cfg(not(target_os = "windows"))]
fn open_check() -> ToolCheck {
    let bin = Path::new("/usr/bin/open");
    if is_executable(bin) {
        check(
            "open",
            "系统打开命令",
            false,
            "ok",
            None,
            Some(bin),
            Some("用于 Finder、终端与编辑器的打开动作".into()),
        )
    } else {
        check(
            "open",
            "系统打开命令",
            false,
            "warn",
            None,
            None,
            Some("缺少 /usr/bin/open，打开动作不可用".into()),
        )
    }
}

#[cfg(target_os = "windows")]
fn open_check() -> ToolCheck {
    let bin = env::var_os("SystemRoot")
        .map(PathBuf::from)
        .map(|root| root.join("explorer.exe"))
        .filter(|path| is_executable(path))
        .or_else(|| which("explorer"));
    if let Some(bin) = bin {
        check(
            "open",
            "系统打开命令",
            false,
            "ok",
            None,
            Some(&bin),
            Some("用于资源管理器、终端与编辑器的打开动作".into()),
        )
    } else {
        check(
            "open",
            "系统打开命令",
            false,
            "warn",
            None,
            None,
            Some("缺少 explorer.exe，打开动作不可用".into()),
        )
    }
}

/// A backup destination may already contain user files or another running check.
/// Only write through a newly created handle, and only clean up our own probe.
pub(crate) fn check_writable(dir: &Path) -> io::Result<()> {
    let pid = std::process::id();
    for attempt in 0..16 {
        let path = dir.join(format!(".repoloom-write-{pid}-{attempt}"));
        let mut file = match fs::File::create_new(&path) {
            Ok(file) => file,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        };
        let written = file.write_all(b"ok");
        drop(file);
        let removed = fs::remove_file(path);
        return written.and(removed);
    }
    Err(io::ErrorKind::AlreadyExists.into())
}

fn storage_check(db: &Db, data_dir: &Path) -> Vec<ToolCheck> {
    let mut checks = Vec::new();

    checks.push(if check_writable(data_dir).is_ok() {
        check(
            "data-dir",
            "索引存储目录",
            true,
            "ok",
            None,
            Some(data_dir),
            Some("可写，SQLite 索引保存在这里".into()),
        )
    } else {
        check(
            "data-dir",
            "索引存储目录",
            true,
            "missing",
            None,
            Some(data_dir),
            Some("目录不可写，索引无法保存".into()),
        )
    });

    match db.quick_check() {
        Ok(result) if result.eq_ignore_ascii_case("ok") => checks.push(check(
            "database",
            "SQLite 索引",
            true,
            "ok",
            None,
            None,
            Some("完整性检查通过".into()),
        )),
        Ok(result) => checks.push(check(
            "database",
            "SQLite 索引",
            true,
            "warn",
            None,
            None,
            Some(format!("完整性检查返回：{result}")),
        )),
        Err(error) => checks.push(check(
            "database",
            "SQLite 索引",
            true,
            "missing",
            None,
            None,
            Some(format!("索引不可用：{error}")),
        )),
    }

    checks
}

fn roots_check(db: &Db) -> ToolCheck {
    let roots = db.list_roots().unwrap_or_default();
    if roots.is_empty() {
        return check(
            "roots",
            "监控目录",
            false,
            "warn",
            None,
            None,
            Some("还没有添加监控目录".into()),
        );
    }
    let unreadable: Vec<String> = roots
        .iter()
        .filter(|root| fs::read_dir(&root.path).is_err())
        .map(|root| root.path.clone())
        .collect();
    if unreadable.is_empty() {
        check(
            "roots",
            "监控目录",
            false,
            "ok",
            None,
            None,
            Some(format!("{} 个目录可读", roots.len())),
        )
    } else {
        check(
            "roots",
            "监控目录",
            false,
            "warn",
            None,
            None,
            Some(format!(
                "{} 个目录不可读（可能需要在系统设置中授予完全磁盘访问权限）：{}",
                unreadable.len(),
                unreadable.join("、")
            )),
        )
    }
}

#[cfg(not(target_os = "windows"))]
fn path_check() -> ToolCheck {
    let path_env = env::var("PATH").unwrap_or_default();
    let homebrew = path_env.split(':').any(|dir| dir == "/opt/homebrew/bin");
    check(
        "path",
        "工具搜索路径",
        false,
        "ok",
        None,
        None,
        Some(if homebrew {
            "PATH 已包含 Homebrew 目录".into()
        } else {
            "GUI 环境的 PATH 较精简，已自动补查 /opt/homebrew/bin、~/.local/bin 等目录".to_string()
        }),
    )
}

#[cfg(target_os = "windows")]
fn path_check() -> ToolCheck {
    let path_env = env::var_os("PATH").unwrap_or_default();
    let git_on_path = env::split_paths(&path_env).any(|dir| dir.join("git.exe").is_file());
    check(
        "path",
        "工具搜索路径",
        false,
        "ok",
        None,
        None,
        Some(if git_on_path {
            "PATH 已包含 Git for Windows 目录".into()
        } else {
            "GUI 环境的 PATH 较精简，已自动补查 Program Files\\Git\\cmd、mingw64\\bin 等目录"
                .to_string()
        }),
    )
}

pub fn run_checks(db: &Db, data_dir: &Path) -> DoctorReport {
    refresh_git();
    let git = git_bin();

    let git_check = git_check();
    let checks = std::thread::scope(|scope| {
        let probe = git
            .as_deref()
            .map(|bin| scope.spawn(move || backup_check::report(bin)));
        let mut checks = vec![
            git_check.clone(),
            git_identity_check(git.as_deref()),
            gh_check(),
            git_lfs_check(git.as_deref()),
            open_check(),
            path_check(),
        ];
        checks.extend(storage_check(db, data_dir));
        checks.push(roots_check(db));
        if let Some(probe) = probe {
            checks.insert(1, probe.join().expect("local Git check"));
        }
        checks
    });

    let warnings = checks.iter().filter(|c| c.status == "warn").count() as i64;
    let missing = checks.iter().filter(|c| c.status == "missing").count() as i64;
    let ready = checks
        .iter()
        .filter(|c| c.required)
        .all(|c| c.status == "ok");

    DoctorReport {
        checks,
        generated_at: crate::now_ms(),
        ready,
        git_path: git_check.path.clone(),
        warnings,
        missing,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tools_do_not_inherit_github_credentials() {
        let cmd = command("git");
        for key in [
            "GH_TOKEN",
            "GITHUB_TOKEN",
            "REPOLOOM_BILLING_TOKEN",
            "REPOLOOM_GIT_TOKEN",
        ] {
            assert!(cmd.get_envs().any(|(k, v)| k == key && v.is_none()));
        }
    }

    #[test]
    fn resolves_git_when_installed() {
        let bin = git_bin();
        assert!(
            bin.is_some(),
            "git should be resolvable in the test environment"
        );
        let bin = bin.unwrap();
        let (ok, stdout, _) = run(&bin, &["--version"]).expect("run git");
        assert!(ok);
        assert!(stdout.starts_with("git version"));
    }

    #[test]
    fn search_dirs_are_unique_and_existing() {
        let dirs = search_dirs();
        let unique: HashSet<_> = dirs.iter().collect();
        assert_eq!(unique.len(), dirs.len());
        assert!(dirs.iter().all(|dir| dir.is_dir()));
    }

    #[test]
    fn detects_git_lfs_when_installed() {
        if which("git-lfs").is_none() {
            return;
        }
        let lfs = git_lfs_check(git_bin().as_deref());
        assert_eq!(lfs.status, "ok", "detail: {:?}", lfs.detail);
        assert!(!lfs.version.unwrap_or_default().is_empty());
        assert!(lfs.path.is_some());
    }

    #[test]
    fn write_checks_leave_existing_files_intact() {
        let pid = std::process::id();
        let dir = env::temp_dir().join(format!("repoloom-probe-{pid}-{}", crate::now_ms()));
        fs::create_dir(&dir).unwrap();
        let existing = [
            dir.join(".repoloom-write-probe"),
            dir.join(".repoloom-write-test"),
            dir.join(format!(".repoloom-write-{pid}-0")),
        ];
        for path in &existing {
            fs::write(path, b"keep me").unwrap();
        }
        check_writable(&dir).unwrap();
        assert!(check_writable(&existing[0]).is_err());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), existing.len());
        for path in existing {
            assert_eq!(fs::read(path).unwrap(), b"keep me");
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn doctor_reports_required_checks() {
        let pid = std::process::id();
        let dir = env::temp_dir().join(format!("repoloom-doctor-{pid}-{}", crate::now_ms()));
        fs::create_dir(&dir).unwrap();
        let db = Db::open(&dir.join("index.db")).unwrap();
        let report = run_checks(&db, &dir);

        for item in &report.checks {
            println!(
                "{} [{}] version={:?} path={:?} detail={:?}",
                item.id, item.status, item.version, item.path, item.detail
            );
        }
        assert!(report.ready, "required checks must pass");
        let backup = report
            .checks
            .iter()
            .find(|c| c.id == "git-worktree-push")
            .unwrap();
        assert!(!backup.required);
        assert!(
            matches!(backup.status.as_str(), "ok" | "warn"),
            "{backup:?}"
        );
        assert!(matches!(
            backup_check::detect(&git_bin().unwrap(), false),
            backup_check::Support::Native | backup_check::Support::NeedsReceiver(_)
        ));
        assert_eq!(
            report
                .checks
                .iter()
                .find(|c| c.id == "git")
                .map(|c| c.status.as_str()),
            Some("ok")
        );
        drop(db);
        fs::remove_dir_all(&dir).unwrap();
    }
}
