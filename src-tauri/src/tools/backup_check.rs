//! Exercise the actual Git sender and receiver with disposable local checkouts.
//! A version string does not tell us how they handle a non-ASCII destination.
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::models::ToolCheck;

/// No path interpolation: Git supplies the local destination as a separate
/// argument. Running inside it preserves the receiving repository's policies.
pub(crate) const RECEIVER: &str = r#"sh -c 'exec git -C "$1" receive-pack .' -"#;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Support {
    Native,
    NeedsReceiver(String),
    Unsupported(String),
    Inconclusive(String),
}

static CACHE: Mutex<Option<(PathBuf, Support)>> = Mutex::new(None);

pub(crate) fn detect(bin: &Path, refresh: bool) -> Support {
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if !refresh
        && let Some((path, result)) = cache.as_ref()
        && path == bin
    {
        return result.clone();
    }
    let result = probe(bin).unwrap_or_else(Support::Inconclusive);
    *cache = Some((bin.to_path_buf(), result.clone()));
    result
}

pub(super) fn report(bin: &Path) -> ToolCheck {
    describe(detect(bin, true))
}

fn describe(support: Support) -> ToolCheck {
    let (status, detail) = match support {
        Support::Native => ("ok", "已在中文路径下验证本地推送和工作区文件同步。".into()),
        Support::NeedsReceiver(reason) => (
            "warn",
            format!(
                "原生推送到中文路径失败，{reason}。英文路径正常。已验证兼容方式，RepoLoom 会为受影响的非裸远端配置本地接收命令。"
            ),
        ),
        Support::Unsupported(reason) => (
            "error",
            format!(
                "英文路径正常，但中文路径下的原生推送和兼容推送均失败。{reason}。请改用纯英文路径或 bare 备份。"
            ),
        ),
        Support::Inconclusive(reason) => ("warn", format!("无法确认中文路径兼容性。{reason}")),
    };
    super::check(
        "git-worktree-push",
        "带工作区的备份 · 中文路径",
        false,
        status,
        None,
        None,
        Some(detail),
    )
}

struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn probe(bin: &Path) -> Result<Support, String> {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let temp =
        std::env::temp_dir().join(format!("repoloom-git-check-{}-{stamp}", std::process::id()));
    fs::create_dir(&temp).map_err(|e| format!("无法创建临时目录，{e}"))?;
    let scratch = Scratch(temp);
    let run = |args: &[&str]| -> Result<(), String> {
        let out = Command::new(bin)
            .current_dir(&scratch.0)
            .args(args)
            .env("GIT_ALLOW_PROTOCOL", "file")
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", scratch.0.join("empty-config"))
            .env("GIT_CONFIG_COUNT", "0")
            .env_remove("GIT_CONFIG")
            .env_remove("GIT_CONFIG_PARAMETERS")
            .env_remove("GIT_DIR")
            .env_remove("GIT_COMMON_DIR")
            .env_remove("GIT_WORK_TREE")
            .env_remove("GIT_OBJECT_DIRECTORY")
            .env_remove("GIT_INDEX_FILE")
            .env("GIT_AUTHOR_NAME", "RepoLoom")
            .env("GIT_AUTHOR_EMAIL", "check@example.invalid")
            .env("GIT_COMMITTER_NAME", "RepoLoom")
            .env("GIT_COMMITTER_EMAIL", "check@example.invalid")
            .env("LC_ALL", "C")
            .output()
            .map_err(|e| format!("无法运行 Git，{e}"))?;
        if !out.status.success() {
            let error = String::from_utf8_lossy(&out.stderr);
            return Err(error
                .lines()
                .next()
                .unwrap_or("Git 命令执行失败")
                .to_string());
        }
        Ok(())
    };
    let init = |name: &str| run(&["init", "-q", "--template=", "-b", "main", "--", name]);
    init("source")?;
    fs::write(scratch.0.join("source/file.txt"), b"check")
        .map_err(|e| format!("无法写入测试文件，{e}"))?;
    run(&["-C", "source", "add", "file.txt"])?;
    run(&["-C", "source", "commit", "-qm", "check"])?;
    classify(|name, compatible| {
        init(name)?;
        run(&[
            "-C",
            name,
            "config",
            "--local",
            "receive.denyCurrentBranch",
            "updateInstead",
        ])?;
        let dest = format!("../{name}");
        let remote = if compatible {
            // Exercise the same persistent setting a subsequent plain Git push will use.
            run(&["-C", "source", "remote", "add", "backup", &dest])?;
            run(&[
                "-C",
                "source",
                "config",
                "--local",
                "remote.backup.receivepack",
                RECEIVER,
            ])?;
            "backup"
        } else {
            dest.as_str()
        };
        let result = run(&[
            "-C",
            "source",
            "push",
            "-q",
            "--atomic",
            "--",
            remote,
            "refs/heads/main:refs/heads/main",
        ]);
        if let Err(reason) = result {
            return Ok(Trial::Failed(
                if reason.contains("refusing to update checked out branch") {
                    "Git 拒绝更新已检出的分支".into()
                } else {
                    reason
                },
            ));
        }
        Ok(
            if fs::read(scratch.0.join(name).join("file.txt")).is_ok_and(|data| data == b"check") {
                Trial::Synced
            } else {
                Trial::Failed("推送结束后工作区文件未同步".into())
            },
        )
    })
}

enum Trial {
    Synced,
    Failed(String),
}

fn classify(mut test: impl FnMut(&str, bool) -> Result<Trial, String>) -> Result<Support, String> {
    let Trial::Failed(reason) = test("备份", false)? else {
        return Ok(Support::Native);
    };
    if let Trial::Failed(control) = test("backup", false)? {
        return Err(format!(
            "英文路径的对照推送也失败，{control}。请检查 Git 安装和临时目录权限。"
        ));
    }
    Ok(match test("兼容", true)? {
        Trial::Synced => Support::NeedsReceiver(reason),
        Trial::Failed(error) => Support::Unsupported(error),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compare_the_ascii_control_before_recommending_or_rejecting_a_workaround() {
        let check = |results: &[bool]| {
            let mut steps = results.iter();
            let support = classify(|name, compatible| {
                assert_eq!(compatible, name == "兼容");
                Ok(if *steps.next().unwrap() {
                    Trial::Synced
                } else {
                    Trial::Failed(name.into())
                })
            });
            assert!(steps.next().is_none());
            support
        };
        assert_eq!(check(&[true]), Ok(Support::Native));
        assert!(check(&[false, false]).unwrap_err().contains("英文路径"));
        assert_eq!(
            check(&[false, true, true]),
            Ok(Support::NeedsReceiver("备份".into()))
        );
        assert_eq!(
            check(&[false, true, false]),
            Ok(Support::Unsupported("兼容".into()))
        );
    }

    #[test]
    fn doctor_distinguishes_a_verified_workaround_from_a_failed_or_inconclusive_probe() {
        for (support, status, message) in [
            (Support::Native, "ok", "工作区文件同步"),
            (
                Support::NeedsReceiver("拒绝更新".into()),
                "warn",
                "已验证兼容方式",
            ),
            (
                Support::Unsupported("推送失败".into()),
                "error",
                "请改用纯英文路径",
            ),
            (Support::Inconclusive("权限不足".into()), "warn", "权限不足"),
        ] {
            let result = describe(support);
            assert_eq!(result.status, status);
            assert!(!result.required);
            assert!(result.detail.unwrap().contains(message));
        }
    }
}
