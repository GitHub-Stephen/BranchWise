use serde::Serialize;
use std::{
    collections::HashMap,
    fs,
    io::Read,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::Duration,
};
use wait_timeout::ChildExt;

#[derive(Debug, Clone)]
pub struct Tree {
    pub root: PathBuf,
    pub common: PathBuf,
    pub repo: String,
    pub branch: String,
    pub available: bool,
}

#[derive(Serialize, Debug)]
pub struct Change {
    pub path: String,
    pub status: String,
    pub added: Option<u64>,
    pub removed: Option<u64>,
}

fn git(dir: &Path, args: &[&str]) -> Result<Vec<u8>, String> {
    let mut cmd = Command::new("git");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    for name in [
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_INDEX_FILE",
        "GIT_COMMON_DIR",
    ] {
        cmd.env_remove(name);
    }
    let mut child = cmd
        .current_dir(dir)
        .args([
            "--no-optional-locks",
            "-c",
            "core.fsmonitor=false",
            "-c",
            "core.hooksPath=/dev/null",
        ])
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_NO_LAZY_FETCH", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "无法启动 Git，请检查 Git 安装与目录权限")?;
    let output = child.stdout.take().ok_or("无法读取 Git 输出")?;
    let reader = thread::spawn(move || {
        let mut bytes = Vec::new();
        output.take(16 * 1024 * 1024).read_to_end(&mut bytes)?;
        Ok::<_, std::io::Error>(bytes)
    });
    match child.wait_timeout(Duration::from_secs(4)) {
        Ok(Some(status)) if status.success() => {}
        Ok(Some(_)) => return Err("Git 读取失败，请检查仓库和访问权限".into()),
        _ => {
            let _ = child.kill();
            let _ = child.wait();
            return Err("Git 读取超时".into());
        }
    }
    let bytes = reader
        .join()
        .ok()
        .and_then(Result::ok)
        .ok_or("Git 输出不可用")?;
    if bytes.len() == 16 * 1024 * 1024 {
        return Err("Git 变更过多，无法完整显示".into());
    }
    Ok(bytes)
}

pub fn identity(dir: &Path) -> Result<(PathBuf, PathBuf), String> {
    let raw = git(
        dir,
        &[
            "rev-parse",
            "--path-format=absolute",
            "--git-common-dir",
            "--show-toplevel",
        ],
    )?;
    let output = String::from_utf8(raw).map_err(|_| "仓库路径编码无效")?;
    let mut paths = output.lines();
    let mut next =
        || dunce::canonicalize(paths.next().unwrap_or_default()).map_err(|_| "仓库路径不可用");
    Ok((next()?, next()?))
}

pub fn list(dir: &Path, common: &Path) -> Result<Vec<Tree>, String> {
    let bytes = git(dir, &["worktree", "list", "--porcelain", "-z"])?;
    let output = String::from_utf8(bytes).map_err(|_| "工作树路径编码无效")?;
    let mut repo = String::new();
    let mut trees = Vec::new();
    for record in output.split("\0\0") {
        let mut fields = record.split('\0');
        let Some(path) = fields.next().and_then(|s| s.strip_prefix("worktree ")) else {
            continue;
        };
        let path = Path::new(path);
        if repo.is_empty() {
            repo = label(path);
        }
        let mut branch = None;
        let mut head = String::new();
        let mut bare = false;
        for field in fields {
            if let Some(name) = field.strip_prefix("branch refs/heads/") {
                branch = Some(name.to_owned());
            }
            if let Some(hash) = field.strip_prefix("HEAD ") {
                head = hash.chars().take(7).collect();
            }
            if field == "bare" {
                bare = true;
            }
        }
        if bare || matches!(path.try_exists(), Ok(false)) {
            continue;
        }
        let root = dunce::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        let available = root.join(".git").exists() && fs::read_dir(&root).is_ok();
        trees.push(Tree {
            root,
            common: common.to_path_buf(),
            repo: repo.clone(),
            available,
            branch: branch.unwrap_or_else(|| format!("detached @ {head}")),
        });
    }
    Ok(trees)
}

pub fn label(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

impl Tree {
    pub fn validate(&self) -> Result<(), String> {
        let (common, root) = identity(&self.root)?;
        if common != self.common || root != self.root {
            return Err("工作树已变化，请刷新后重试".into());
        }
        Ok(())
    }

    pub fn changes(&self) -> Result<Vec<Change>, String> {
        self.validate()?;
        let status = git(
            &self.root,
            &[
                "status",
                "--porcelain=v1",
                "-z",
                "-uall",
                "--ignore-submodules=all",
            ],
        )?;
        if status.is_empty() {
            return Ok(Vec::new());
        }
        let diff = git(
            &self.root,
            &[
                "diff",
                "--no-ext-diff",
                "--no-textconv",
                "--ignore-submodules=all",
                "--numstat",
                "-z",
                "HEAD",
                "--",
            ],
        );
        Ok(parse_changes(&status, &diff.unwrap_or_default()))
    }
}

fn parse_changes(status: &[u8], diff: &[u8]) -> Vec<Change> {
    let mut stats = HashMap::new();
    let diff = String::from_utf8_lossy(diff);
    let mut fields = diff.split_terminator('\0');
    while let Some(record) = fields.next() {
        let mut parts = record.splitn(3, '\t');
        let added = parts.next().and_then(|v| v.parse().ok());
        let removed = parts.next().and_then(|v| v.parse().ok());
        let Some(mut path) = parts.next() else {
            continue;
        };
        if path.is_empty() {
            fields.next();
            let Some(new_path) = fields.next() else { break };
            path = new_path;
        }
        stats.insert(path, (added, removed));
    }
    let text = String::from_utf8_lossy(status);
    let mut files = Vec::new();
    let mut entries = text.split_terminator('\0');
    while let Some(record) = entries.next() {
        let Some(path) = record.get(3..) else {
            continue;
        };
        let status = record[..2].trim();
        if status.contains(['R', 'C']) {
            entries.next();
        }
        let (added, removed) = stats.get(path).copied().unwrap_or_default();
        files.push(Change {
            path: path.into(),
            status: status.into(),
            added,
            removed,
        });
    }
    files
}
