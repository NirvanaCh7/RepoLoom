//! Choose and prepare a local destination without changing the source checkout.
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use super::{
    BackupError, BackupOptions, BackupRepo, BackupResultOf, BackupSource, BackupTargetKind,
    BranchPlan, PushOutcome, canonical, git, git_out, git_path, is_bare, is_worktree,
    sanitize_name,
};
use crate::gitinfo;

const RECEIVE_KEY: &str = "receive.denyCurrentBranch";
const UPDATE_INSTEAD: &str = "updateInstead";

pub(super) struct Prepared {
    pub action: &'static str,
    pub message: String,
    pub branch: Option<String>,
    pub adopt: bool,
    /// The original symbolic HEAD of an empty repository, for rollback.
    align_from: Option<String>,
}

fn conflict(message: impl Into<String>) -> BackupError {
    BackupError::Conflict(message.into())
}

/// Canonicalize even a not-yet-created destination. Its parent must already
/// exist so an offline volume or a dangling link cannot redirect the backup.
pub(super) fn resolve_path(path: &Path) -> BackupResultOf<PathBuf> {
    if let Ok(path) = fs::canonicalize(path) {
        return Ok(path);
    }
    if fs::symlink_metadata(path).is_ok() {
        return Err(conflict("备份目标无法解析，请检查目录或符号链接"));
    }
    let parent = path
        .parent()
        .and_then(|p| fs::canonicalize(p).ok())
        .filter(|p| p.is_dir())
        .ok_or_else(|| conflict("备份目标的上级目录不可用"))?;
    let name = path
        .file_name()
        .ok_or_else(|| conflict("备份目标路径无效"))?;
    Ok(parent.join(name))
}

pub(super) fn destination(
    source: &BackupSource,
    repo: &BackupRepo,
    existing: Option<&Path>,
    single: bool,
    kind: BackupTargetKind,
) -> BackupResultOf<PathBuf> {
    let root = fs::canonicalize(&source.path)
        .map_err(|_| conflict("备份位置不可用，请检查目录或挂载状态"))?;
    if !root.is_dir() {
        return Err(conflict("备份位置不是可用目录"));
    }
    let origin = fs::canonicalize(&repo.path).map_err(|_| conflict("源仓库不可用"))?;
    let root_is_repo = is_worktree(&root) || is_bare(&root);
    let target = if let Some(path) = existing {
        path.to_path_buf()
    } else if root_is_repo {
        root.clone()
    } else {
        let name = sanitize_name(&repo.name);
        let folder = match kind {
            BackupTargetKind::Bare => format!("{name}.git"),
            BackupTargetKind::Worktree => name,
        };
        resolve_path(&root.join(folder))?
    };

    if !target.starts_with(&root) || (target == root && !root_is_repo) {
        return Err(conflict(
            "同名远端或目标路径在所选备份位置之外，请更换远端名称或备份位置",
        ));
    }
    if root_is_repo && (target != root || !single) {
        return Err(conflict(
            "备份位置本身是 Git 仓库，请只选择一个仓库，或改选上级目录",
        ));
    }
    if target == root && kind == BackupTargetKind::Bare && is_worktree(&target) {
        return Err(conflict("备份位置本身是非裸仓库，请选择带工作区模式"));
    }
    if target.starts_with(&origin) || origin.starts_with(&target) {
        return Err(conflict("源仓库与备份目标相同或相互嵌套，已跳过"));
    }
    if target.components().any(|c| c.as_os_str() == ".git") {
        return Err(conflict("不能将 Git 内部目录用作备份目标"));
    }
    Ok(target)
}

pub(super) fn local_config(dir: &Path, key: &str) -> Result<Option<String>, String> {
    let out = git(
        &["config", "--local", "--no-includes", "--get", key],
        Some(dir),
    )?;
    match out.status.code() {
        Some(0) => Ok(Some(
            String::from_utf8_lossy(&out.stdout).trim_end().to_string(),
        )),
        Some(1) => Ok(None),
        _ => Err(format!("读取目标仓库配置 {key} 失败")),
    }
}

const OWNER: &str = "repoloom.sourceRepo";
const ID: &str = "repoloom.repositoryId";

/// The destination may be copied to another computer. Keep private source paths
/// out of new backups, and continue to recognize legacy path markers locally.
fn mark(target: &Path, origin: &Path) -> Result<(), String> {
    let id = match local_config(origin, ID)? {
        None => {
            let value = uuid::Uuid::new_v4().to_string();
            git_out(&["config", "--local", ID, &value], Some(origin))?;
            value
        }
        Some(value) if uuid::Uuid::parse_str(&value).is_ok() => value,
        Some(_) => return Err("本地仓库标识格式无效，请检查 repoloom.repositoryId".into()),
    };
    git_out(
        &["config", "--local", OWNER, &format!("v2:{id}")],
        Some(target),
    )?;
    Ok(())
}

fn binding(dest: &Path, owner: &str) -> String {
    super::manifest::digest(format!("{}\0{owner}", git_path(dest)).as_bytes())
}

fn recognizes(origin: &Path, remote: &str, dest: &Path, owner: &str) -> Result<bool, String> {
    if let Some(id) = owner.strip_prefix("v2:") {
        if uuid::Uuid::parse_str(id).is_ok() && local_config(origin, ID)?.as_deref() == Some(id) {
            return Ok(true);
        }
    } else if git_path(&canonical(origin)) == owner {
        return Ok(true);
    }
    Ok(
        local_config(origin, &format!("remote.{remote}.repoloomTarget"))?
            .is_some_and(|value| value == binding(dest, owner)),
    )
}

pub(super) fn bound(origin: &Path, remote: &str, dest: &Path) -> Result<bool, String> {
    match local_config(dest, OWNER)? {
        Some(owner) => recognizes(origin, remote, dest, &owner),
        // An unmanaged target will still require the existing adoption prompt on push.
        None => Ok(true),
    }
}

/// Only an explicit local link or restore can authorize another checkout.
/// Bind that remote to this path and marker, without changing the shared copy.
pub(super) fn bind(origin: &Path, remote: &str, dest: &Path) -> Result<(), String> {
    if let Some(owner) = local_config(dest, OWNER)?
        && !recognizes(origin, remote, dest, &owner)?
    {
        git_out(
            &[
                "config",
                "--local",
                &format!("remote.{remote}.repoloomTarget"),
                &binding(dest, &owner),
            ],
            Some(origin),
        )?;
    }
    Ok(())
}

pub(super) fn receive_setting(target: &Path) -> Result<Option<String>, String> {
    local_config(target, RECEIVE_KEY)
}

fn checkout_enabled(target: &Path) -> Result<bool, String> {
    Ok(receive_setting(target)?.is_some_and(|policy| policy.eq_ignore_ascii_case(UPDATE_INSTEAD)))
}

pub(super) fn enable_checkout(target: &Path) -> Result<(), String> {
    git_out(
        &["config", "--local", RECEIVE_KEY, UPDATE_INSTEAD],
        Some(target),
    )?;
    if !checkout_enabled(target)? {
        return Err(format!(
            "无法确认目标仓库已设置 {RECEIVE_KEY}={UPDATE_INSTEAD}"
        ));
    }
    Ok(())
}

fn empty_at(target: &Path, branch: &str) -> Result<bool, String> {
    let head = git_out(&["symbolic-ref", "--quiet", "HEAD"], Some(target))?;
    Ok(head.trim_end() == format!("refs/heads/{branch}")
        && git_out(
            &["for-each-ref", "--count=1", "--format=%(refname)"],
            Some(target),
        )?
        .is_empty())
}

fn set_unborn_head(target: &Path, expected: &str, next: &str) -> Result<(), String> {
    if !empty_at(target, expected)? {
        return Err("目标仓库或默认分支已变化，保留现状，请重新检查".into());
    }
    git_out(
        &["symbolic-ref", "HEAD", &format!("refs/heads/{next}")],
        Some(target),
    )?;
    Ok(())
}

fn restore_setting(target: &Path, previous: Option<&str>) -> Result<(), String> {
    if !checkout_enabled(target)? {
        return Err("接收设置已由其他操作更改，请核对目标配置".into());
    }
    match previous {
        Some(value) => git_out(&["config", "--local", RECEIVE_KEY, value], Some(target))?,
        None => git_out(&["config", "--local", "--unset", RECEIVE_KEY], Some(target))?,
    };
    Ok(())
}

impl Prepared {
    /// Only adopt the destination after Git accepts the push. A real receiver
    /// can reject an update even after a successful dry run (e.g. a hook).
    pub(super) fn send(
        &self,
        target: &Path,
        origin: &Path,
        options: &BackupOptions,
        plan: &BranchPlan,
    ) -> Result<PushOutcome, String> {
        let mut previous_policy = None;
        let mut aligned = false;
        let attempt = (|| {
            if self.adopt && options.target_kind == BackupTargetKind::Worktree {
                let policy = receive_setting(target)?;
                if !policy
                    .as_deref()
                    .is_some_and(|v| v.eq_ignore_ascii_case(UPDATE_INSTEAD))
                {
                    previous_policy = Some(policy);
                    enable_checkout(target)?;
                }
            }
            if let Some(old) = &self.align_from {
                set_unborn_head(target, old, &plan.initial)?;
                aligned = true;
            }
            plan.push(origin, &options.remote_name, false)
                .map_err(|e| format!("推送失败，{e}"))
        })();
        if let Err(mut message) = attempt {
            if aligned
                && let Some(old) = &self.align_from
                && let Err(e) = set_unborn_head(target, &plan.initial, old)
            {
                message += &format!("。恢复默认分支失败，{e}");
            }
            if let Some(policy) = previous_policy
                && let Err(e) = restore_setting(target, policy.as_deref())
            {
                message += &format!("。恢复接收设置失败，{e}");
            }
            return Err(message);
        }
        if self.adopt {
            mark(target, origin)
                .map_err(|e| format!("Git 操作已完成，但写入目标来源标记失败，{e}"))?;
        }
        attempt
    }
}

fn init(
    target: &Path,
    origin: &Path,
    branch: &str,
    kind: BackupTargetKind,
) -> BackupResultOf<Prepared> {
    let mut args = vec!["init", "--initial-branch", branch];
    let worktree = kind == BackupTargetKind::Worktree;
    if !worktree {
        args.push("--bare");
    }
    let path = git_path(target);
    args.extend(["--", path.as_ref()]);
    git_out(&args, None)?;
    if worktree {
        enable_checkout(target)?;
    }
    mark(target, origin)?;
    Ok(Prepared {
        action: "created",
        message: if worktree {
            "已创建带工作区的仓库，已设置 receive.denyCurrentBranch=updateInstead"
        } else {
            "已创建 bare 仓库"
        }
        .into(),
        branch: worktree.then(|| branch.to_owned()),
        adopt: false,
        align_from: None,
    })
}

pub(super) fn check_worktree(target: &Path) -> BackupResultOf<Option<String>> {
    let dot_git = target.join(".git");
    if !dot_git.is_dir() || dot_git.is_symlink() || dot_git.join("commondir").exists() {
        return Err(conflict(
            "目标引用了其他 Git 目录，请使用带独立工作区的非裸仓库",
        ));
    }
    let top = git_out(&["rev-parse", "--show-toplevel"], Some(target))?;
    if canonical(Path::new(top.trim_end())) != target || dot_git.join("worktrees").is_dir() {
        return Err(conflict("目标含关联工作树或外部工作目录，已跳过"));
    }
    Ok(gitinfo::read_head(&dot_git).0)
}

/// A push-to-checkout hook can return success without actually updating files.
/// Report the mismatch and leave the user's worktree intact.
pub(super) fn verify_checkout(target: &Path, branch: &str) -> Result<(), String> {
    let status = git(
        &[
            "--no-optional-locks",
            "status",
            "--porcelain=v1",
            "-z",
            "--untracked-files=no",
            "--ignore-submodules=all",
        ],
        Some(target),
    )?;
    if !status.status.success()
        || !status.stdout.is_empty()
        || gitinfo::read_head(&target.join(".git")).0.as_deref() != Some(branch)
    {
        return Err(format!(
            "Git 已接收提交，但无法确认工作区与 {branch} 一致。已保留文件，请核对目标的 git status 和接收钩子"
        ));
    }
    Ok(())
}

fn protect_local_files(
    target: &Path,
    origin: &Path,
    branch: Option<&str>,
    plan: &BranchPlan,
) -> BackupResultOf<()> {
    if plan.refspecs.is_empty() {
        return Ok(());
    }
    let status = git(
        &[
            "--no-optional-locks",
            "status",
            "--porcelain=v1",
            "-z",
            "--untracked-files=normal",
            "--ignored=matching",
            "--ignore-submodules=none",
        ],
        Some(target),
    )?;
    if !status.status.success() {
        return Err(conflict("无法确认目标工作区是否干净，已跳过"));
    }
    let mut ignored = HashSet::new();
    let mut parents = HashSet::new();
    for record in status.stdout.split(|b| *b == 0).filter(|s| !s.is_empty()) {
        let Some(name) = record.strip_prefix(b"!! ") else {
            return Err(conflict(
                "目标工作区有未提交或未跟踪的文件，请先处理后再备份",
            ));
        };
        let name = String::from_utf8_lossy(name)
            .trim_end_matches('/')
            .to_lowercase();
        for (i, _) in name.match_indices('/') {
            parents.insert(name[..i].to_string());
        }
        ignored.insert(name);
    }
    // updateInstead can replace ignored files. Check both file/directory
    // collisions and exact paths, while allowing unrelated caches to remain.
    let Some(branch) = branch.filter(|b| !ignored.is_empty() && plan.includes(b)) else {
        return Ok(());
    };
    let tree = git(
        &[
            "ls-tree",
            "-rz",
            "--name-only",
            &format!("refs/heads/{branch}"),
        ],
        Some(origin),
    )?;
    if !tree.status.success() {
        return Err(conflict("无法核对目标工作区的忽略文件"));
    }
    for file in tree.stdout.split(|b| *b == 0).filter(|s| !s.is_empty()) {
        let name = String::from_utf8_lossy(file).to_lowercase();
        if ignored.contains(&name)
            || parents.contains(&name)
            || name
                .match_indices('/')
                .any(|(i, _)| ignored.contains(&name[..i]))
        {
            return Err(conflict(format!(
                "目标中被忽略的文件与 {name} 冲突，已跳过"
            )));
        }
    }
    Ok(())
}

pub(super) fn prepare(
    target: &Path,
    origin: &Path,
    options: &BackupOptions,
    plan: &BranchPlan,
) -> BackupResultOf<Prepared> {
    let kind = options.target_kind;
    if !target.exists() || fs::read_dir(target).is_ok_and(|mut it| it.next().is_none()) {
        return init(target, origin, &plan.initial, kind);
    }
    let bare = is_bare(target);
    let mut branch = if bare {
        if kind != BackupTargetKind::Bare {
            return Err(conflict(
                "目标已是 bare 仓库，请改用 bare 模式或更换远端名称",
            ));
        }
        gitinfo::read_head(target).0
    } else if is_worktree(target) {
        check_worktree(target)?
    } else {
        return Err(conflict("目标非空且不是可识别的 Git 仓库，已跳过"));
    };

    let owner = local_config(target, OWNER)?;
    if let Some(marker) = &owner
        && !recognizes(origin, &options.remote_name, target, marker)?
    {
        return Err(conflict("备份目标属于另一个仓库，请先在备份位置核对并关联"));
    }
    if !bare && kind == BackupTargetKind::Bare {
        if !options.convert_non_bare {
            return Err(conflict(
                "目标是非裸仓库，请改用带工作区模式，或明确选择转换为 bare",
            ));
        }
        return convert_to_bare(target, origin, plan);
    }
    if owner.is_none() && !options.adopt_existing {
        return Err(conflict(
            "已有仓库没有 RepoLoom 标记，请确认来源并勾选复用已有仓库",
        ));
    }
    // An empty target can still point at "master" while the first incoming
    // branch is "main". Git would accept it but leave the checkout empty.
    // Check ignored-file collisions against the branch that will be checked out.
    let mut align_from = None;
    if !plan.refspecs.is_empty()
        && let Some(old) = branch.as_deref()
        && old != plan.initial
        && empty_at(target, old)?
    {
        align_from = branch.replace(plan.initial.clone());
    }
    if !bare {
        protect_local_files(target, origin, branch.as_deref(), plan)?;
        if owner.is_some() {
            let policy = receive_setting(target)?;
            if !policy
                .as_deref()
                .is_some_and(|v| v.eq_ignore_ascii_case(UPDATE_INSTEAD))
            {
                let actual = policy.as_deref().unwrap_or("（未设置）");
                return Err(conflict(format!(
                    "目标当前为 {RECEIVE_KEY}={actual}，预期 {UPDATE_INSTEAD}。已保留原设置，请先核对"
                )));
            }
        }
    }
    if owner.is_none() {
        // Do not claim an unrelated or divergent destination on a rejected push.
        plan.push(origin, &git_path(target), true)
            .map_err(|e| format!("试推送失败，已保留目标配置。{e}"))?;
    }
    Ok(Prepared {
        action: "updated",
        message: if bare {
            "复用已有 bare 仓库"
        } else if owner.is_none() {
            "目标为已有工作区"
        } else {
            "复用已有工作区，已核实 receive.denyCurrentBranch=updateInstead"
        }
        .into(),
        branch: if bare { None } else { branch },
        adopt: owner.is_none(),
        align_from,
    })
}

/// Conversion is explicit and only available in bare mode. Install the staged
/// repository only after a successful clone, retaining the complete worktree.
fn convert_to_bare(target: &Path, origin: &Path, plan: &BranchPlan) -> BackupResultOf<Prepared> {
    let name = target.file_name().unwrap_or_default().to_string_lossy();
    let stamp = crate::now_ms();
    let staging = target.with_file_name(format!(".{name}.repoloom-bare-{stamp}"));
    let original = target.with_file_name(format!(".{name}.worktree-{stamp}"));
    if fs::symlink_metadata(&original).is_ok() {
        return Err(conflict("原工作区保留路径已存在，请稍后重试"));
    }
    fs::create_dir(&staging).map_err(|e| format!("创建临时目录失败，{e}"))?;
    let clone = git_out(
        &[
            "clone",
            "--mirror",
            "--no-local",
            "--origin",
            "repoloom-staging",
            "--",
            &git_path(target),
            &git_path(&staging),
        ],
        None,
    )
    .and_then(|_| {
        // The original folder is about to become this bare repository, so the
        // temporary clone URL would otherwise make the repository its own remote.
        git_out(
            &[
                "config",
                "--local",
                "--remove-section",
                "remote.repoloom-staging",
            ],
            Some(&staging),
        )?;
        if !plan.refspecs.is_empty()
            && let Some(old) = gitinfo::read_head(&staging).0
            && old != plan.initial
            && empty_at(&staging, &old)?
        {
            set_unborn_head(&staging, &old, &plan.initial)?;
        }
        mark(&staging, origin)
    });
    if let Err(e) = clone {
        let _ = fs::remove_dir_all(&staging);
        return Err(format!("转换为 bare 失败，{e}").into());
    }
    if let Err(e) = fs::rename(target, &original) {
        let _ = fs::remove_dir_all(&staging);
        return Err(format!("移动原工作区失败，{e}").into());
    }
    if let Err(e) = fs::rename(&staging, target) {
        let restored = fs::rename(&original, target);
        let _ = fs::remove_dir_all(&staging);
        if restored.is_err() {
            return Err(format!("安装 bare 失败，原工作区仍在 {}，{e}", original.display()).into());
        }
        return Err(format!("安装 bare 失败，已恢复原工作区。{e}").into());
    }
    Ok(Prepared {
        action: "converted",
        message: format!("已转换为 bare，原工作区保留在 {}", original.display()),
        branch: None,
        adopt: false,
        align_from: None,
    })
}
