//! Read GitHub's single-root ZIPs as streams. Do not extract paths, follow links,
//! trust CRCs for equality, or run external diff drivers on untrusted source.
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{Read, Seek};
use std::time::Duration;

use serde::Serialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use similar::TextDiff;
use zip::ZipArchive;

use super::Job;

const MAX_UNPACKED: u64 = 4 * 1024 * 1024 * 1024;
const MAX_FILE: u64 = 512 * 1024 * 1024;
const MAX_TEXT: u64 = 512 * 1024;
const INVALID: &str = "无法完整读取 ZIP，未保留候选版本";
const LIMIT: &str = "超过 ZIP 安全检查上限，请改用 Git 克隆比对";
const PATH_ERROR: &str = "ZIP 内含重复、歧义或不安全的路径，已停止";

#[derive(Serialize)]
pub(super) struct Member {
    #[serde(skip)]
    index: usize,
    size: u64,
    mode: String,
    link: bool,
    binary: bool,
    digest: String,
}

type Tree = BTreeMap<String, Member>;
pub(super) struct Contents {
    pub zip: ZipArchive<File>,
    pub entries: Tree,
}

fn bidirectional(c: char) -> bool {
    matches!(c,'\u{061c}'|'\u{200e}'|'\u{200f}'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
}

pub(super) fn read(job: &Job<'_>, mut file: File, expected: usize) -> Result<Contents, String> {
    file.rewind().map_err(|_| INVALID)?;
    let mut zip = ZipArchive::new(file).map_err(|_| INVALID)?;
    // Some readers de-duplicate entries with the same name while parsing.
    if zip.len() != expected
        || zip.offset() != 0
        || zip.has_overlapping_entries().map_err(|_| INVALID)?
    {
        return Err(PATH_ERROR.into());
    }
    let mut top = String::new();
    let mut entries = Tree::new();
    let mut budget = MAX_UNPACKED;
    let mut buffer = vec![0; 64 * 1024];
    for index in 0..zip.len() {
        job.check()?;
        let mut entry = zip.by_index(index).map_err(|_| INVALID)?;
        let raw = std::str::from_utf8(entry.name_raw()).map_err(|_| PATH_ERROR)?;
        if raw.len() > 2048
            || raw.contains(['\\', ':'])
            || raw.chars().any(|c| c.is_control() || bidirectional(c))
            || raw
                .trim_end_matches('/')
                .split('/')
                .any(|s| matches!(s, "" | "." | ".."))
        {
            return Err(PATH_ERROR.into());
        }
        let (prefix, path) = raw.split_once('/').ok_or(PATH_ERROR)?;
        if top.is_empty() {
            top = prefix.to_owned()
        }
        if top != prefix {
            return Err(PATH_ERROR.into());
        }
        if entry.is_dir() {
            if entry.size() != 0 {
                return Err(INVALID.into());
            }
            continue;
        }
        if path.is_empty() || entry.encrypted() {
            return Err(INVALID.into());
        }
        if entry.size() > MAX_FILE || entry.size() > budget {
            return Err(LIMIT.into());
        }
        let path = path.to_owned();
        let mut hasher = Sha256::new();
        let mut total = 0u64;
        let mut binary = false;
        loop {
            job.check()?;
            let n = entry.read(&mut buffer).map_err(|_| INVALID)?;
            if n == 0 {
                break;
            }
            total += n as u64;
            if total > entry.size() {
                return Err(INVALID.into());
            }
            binary |= buffer[..n].contains(&0);
            hasher.update(&buffer[..n]);
        }
        if total != entry.size() {
            return Err(INVALID.into());
        }
        budget -= total;
        let member = Member {
            index,
            size: total,
            mode: entry
                .unix_mode()
                .map(|m| format!("{m:o}"))
                .unwrap_or_default(),
            link: entry.is_symlink(),
            binary,
            digest: hasher
                .finalize()
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect(),
        };
        if entries.insert(path, member).is_some() {
            return Err(PATH_ERROR.into());
        }
    }
    Ok(Contents { zip, entries })
}

#[derive(Serialize)]
pub(super) struct Delta {
    pub path: String,
    pub kind: &'static str,
    pub before: Option<Member>,
    pub after: Option<Member>,
}

pub(super) fn changes(old: Tree, mut new: Tree) -> Vec<Delta> {
    let mut removed = vec![];
    let mut changed = vec![];
    for (path, before) in old {
        match new.remove(&path) {
            Some(after)
                if before.digest == after.digest
                    && before.mode == after.mode
                    && before.link == after.link => {}
            Some(after) => changed.push(Delta {
                path,
                kind: "modified",
                before: Some(before),
                after: Some(after),
            }),
            None => removed.push(Delta {
                path,
                kind: "removed",
                before: Some(before),
                after: None,
            }),
        }
    }
    removed.extend(changed);
    removed.extend(new.into_iter().map(|(path, after)| Delta {
        path,
        kind: "added",
        before: None,
        after: Some(after),
    }));
    removed
}

fn text(zip: &mut ZipArchive<File>, member: Option<&Member>) -> Result<String, String> {
    let Some(file) = member else {
        return Ok(String::new());
    };
    if file.binary {
        return Err("包含二进制内容，请核对大小和文件摘要".into());
    }
    if file.size > MAX_TEXT {
        return Err("单个文件超过 512 KiB，未展开文本差异".into());
    }
    let mut text = String::new();
    zip.by_index(file.index)
        .map_err(|_| INVALID)?
        .take(MAX_TEXT + 1)
        .read_to_string(&mut text)
        .map_err(|_| "文件无法按 UTF-8 读取，未展开文本差异")?;
    if text.len() as u64 != file.size {
        return Err(INVALID.into());
    }
    if text.lines().count() > 30000 {
        return Err("超过 3 万行，未展开文本差异".into());
    }
    Ok(text)
}

pub(super) fn patch(old: &mut ZipArchive<File>, new: &mut ZipArchive<File>, file: &Delta) -> Value {
    let (before, after) = match (
        text(old, file.before.as_ref()),
        text(new, file.after.as_ref()),
    ) {
        (Ok(a), Ok(b)) => (a, b),
        (Err(error), _) | (_, Err(error)) => return json!({"warning":error}),
    };
    if before == after {
        return json!({"warning":"文件内容相同，仅文件类型、权限或空文件状态变化"});
    }
    let diff = TextDiff::configure()
        .timeout(Duration::from_millis(400))
        .diff_lines(&before, &after);
    let patch = diff.unified_diff().context_radius(3).to_string();
    // Render Unicode direction overrides visibly, including in source comments.
    let mut visible = String::new();
    let mut lines = 0;
    for c in patch.chars() {
        if lines >= 3500 || visible.len() >= 256 * 1024 {
            return json!({"patch":visible,"warning":"差异过长，仅展示前 3,500 行或 256 KiB"});
        }
        if c == '\n' {
            lines += 1
        }
        if bidirectional(c) || c.is_control() && !matches!(c, '\n' | '\t') {
            visible.extend(c.escape_unicode());
        } else {
            visible.push(c)
        }
    }
    json!({"patch":visible})
}
