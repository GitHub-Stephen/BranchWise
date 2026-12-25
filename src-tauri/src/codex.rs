use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    fs::{self, File},
    io::{self, BufRead, BufReader, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    time::Duration,
};
use time::{format_description::well_known::Rfc3339, OffsetDateTime};

#[derive(Default, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct Workspace {
    #[serde(default)]
    pub local_projects: HashMap<String, Project>,
    #[serde(default)]
    pub project_order: Vec<String>,
    #[serde(default)]
    pub thread_project_assignments: HashMap<String, Assignment>,
    #[serde(default)]
    pub projectless_thread_ids: HashSet<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Assignment {
    pub project_kind: String,
    pub project_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    pub name: String,
    pub root_paths: Vec<PathBuf>,
}

pub fn project_path(path: &Path) -> PathBuf {
    dunce::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

fn project_catalog(db: &Connection) -> rusqlite::Result<Workspace> {
    let mut query = db.prepare(
        "SELECT p.id, p.name, r.path FROM projects p
         JOIN project_roots r ON r.project_id = p.id
         ORDER BY p.position, p.id, r.position",
    )?;
    let mut rows = query.query([])?;
    let mut catalog = Workspace::default();
    while let Some(row) = rows.next()? {
        let id: String = row.get(0)?;
        let name: String = row.get(1)?;
        let path = PathBuf::from(row.get::<_, String>(2)?);
        if !path.is_absolute() {
            continue;
        }
        let project = catalog.local_projects.entry(id.clone()).or_insert_with(|| {
            catalog.project_order.push(id);
            Project {
                name,
                root_paths: Vec::new(),
            }
        });
        let path = project_path(&path);
        if !project.root_paths.contains(&path) {
            project.root_paths.push(path);
        }
    }
    Ok(catalog)
}

// The desktop JSON and the SQLite catalog can use different IDs for the same project.
fn with_assignments(mut catalog: Workspace, legacy: Workspace) -> Workspace {
    let mut aliases = HashMap::new();
    for (old_id, old) in &legacy.local_projects {
        let mut candidates = catalog.local_projects.iter().filter(|(_, project)| {
            project
                .root_paths
                .iter()
                .any(|root| old.root_paths.contains(root))
        });
        if let (Some((new_id, _)), None) = (candidates.next(), candidates.next()) {
            aliases.insert(old_id, new_id);
        }
    }
    catalog.projectless_thread_ids = legacy.projectless_thread_ids;
    catalog.thread_project_assignments = legacy.thread_project_assignments;
    for assignment in catalog.thread_project_assignments.values_mut() {
        if let Some(id) = aliases.get(&assignment.project_id) {
            assignment.project_id = (*id).clone();
        }
    }
    catalog
}

pub struct Thread {
    pub id: String,
    pub project_id: Option<String>,
    pub cwd: PathBuf,
    name: String,
    updated: i64,
    log: PathBuf,
}

pub fn read_index(home: &Path) -> (Option<Workspace>, rusqlite::Result<Vec<Thread>>) {
    let mut workspace: Option<Workspace> = fs::read(home.join(".codex-global-state.json"))
        .ok()
        .and_then(|data| serde_json::from_slice(&data).ok());
    if let Some(legacy) = &mut workspace {
        for project in legacy.local_projects.values_mut() {
            project.root_paths.retain(|root| root.is_absolute());
            for root in &mut project.root_paths {
                *root = project_path(root);
            }
        }
    }
    let threads = read_database(home, &mut workspace);
    (workspace, threads)
}

fn read_database(home: &Path, workspace: &mut Option<Workspace>) -> rusqlite::Result<Vec<Thread>> {
    let mut db = Connection::open_with_flags(
        home.join("state_5.sqlite"),
        OpenFlags::SQLITE_OPEN_READ_ONLY,
    )?;
    db.busy_timeout(Duration::from_millis(300))?;
    let tx = db.transaction()?;
    if let Ok(catalog) = project_catalog(&tx) {
        if !catalog.local_projects.is_empty() {
            *workspace = Some(with_assignments(
                catalog,
                workspace.take().unwrap_or_default(),
            ));
        }
    }
    let threads = read_threads(&tx)?;
    tx.commit()?;
    Ok(threads)
}

fn read_threads(db: &Connection) -> rusqlite::Result<Vec<Thread>> {
    let has_project: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM pragma_table_info('threads') WHERE name = 'project_id')",
        [],
        |row| row.get(0),
    )?;
    let project_column = if has_project { "project_id" } else { "NULL" };
    let mut query = db.prepare(&format!(
        "SELECT id, cwd, substr(coalesce(nullif(trim(name), ''), nullif(title, ''), '未命名会话'), 1, 80),
                updated_at, rollout_path, {project_column} FROM threads
         WHERE archived = 0 AND source IN ('vscode', 'cli') AND thread_source = 'user'
         ORDER BY updated_at DESC, id",
    ))?;
    let rows = query.query_map([], |r| {
        Ok(Thread {
            id: r.get(0)?,
            cwd: r.get::<_, String>(1)?.into(),
            name: r.get(2)?,
            updated: r.get(3)?,
            log: r.get::<_, String>(4)?.into(),
            project_id: r.get(5)?,
        })
    })?;
    rows.collect()
}

#[derive(Clone, Copy, Serialize, PartialEq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Stopped,
    Quiet,
    Live,
    Done,
    Unknown,
}

#[derive(Clone, Serialize, Default)]
pub struct Event {
    pub at: i64,
    pub text: String,
}

#[derive(Clone, Serialize)]
pub struct Session {
    pub id: String,
    pub name: String,
    pub status: Status,
    pub at: i64,
    pub recent: bool,
    pub note: Option<Event>,
    pub events: Vec<Event>,
}

#[derive(Default, Clone)]
struct Turn {
    id: String,
    at: i64,
    end: Option<Status>,
    note: Option<Event>,
    events: Vec<Event>,
}

fn short_text(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(160)
        .collect()
}

impl Turn {
    fn status(&self, now: i64) -> Status {
        if let Some(status) = self.end {
            return status;
        }
        if self.id.is_empty() {
            return Status::Unknown;
        }
        if now.saturating_sub(self.at) >= 300 {
            Status::Quiet
        } else {
            Status::Live
        }
    }

    fn apply(&mut self, event: &Value) {
        let p = &event["payload"];
        let Some(id) = p["turn_id"].as_str().filter(|s| !s.is_empty()) else {
            return;
        };
        let Some(at) = event["timestamp"]
            .as_str()
            .and_then(|s| OffsetDateTime::parse(s, &Rfc3339).ok())
        else {
            return;
        };
        let at = at.unix_timestamp();
        let kind = p["type"].as_str().unwrap_or_default();
        if kind == "task_started" {
            *self = Self {
                id: id.into(),
                ..Self::default()
            };
        }
        if self.id != id || self.end.is_some() {
            return;
        }
        let label = match kind {
            "task_started" => "本轮开始",
            "turn_aborted" => {
                self.end = Some(Status::Stopped);
                "本轮已中断"
            }
            "task_complete" => {
                self.end = Some(Status::Done);
                "本轮结束"
            }
            "item_completed" => {
                self.at = at;
                let item = &p["item"];
                match item["type"].as_str().unwrap_or_default() {
                    "AgentMessage"
                        if matches!(
                            item["phase"].as_str(),
                            Some("commentary" | "final_answer")
                        ) =>
                    {
                        let text = item["content"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .filter(|v| v["type"] == "Text")
                            .filter_map(|v| v["text"].as_str())
                            .collect::<Vec<_>>()
                            .join(" ");
                        let text = short_text(&text);
                        if text.is_empty() {
                            return;
                        }
                        self.note = Some(Event {
                            at,
                            text: text.clone(),
                        });
                        self.push(at, &text);
                        return;
                    }
                    "UserMessage" => "收到用户消息",
                    "FileChange" => "文件编辑操作结束",
                    "CommandExecution" if item["exit_code"] == 0 => "命令执行成功",
                    "CommandExecution" => "命令执行结束",
                    "McpToolCall" | "DynamicToolCall" => "工具调用结束",
                    _ => return,
                }
            }
            _ => return,
        };
        self.at = at;
        self.push(at, label);
    }

    fn push(&mut self, at: i64, text: &str) {
        self.events.insert(
            0,
            Event {
                at,
                text: text.into(),
            },
        );
        self.events.truncate(10);
    }
}

#[derive(Default)]
pub struct LogCache(HashMap<String, Cursor>);

#[cfg(unix)]
fn file_identity(_file: &File, meta: &fs::Metadata) -> io::Result<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    Ok((meta.dev(), meta.ino()))
}

#[cfg(windows)]
fn file_identity(file: &File, _meta: &fs::Metadata) -> io::Result<(u64, u64)> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
    };

    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: file owns the handle and info is writable throughout the call.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let index = (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow);
    Ok((u64::from(info.dwVolumeSerialNumber), index))
}

struct Cursor {
    file: (u64, u64),
    offset: u64,
    last_record: Vec<u8>,
    turn: Turn,
}

impl Cursor {
    // A truncated file may already have grown past the old offset before the next poll.
    fn matches(&self, file: &mut File) -> io::Result<bool> {
        let mut suffix = vec![0; self.last_record.len()];
        file.seek(SeekFrom::Start(self.offset - suffix.len() as u64))?;
        file.read_exact(&mut suffix)?;
        Ok(suffix == self.last_record)
    }
}

impl LogCache {
    pub fn retain(&mut self, ids: &HashSet<String>) {
        self.0.retain(|id, _| ids.contains(id));
    }

    pub fn session(&mut self, base: &Path, thread: Thread, now: i64) -> Session {
        let turn = self.read(base, &thread).unwrap_or_default();
        let status = turn.status(now);
        let at = if turn.at == 0 {
            thread.updated
        } else {
            turn.at
        };
        Session {
            id: thread.id,
            name: short_text(&thread.name),
            at,
            status,
            recent: now.saturating_sub(at) <= 86400
                || matches!(status, Status::Live | Status::Quiet),
            note: turn.note,
            events: turn.events,
        }
    }

    fn read(&mut self, base: &Path, thread: &Thread) -> io::Result<Turn> {
        let path = thread.log.canonicalize()?;
        if !path.starts_with(base)
            || path.extension().is_none_or(|s| s != "jsonl")
            || !path.is_file()
        {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let mut file = File::open(path)?;
        let meta = file.metadata()?;
        let key = file_identity(&file, &meta)?;
        // Only commit an offset after consuming complete records for this file identity.
        let mut cursor = match self.0.remove(&thread.id) {
            Some(c) if c.file == key && c.offset <= meta.len() && c.matches(&mut file)? => c,
            _ => {
                let mut line = String::new();
                BufReader::new((&file).take(1024 * 1024)).read_line(&mut line)?;
                let header: Value = serde_json::from_str(&line)?;
                if header["type"] != "session_meta"
                    || header["payload"]["id"] != thread.id
                    || !line.ends_with('\n')
                {
                    return Err(io::ErrorKind::InvalidData.into());
                }
                let offset = latest_turn_offset(&mut file, line.len() as u64, meta.len())?;
                Cursor {
                    file: key,
                    offset,
                    last_record: Vec::new(),
                    turn: Turn::default(),
                }
            }
        };
        if cursor.offset < meta.len() {
            file.seek(SeekFrom::Start(cursor.offset))?;
            let mut reader = BufReader::new(file.take(meta.len() - cursor.offset));
            let mut line = Vec::new();
            loop {
                line.clear();
                let n = reader.read_until(b'\n', &mut line)?;
                if line.last() != Some(&b'\n') {
                    break;
                }
                cursor.offset += n as u64;
                cursor.last_record.clear();
                cursor
                    .last_record
                    .extend_from_slice(&line[n.saturating_sub(128)..]);
                let Ok(event) = serde_json::from_slice::<Value>(&line) else {
                    cursor.turn = Turn::default();
                    continue;
                };
                if event["type"] == "event_msg" {
                    cursor.turn.apply(&event);
                }
            }
        }
        let turn = cursor.turn.clone();
        self.0.insert(thread.id.clone(), cursor);
        Ok(turn)
    }
}

// Walk backwards in blocks. The first partial line is checked with the preceding block.
fn latest_turn_offset(file: &mut File, start: u64, mut end: u64) -> io::Result<u64> {
    let mut tail = Vec::new();
    while end > start {
        let pos = end.saturating_sub(128 * 1024).max(start);
        let mut block = vec![0; (end - pos) as usize];
        file.seek(SeekFrom::Start(pos))?;
        file.read_exact(&mut block)?;
        block.append(&mut tail);
        let mut right = block.len();
        for line in block.split_inclusive(|b| *b == b'\n').rev() {
            right -= line.len();
            if right == 0 && pos > start {
                break;
            }
            if line.ends_with(b"\n") && line.windows(12).any(|w| w == b"task_started") {
                if let Ok(event) = serde_json::from_slice::<Value>(line) {
                    if event["type"] == "event_msg" && event["payload"]["type"] == "task_started" {
                        return Ok(pos + right as u64);
                    }
                }
            }
        }
        tail = block[..block
            .iter()
            .position(|b| *b == b'\n')
            .map_or(block.len(), |i| i + 1)]
            .to_vec();
        end = pos;
    }
    Ok(start)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn quiet_boundary_and_public_progress_only() {
        let mut turn = Turn::default();
        let mut msg = json!({"timestamp":"2025-01-01T00:00:00Z","payload":{"turn_id":"first","type":"task_started"}});
        turn.apply(&msg);
        assert_eq!(turn.status(turn.at + 299), Status::Live);
        assert_eq!(turn.status(turn.at + 300), Status::Quiet);
        msg["payload"]["type"] = json!("item_completed");
        msg["payload"]["item"] = json!({"type":"AgentMessage","phase":"commentary","content":[{"type":"Text","text":"正在测试"}]});
        turn.apply(&msg);
        assert_eq!(turn.note.as_ref().unwrap().text, "正在测试");
        msg["payload"]["item"] =
            json!({"type":"CommandExecution","command":"private","aggregated_output":"private"});
        turn.apply(&msg);
        assert!(!serde_json::to_string(&turn.events)
            .unwrap()
            .contains("private"));
        msg["payload"] = json!({"turn_id":"second","type":"task_started"});
        turn.apply(&msg);
        assert!(turn.note.is_none());
        assert_eq!(turn.events.len(), 1);
    }
}
