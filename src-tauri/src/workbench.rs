use crate::{
    codex::{self, LogCache, Session, Status, Workspace},
    git::{self, Tree},
};
use serde::Serialize;
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub sampled_at: i64,
    pub projects: Vec<Project>,
    pub unassigned: Vec<Session>,
    pub warnings: Vec<String>,
    pub index_available: bool,
}

#[derive(Serialize)]
pub struct Project {
    id: String,
    pub name: String,
    #[serde(skip)]
    roots: Vec<PathBuf>,
    pub rows: Vec<Row>,
}

#[derive(Serialize)]
pub struct Row {
    pub id: String,
    repo: String,
    pub branch: Option<String>,
    available: bool,
    pub sessions: Vec<Session>,
}

impl Row {
    fn rank(&self) -> (bool, u8, std::cmp::Reverse<i64>) {
        self.sessions
            .first()
            .map(rank)
            .unwrap_or((true, 5, std::cmp::Reverse(0)))
    }
}
fn rank(s: &Session) -> (bool, u8, std::cmp::Reverse<i64>) {
    let priority = match s.status {
        Status::Stopped => 0,
        Status::Quiet => 1,
        Status::Live => 2,
        Status::Done => 3,
        Status::Unknown => 4,
    };
    (!s.recent, priority, std::cmp::Reverse(s.at))
}

#[derive(Default)]
pub struct Monitor {
    manual: Vec<PathBuf>,
    workspace: Workspace,
    logs: LogCache,
    trees: HashMap<String, Tree>,
    owners: HashMap<PathBuf, String>,
    threads: HashSet<String>,
}

fn project_roots(ws: &Workspace, manual: &[PathBuf]) -> Vec<Project> {
    let mut ids = ws.project_order.clone();
    for id in ws.local_projects.keys() {
        if !ids.contains(id) {
            ids.push(id.clone());
        }
    }
    let mut result = Vec::new();
    for id in ids {
        let Some(p) = ws.local_projects.get(&id) else {
            continue;
        };
        result.push(Project {
            id,
            name: p.name.clone(),
            roots: p.root_paths.clone(),
            rows: vec![],
        });
    }
    for path in manual {
        if result.iter().any(|p| p.roots.contains(path)) {
            continue;
        }
        result.push(Project {
            id: format!("local:{}", path.display()),
            name: git::label(path),
            roots: vec![path.clone()],
            rows: vec![],
        });
    }
    result
}

fn repositories(root: &Path) -> std::io::Result<Vec<PathBuf>> {
    if root.join(".git").exists() {
        return Ok(vec![root.to_owned()]);
    }
    let mut paths = Vec::new();
    for child in fs::read_dir(root)? {
        let child = child?;
        if child.file_type()?.is_dir() && child.path().join(".git").exists() {
            paths.push(child.path());
        }
    }
    paths.sort();
    Ok(paths)
}

fn discover(projects: &mut [Project], warnings: &mut Vec<String>) -> HashMap<String, Tree> {
    let mut trees = HashMap::new();
    let mut seen = HashSet::new();
    for project in projects {
        project.rows.push(Row {
            id: format!("project:{}", project.id),
            repo: "项目会话".into(),
            branch: None,
            available: false,
            sessions: vec![],
        });
        for root in &project.roots {
            let Ok(dirs) = repositories(root) else {
                warnings.push(format!("{} · 项目目录不可读", project.name));
                continue;
            };
            for dir in dirs {
                let (common, _) = match git::identity(&dir) {
                    Ok(value) => value,
                    Err(e) => {
                        warnings.push(format!("{} · {e}", git::label(&dir)));
                        continue;
                    }
                };
                if seen.contains(&common) {
                    continue;
                }
                match git::list(&dir, &common) {
                    Ok(list) => {
                        seen.insert(common);
                        for tree in list {
                            let id = tree.root.to_string_lossy().into_owned();
                            project.rows.push(Row {
                                id: id.clone(),
                                repo: tree.repo.clone(),
                                branch: Some(tree.branch.clone()),
                                available: tree.available,
                                sessions: vec![],
                            });
                            trees.insert(id, tree);
                        }
                    }
                    Err(e) => warnings.push(format!("{} · {e}", git::label(&dir))),
                }
            }
        }
    }
    trees
}

// The project may be a multi-repo parent. Only a matching checkout owns Git changes.
fn locate(projects: &[Project], cwd: &Path, assigned: Option<&str>) -> Option<(usize, usize)> {
    let mut best = None;
    let mut depth = 0;
    for (i, p) in projects.iter().enumerate() {
        if assigned.is_some_and(|id| id != p.id) {
            continue;
        }
        let checkout = p
            .rows
            .iter()
            .enumerate()
            .skip(1)
            .filter(|(_, r)| cwd.starts_with(&r.id))
            .max_by_key(|(_, r)| Path::new(&r.id).components().count());
        let row = checkout.map_or(0, |(j, _)| j);
        if assigned.is_some() {
            return Some((i, row));
        }
        let score = if let Some((_, r)) = checkout {
            Path::new(&r.id).components().count()
        } else {
            p.roots
                .iter()
                .filter(|r| cwd.starts_with(r))
                .map(|r| r.components().count())
                .max()
                .unwrap_or(0)
        };
        if score > depth {
            best = Some((i, row));
            depth = score;
        } else if score == depth {
            best = None;
        }
    }
    best
}

impl Monitor {
    pub fn add(&mut self, root: PathBuf) -> String {
        if let Some(owner) = self.owners.get(&root) {
            return owner.clone();
        }
        if !self.manual.contains(&root) {
            self.manual.push(root.clone());
        }
        format!("local:{}", root.display())
    }
    pub fn tree(&self, id: &str) -> Result<Tree, String> {
        self.trees
            .get(id)
            .cloned()
            .ok_or_else(|| "工作树已失效，请刷新".into())
    }
    pub fn link(&self, id: &str) -> Result<String, String> {
        if self.threads.contains(id)
            && !id.is_empty()
            && id.bytes().all(|c| c.is_ascii_hexdigit() || c == b'-')
        {
            Ok(format!("codex://threads/{id}"))
        } else {
            Err("会话已失效，请刷新".into())
        }
    }
    pub fn snapshot(&mut self, home: &Path) -> Snapshot {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64;
        let mut warnings = Vec::new();
        let (workspace, index) = codex::read_index(home);
        if let Some(ws) = workspace {
            if index.is_ok() || self.workspace.local_projects.is_empty() {
                self.workspace = ws;
            }
        } else {
            warnings.push("Codex 项目清单不可读，可手动选择目录".into());
        }
        let ws = &self.workspace;
        let mut projects = project_roots(ws, &self.manual);
        let trees = discover(&mut projects, &mut warnings);
        self.owners.clear();
        for project in &projects {
            for row in &project.rows {
                if row.branch.is_some() {
                    self.owners
                        .insert(PathBuf::from(&row.id), project.id.clone());
                }
            }
            for root in &project.roots {
                self.owners
                    .entry(root.clone())
                    .or_insert_with(|| project.id.clone());
            }
        }
        let logs = home
            .join("sessions")
            .canonicalize()
            .unwrap_or_else(|_| home.join("sessions"));
        let index_available = index.is_ok();
        let mut active = HashSet::new();
        let mut unassigned = Vec::new();
        if let Ok(threads) = index {
            for thread in threads {
                let assignment = ws.thread_project_assignments.get(&thread.id);
                if assignment.is_some_and(|a| a.project_kind != "local") {
                    continue;
                }
                let cwd = codex::project_path(&thread.cwd);
                let assigned = thread
                    .project_id
                    .as_deref()
                    .filter(|id| ws.local_projects.contains_key(*id))
                    .or_else(|| {
                        assignment
                            .map(|a| a.project_id.as_str())
                            .filter(|id| ws.local_projects.contains_key(*id))
                    });
                let location = if ws.projectless_thread_ids.contains(&thread.id) {
                    None
                } else {
                    locate(&projects, &cwd, assigned)
                };
                active.insert(thread.id.clone());
                let session = self.logs.session(&logs, thread, now);
                if let Some((i, j)) = location {
                    projects[i].rows[j].sessions.push(session);
                } else if session.recent {
                    unassigned.push(session);
                }
            }
            self.logs.retain(&active);
        } else {
            warnings.push("Codex 会话索引不可读，当前仅展示工作树".into());
        }
        self.threads = unassigned.iter().map(|s| s.id.clone()).collect();
        for p in &mut projects {
            p.rows
                .retain(|row| row.branch.is_some() || !row.sessions.is_empty());
            for row in &mut p.rows {
                row.sessions.sort_by_key(rank);
                let recent = row.sessions.iter().take_while(|s| s.recent).count();
                row.sessions.truncate(recent.max(1));
                self.threads
                    .extend(row.sessions.iter().map(|s| s.id.clone()));
            }
            p.rows.sort_by_key(Row::rank);
        }
        self.trees = trees;
        Snapshot {
            sampled_at: now,
            projects,
            unassigned,
            warnings,
            index_available,
        }
    }
}
