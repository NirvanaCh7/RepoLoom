//! GitHub source archives are stored as files, never extracted or executed.
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tempfile::NamedTempFile;
use zip::ZipArchive;

use super::{
    Job,
    api::Api,
    models::{Archive, Repository},
    parent_dir,
};
use crate::{db::Db, now_ms};

const MAX_SIZE: u64 = 2 * 1024 * 1024 * 1024;

mod review;

struct Candidate {
    file: NamedTempFile,
    bytes: u64,
    digest: Vec<u8>,
    contents: review::Contents,
}

fn store(
    mut input: impl Read,
    length: Option<u64>,
    job: &Job<'_>,
    path: &Path,
    sha: &str,
) -> Result<Candidate, String> {
    let parent = path.parent().ok_or("下载目录无效")?;
    if length.is_some_and(|len| len > MAX_SIZE) {
        return Err("归档超过 2 GiB，请使用 Git 克隆".into());
    }
    let mut file =
        NamedTempFile::new_in(parent).map_err(|e| format!("无法创建临时 ZIP 文件，{e}"))?;
    let mut buf = vec![0; 128 * 1024];
    let mut hash = Sha256::new();
    let mut total = 0u64;
    let mut reported = 0;
    job.progress("正在下载 ZIP");
    loop {
        job.check()?;
        let n = input
            .read(&mut buf)
            .map_err(|_| "ZIP 下载中断，已有文件保留")?;
        if n == 0 {
            break;
        }
        total += n as u64;
        if total > MAX_SIZE {
            return Err("归档超过 2 GiB，请使用 Git 克隆".into());
        }
        hash.update(&buf[..n]);
        file.write_all(&buf[..n])
            .map_err(|e| format!("保存 ZIP 失败，{e}"))?;
        if total - reported >= 4 * 1024 * 1024 {
            reported = total;
            job.progress(&format!("正在下载 ZIP · {} MiB", total / (1024 * 1024)));
        }
    }
    if length.is_some_and(|n| n != total) {
        return Err("归档不完整、格式错误或提交不匹配，已丢弃临时文件".into());
    }
    file.as_file().sync_all().map_err(|e| e.to_string())?;
    let digest = hash.finalize().to_vec();
    job.check()?;

    job.progress("正在校验 ZIP 文件和目录");
    let contents = contents(job, file.reopen().map_err(|e| e.to_string())?, total, sha)?;
    Ok(Candidate {
        file,
        bytes: total,
        digest,
        contents,
    })
}
fn contents(
    job: &Job<'_>,
    mut file: File,
    total: u64,
    sha: &str,
) -> Result<review::Contents, String> {
    let count = layout(&mut file, total, sha)
        .ok()
        .flatten()
        .ok_or("ZIP 损坏、提交不匹配或目录超出安全检查范围")?;
    review::read(job, file, count)
}
// Validate the ZIP end record and Git's optional commit comment without
// unpacking the archive or trusting filenames inside it.
fn layout(f: &mut File, total: u64, sha: &str) -> std::io::Result<Option<usize>> {
    let mut header = [0u8; 4];
    f.rewind()?;
    f.read_exact(&mut header)?;
    if &header != b"PK\x03\x04" || total < 22 {
        return Ok(None);
    }
    let mut tail = vec![0; total.min(65535 + 22) as usize];
    f.seek(SeekFrom::End(-(tail.len() as i64)))?;
    f.read_exact(&mut tail)?;
    let Some(i) = tail.windows(4).rposition(|b| b == b"PK\x05\x06") else {
        return Ok(None);
    };
    let end = &tail[i..];
    if end.len() < 22 || 22 + u16::from_le_bytes([end[20], end[21]]) as usize != end.len() {
        return Ok(None);
    }
    let comment = &end[22..];
    let count = u16::from_le_bytes([end[10], end[11]]);
    let directory_bytes = u32::from_le_bytes(end[12..16].try_into().unwrap());
    let start = u32::from_le_bytes(end[16..20].try_into().unwrap());
    if count == 0
        || count == u16::MAX
        || directory_bytes > 32 * 1024 * 1024
        || start as u64 + directory_bytes as u64 + end.len() as u64 != total
        || matches!(comment.len(), 40 | 64)
            && comment.iter().all(|b| b.is_ascii_hexdigit())
            && !comment.eq_ignore_ascii_case(sha.as_bytes())
    {
        return Ok(None);
    }
    Ok(Some(count.into()))
}
fn verify_file(job: &Job<'_>, path: &Path, size: u64, digest: &[u8]) -> Result<File, String> {
    let changed = "ZIP 已被修改、删除或替换，无法确认原始内容。请保留旧文件，改用另一个目录";
    let meta = path.symlink_metadata().map_err(|_| changed)?;
    if !meta.is_file() || meta.len() != size || size > MAX_SIZE {
        return Err(changed.into());
    }
    let mut file = File::open(path).map_err(|_| changed)?;
    let mut hash = Sha256::new();
    let mut buf = vec![0u8; 128 * 1024];
    let mut read = 0u64;
    loop {
        job.check()?;
        let n = file.read(&mut buf).map_err(|_| changed)?;
        if n == 0 {
            break;
        }
        read += n as u64;
        if read > size {
            return Err(changed.into());
        }
        hash.update(&buf[..n]);
    }
    if hash.finalize().as_slice() != digest {
        return Err(changed.into());
    }
    Ok(file)
}

fn retrieve(api: &Api<'_>, repo: &Repository, sha: &str, path: &Path) -> Result<Candidate, String> {
    if path.try_exists().map_err(|e| e.to_string())? {
        return Err("已存在同名文件，请选其他目录或查看已有版本".into());
    }
    let response = api.archive(repo, sha)?;
    let length = response.content_length();
    store(response, length, api.job, path, sha)
}
fn record(
    repo: &Repository,
    sha: &str,
    path: &Path,
    candidate: &Candidate,
    auth: bool,
) -> Result<Archive, String> {
    let time = now_ms();
    Ok(Archive {
        name: repo.name.clone(),
        source_id: repo.id,
        path: path.to_str().ok_or("路径不是 UTF-8")?.into(),
        branch: repo.branch.clone(),
        sha: sha.into(),
        bytes: candidate.bytes,
        digest: candidate.digest.clone(),
        saved_at: time,
        checked_at: time,
        latest: sha.into(),
        latest_branch: repo.branch.clone(),
        authenticated: auth,
    })
}
fn install(db: &Db, file: NamedTempFile, record: &Archive) -> Result<String, String> {
    file.persist_noclobber(&record.path)
        .map_err(|e| format!("保存 ZIP 失败，未覆盖任何已有文件。{}", e.error))?;
    db.github_save_archive(record)
        .map_err(|e| format!("ZIP 已保存到 {}，记录写入失败。{e}", record.path))?;
    Ok(format!(
        "已保存 ZIP · {} · {}",
        &record.sha[..12],
        record.path
    ))
}

pub(super) fn download(api: &Api<'_>, db: &Db, name: &str, dir: &str) -> Result<String, String> {
    let repo = api.repo(name)?;
    let parent = parent_dir(dir)?;
    if db.github_archives()?.iter().any(|saved| {
        let path = Path::new(&saved.path);
        saved.source_id == repo.id && path.parent() == Some(parent.as_path()) && path.exists()
    }) {
        return Err("此目录已保存该仓库的 ZIP。请在「隐秘 Fork」检查更新并对比内容".into());
    }
    let sha = api.head(&repo)?;
    let path = parent.join(format!(
        "{}-{}.zip",
        repo.name.replace('/', "--"),
        &sha[..12]
    ));
    let candidate = retrieve(api, &repo, &sha, &path)?;
    let saved = record(&repo, &sha, &path, &candidate, api.secret().is_some())?;
    drop(candidate.contents);
    install(db, candidate.file, &saved)
}

fn source(api: &Api<'_>, saved: &Archive) -> Result<Repository, String> {
    if !super::api::valid_oid(&saved.sha) {
        return Err("本地提交 SHA 无效".into());
    }
    if saved.authenticated != api.secret().is_some() {
        return Err("请使用下载时的访问方式。私有 ZIP 需要先连接账号".into());
    }
    let repo = api.repo(&saved.name)?;
    if repo.id != saved.source_id {
        return Err("源仓库的 ID 已变更，已停止检查".into());
    }
    Ok(repo)
}

pub(super) fn check(api: &Api<'_>, db: &Db, mut old: Archive) -> Result<Value, String> {
    api.job.progress("正在核对本地 ZIP 完整性");
    verify_file(api.job, Path::new(&old.path), old.bytes, &old.digest)?;
    let repo = source(api, &old)?;
    let sha = api.head(&repo)?;
    old.latest = sha.clone();
    old.latest_branch = repo.branch.clone();
    old.checked_at = now_ms();
    db.github_save_archive(&old)?;
    let mut summary =
        json!({"base":old.sha,"head":sha,"branch":repo.branch,"files":[],"status":"identical"});
    if old.sha != sha {
        api.job.progress("正在读取上游提交差异");
        let path = format!(
            "/repos/{}/compare/{}...{sha}?per_page=1",
            repo.name, old.sha
        );
        match api.get(&path) {
            Ok(diff) => {
                summary["status"] = diff["status"].clone();
                summary["ahead"] = diff["ahead_by"].clone();
                summary["behind"] = diff["behind_by"].clone();
                let files = diff["files"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .take(300)
                    .map(|f| {
                        json!({
                            "path": f["filename"],
                            "kind": f["status"],
                            "additions": f["additions"],
                            "deletions": f["deletions"],
                        })
                    })
                    .collect();
                summary["files"] = Value::Array(files);
            }
            Err(error) if matches!(error.status, 404 | 409 | 422) => {
                summary["status"] = json!("unavailable");
            }
            Err(error) => return Err(error.message),
        }
    }
    Ok(summary)
}

pub(super) struct Pending {
    ticket: u64,
    path: String,
    before: ZipArchive<File>,
    after: ZipArchive<File>,
    file: NamedTempFile,
    saved: Archive,
    changes: Vec<review::Delta>,
}

pub(super) fn stage(api: &Api<'_>, db: &Db, path: &str, sha: &str) -> Result<Value, String> {
    let old = db.github_archive(path)?;
    if old.latest != sha || old.sha == sha || !super::api::valid_oid(sha) {
        return Err("请先重新检查上游 SHA".into());
    }
    let repo = source(api, &old)?;
    let original = Path::new(path);
    api.job.progress("正在检查旧版 ZIP 的完整性");
    let file = verify_file(api.job, original, old.bytes, &old.digest)?;
    let previous = contents(api.job, file, old.bytes, &old.sha)?;
    let target = original.with_file_name(format!(
        "{}-{}.zip",
        repo.name.replace('/', "--"),
        &sha[..12]
    ));
    let candidate = retrieve(api, &repo, sha, &target)?;
    let mut saved = record(&repo, sha, &target, &candidate, api.secret().is_some())?;
    saved.branch = old.latest_branch.clone();
    saved.latest_branch = old.latest_branch;
    let changes = review::changes(previous.entries, candidate.contents.entries);
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let ticket = NEXT.fetch_add(1, Ordering::Relaxed);
    let summary = json!({"ticket":ticket,"base":old.sha,"head":sha,"bytes":candidate.bytes,"target":saved.path,"changes":changes});
    api.job.check()?;
    let pending = Pending {
        ticket,
        path: path.into(),
        before: previous.zip,
        after: candidate.contents.zip,
        file: candidate.file,
        saved,
        changes,
    };
    *api.job.service.pending.lock().map_err(|e| e.to_string())? = Some(pending);
    Ok(summary)
}

const STALE: &str = "差异预览已过期，请重新检查";

pub(super) fn patch(job: &Job<'_>, ticket: u64, index: usize) -> Result<Value, String> {
    let mut pending = job.service.pending.lock().map_err(|e| e.to_string())?;
    let p = pending
        .as_mut()
        .filter(|p| p.ticket == ticket)
        .ok_or(STALE)?;
    let change = p.changes.get(index).ok_or(STALE)?;
    Ok(review::patch(&mut p.before, &mut p.after, change))
}

pub(super) fn finish(job: &Job<'_>, db: &Db, ticket: u64, accept: bool) -> Result<String, String> {
    let mut guard = job.service.pending.lock().map_err(|e| e.to_string())?;
    let p = guard.as_ref().filter(|p| p.ticket == ticket).ok_or(STALE)?;
    if accept {
        let old = db.github_archive(&p.path)?;
        if old.latest != p.saved.sha || old.source_id != p.saved.source_id {
            return Err(STALE.into());
        }
        job.progress("正在复核新旧 ZIP 的完整性");
        verify_file(job, Path::new(&old.path), old.bytes, &old.digest)?;
        verify_file(job, p.file.path(), p.saved.bytes, &p.saved.digest)?;
        job.check()?;
    }
    let mut pending = guard.take().ok_or(STALE)?;
    drop(guard);
    if !accept {
        return Ok("已丢弃候选 ZIP，旧版未改动".into());
    }
    drop(pending.before);
    drop(pending.after);
    pending.saved.saved_at = now_ms();
    install(db, pending.file, &pending.saved)
}
