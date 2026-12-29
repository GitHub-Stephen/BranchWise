use super::*;
use crate::codex::Status;
use rusqlite::Connection;
use serde_json::json;
use std::{
    fs,
    io::Write,
    path::Path,
    process::Command,
    time::{SystemTime, UNIX_EPOCH},
};

fn git(dir: &Path, args: &[&str]) {
    let result = Command::new("git")
        .current_dir(dir)
        .args([
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
}

fn event(kind: &str, turn: &str) -> String {
    json!({"type":"event_msg","timestamp":"2025-04-02T06:00:00Z","payload":{"type":kind,"turn_id":turn}}).to_string()
}

#[test]
fn checkout_and_session_lifecycle() {
    let tmp = tempfile::tempdir().unwrap();
    let home = dunce::canonicalize(tmp.path()).unwrap();
    let parent = home.join("项目 A");
    let repo = parent.join("app");
    let external = home.join("外部 tree");
    fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-b", "main"]);
    fs::write(repo.join("base"), "a\n").unwrap();
    git(&repo, &["add", "base"]);
    git(&repo, &["commit", "-m", "init"]);
    git(&repo, &["branch", "unused"]);
    git(
        &repo,
        &["worktree", "add", "--detach", external.to_str().unwrap()],
    );
    fs::create_dir(external.join("src")).unwrap();
    let base = home.join("sessions");
    fs::create_dir(&base).unwrap();
    fs::write(
        home.join(".codex-global-state.json"),
        json!({"local-projects":{"a":{"name":"项目","rootPaths":[parent]}}}).to_string(),
    )
    .unwrap();
    let db = Connection::open(home.join("state_5.sqlite")).unwrap();
    db.execute_batch("CREATE TABLE threads (id TEXT,cwd TEXT,name TEXT,title TEXT,updated_at INTEGER,rollout_path TEXT,archived INTEGER,source TEXT,thread_source TEXT);").unwrap();
    let log = base.join("a.jsonl");
    for (id, path) in [
        ("a", external.join("src")),
        ("b", parent.clone()),
        ("c", home.join("项目 AB")),
    ] {
        db.execute(
            "INSERT INTO threads VALUES (?1,?2,'任务','',1,?3,0,'vscode','user')",
            [id, path.to_str().unwrap(), log.to_str().unwrap()],
        )
        .unwrap();
    }
    let header = json!({"type":"session_meta","payload":{"id":"a"}});
    let mut writer = fs::File::create(&log).unwrap();
    writeln!(writer, "{header}\n{}", event("task_started", "t")).unwrap();
    writeln!(
        writer,
        "{}",
        json!({"type":"response_item","data":"a".repeat(150000)})
    )
    .unwrap();
    write!(writer, "{}", event("task_complete", "t")).unwrap();
    let mut monitor = Monitor::default();
    let first = monitor.snapshot(&home);
    assert_eq!(monitor.add(external.clone()), "a");
    assert_eq!(monitor.add(repo.clone()), "a");
    assert_eq!(monitor.snapshot(&home).projects.len(), 1);
    let rows = &first.projects[0].rows;
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0].sessions[0].status, Status::Quiet);
    assert_eq!(rows[1].sessions[0].status, Status::Unknown);
    assert_eq!(monitor.link("a").unwrap(), "codex://threads/a");
    assert!(monitor.link("c").is_err());
    assert!(monitor.tree("/tmp").is_err());
    let tree = monitor.tree(external.to_str().unwrap()).unwrap();
    assert!(tree.branch.starts_with("detached"));
    fs::write(external.join("base"), "b\n").unwrap();
    fs::write(external.join("src/new file"), "text").unwrap();
    let changes = tree.changes().unwrap();
    assert_eq!(changes.len(), 2);
    assert_eq!(changes[0].added, Some(1));
    assert_eq!(changes[1].path, "src/new file");
    writeln!(writer).unwrap();
    let state = |m: &mut Monitor| {
        m.snapshot(&home).projects[0]
            .rows
            .iter()
            .flat_map(|r| &r.sessions)
            .find(|s| s.id == "a")
            .unwrap()
            .status
    };
    assert_eq!(state(&mut monitor), Status::Done);
    writeln!(
        writer,
        "{}\n{}",
        event("task_started", "u"),
        event("task_complete", "t")
    )
    .unwrap();
    assert_eq!(state(&mut monitor), Status::Quiet);
    writeln!(writer, "{}", event("turn_aborted", "u")).unwrap();
    assert_eq!(state(&mut monitor), Status::Stopped);
    drop(writer);
    fs::remove_file(&log).unwrap();
    assert_eq!(state(&mut monitor), Status::Unknown);
    let outside = home.join("outside.jsonl");
    fs::write(
        &outside,
        format!("{header}\n{}\n", event("task_started", "other")),
    )
    .unwrap();
    db.execute(
        "UPDATE threads SET rollout_path=?1 WHERE id='a'",
        [outside.to_str().unwrap()],
    )
    .unwrap();
    assert_eq!(state(&mut monitor), Status::Unknown);
    db.execute(
        "UPDATE threads SET rollout_path=?1 WHERE id='a'",
        [log.to_str().unwrap()],
    )
    .unwrap();
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&outside, &log).unwrap();
        assert_eq!(state(&mut monitor), Status::Unknown);
        fs::remove_file(&log).unwrap();
    }
    fs::rename(&outside, &log).unwrap();
    assert_eq!(state(&mut monitor), Status::Quiet);
    git(
        &repo,
        &["worktree", "remove", "--force", external.to_str().unwrap()],
    );
    assert!(tree.validate().is_err());
    assert_eq!(monitor.snapshot(&home).projects[0].rows.len(), 2);
}

#[test]
fn sqlite_catalog_discovers_new_projects_and_preserves_legacy_assignments() {
    let temp = tempfile::tempdir().unwrap();
    let home = dunce::canonicalize(temp.path()).unwrap();
    let first = home.join("BranchWise");
    let second = home.join("another");
    fs::create_dir(&first).unwrap();
    fs::create_dir(&second).unwrap();
    git(&first, &["init", "-b", "dev"]);
    let json_path = home.join(".codex-global-state.json");
    fs::write(
        &json_path,
        json!({
            "local-projects":{"legacy":{"name":"旧名","rootPaths":[second]}},
            "thread-project-assignments":{"b":{"projectKind":"local","projectId":"legacy"}}
        })
        .to_string(),
    )
    .unwrap();
    let db = Connection::open(home.join("state_5.sqlite")).unwrap();
    db.execute_batch(
        "
        CREATE TABLE projects (id TEXT, name TEXT, position INTEGER);
        CREATE TABLE project_roots (project_id TEXT, path TEXT, position INTEGER);
        CREATE TABLE threads (id TEXT, cwd TEXT, name TEXT, title TEXT, updated_at INTEGER,
            rollout_path TEXT, archived INTEGER, source TEXT, thread_source TEXT, project_id TEXT);
        INSERT INTO projects VALUES ('old','另一个项目',1),('new','枝晓',0);
    ",
    )
    .unwrap();
    db.execute(
        "INSERT INTO project_roots VALUES ('old',?1,0),('new',?2,0)",
        [second.to_str().unwrap(), first.to_str().unwrap()],
    )
    .unwrap();
    db.execute(
        "INSERT INTO threads VALUES
        ('a',?1,'当前会话','',unixepoch(),'missing',0,'vscode','user',NULL),
        ('b',?1,'已分组会话','',unixepoch(),'missing',0,'vscode','user',NULL),
        ('c',?1,'显式归属','',unixepoch(),'missing',0,'vscode','user','old')",
        [first.to_str().unwrap()],
    )
    .unwrap();
    let mut monitor = Monitor::default();
    let result = monitor.snapshot(&home);
    assert_eq!(result.projects.len(), 2);
    let project = &result.projects[0];
    assert_eq!(project.name, "枝晓");
    assert_eq!(project.rows.len(), 1);
    let row = &project.rows[0];
    assert_eq!(row.branch.as_deref(), Some("dev"));
    assert_eq!(row.sessions.len(), 1);
    assert_eq!(row.sessions[0].id, "a");
    assert!(row.sessions[0].recent);
    assert_eq!(result.projects[1].name, "另一个项目");
    assert_eq!(result.projects[1].rows[0].sessions.len(), 2);
    fs::remove_file(json_path).unwrap();
    let result = Monitor::default().snapshot(&home);
    assert_eq!(result.projects[0].name, "枝晓");
    assert_eq!(result.projects[1].rows[0].sessions[0].id, "c");
}

#[test]
fn unassigned_sessions_follow_activity_and_move_into_added_projects() {
    let temp = tempfile::tempdir().unwrap();
    let home = dunce::canonicalize(temp.path()).unwrap();
    let cwd = home.join("independent");
    let logs = home.join("sessions");
    fs::create_dir(&cwd).unwrap();
    fs::create_dir(&logs).unwrap();
    fs::write(
        home.join(".codex-global-state.json"),
        json!({
            "projectless-thread-ids":["b"],
            "thread-project-assignments":{"d":{"projectKind":"remote","projectId":"external"}}
        })
        .to_string(),
    )
    .unwrap();
    let db = Connection::open(home.join("state_5.sqlite")).unwrap();
    db.execute_batch(
        "CREATE TABLE threads (id TEXT,cwd TEXT,name TEXT,title TEXT,updated_at INTEGER,
            rollout_path TEXT,archived INTEGER,source TEXT,thread_source TEXT,project_id TEXT);",
    )
    .unwrap();
    let log = logs.join("a.jsonl");
    db.execute(
        "INSERT INTO threads VALUES
        ('a',?1,'对话','',1,?2,0,'vscode','user',NULL),
        ('b',?1,'独立','',unixepoch(),'missing',0,'cli','user',NULL),
        ('c',?1,'历史','',1,'missing',0,'vscode','user',NULL),
        ('d',?1,'远程','',unixepoch(),'missing',0,'vscode','user',NULL),
        ('e',?1,'归档','',unixepoch(),'missing',1,'vscode','user',NULL)",
        [cwd.to_str().unwrap(), log.to_str().unwrap()],
    )
    .unwrap();
    let mut writer = fs::File::create(&log).unwrap();
    let header = json!({"type":"session_meta","payload":{"id":"a"}});
    writeln!(writer, "{header}\n{}", event("task_started", "old")).unwrap();
    let mut monitor = Monitor::default();
    let first = monitor.snapshot(&home);
    assert!(first.projects.is_empty());
    assert_eq!(first.unassigned.len(), 2);
    assert!(first
        .unassigned
        .iter()
        .any(|s| s.id == "a" && s.status == Status::Quiet));
    assert_eq!(monitor.link("a").unwrap(), "codex://threads/a");
    assert!(monitor.tree(cwd.to_str().unwrap()).is_err());
    writeln!(writer, "{}", event("task_complete", "old")).unwrap();
    assert_eq!(monitor.snapshot(&home).unassigned.len(), 1);
    assert!(monitor.link("a").is_err());

    let now: String = db
        .query_row("SELECT strftime('%Y-%m-%dT%H:%M:%SZ','now')", [], |row| {
            row.get(0)
        })
        .unwrap();
    let started = json!({"type":"event_msg","timestamp":now,"payload":{"type":"task_started","turn_id":"new"}});
    writeln!(writer, "{started}").unwrap();
    let running = monitor.snapshot(&home);
    assert!(running
        .unassigned
        .iter()
        .any(|s| s.id == "a" && s.status == Status::Live));
    monitor.add(cwd);
    let moved = monitor.snapshot(&home);
    assert_eq!(moved.unassigned.len(), 1);
    assert_eq!(moved.unassigned[0].id, "b");
    assert_eq!(moved.projects[0].rows[0].sessions.len(), 1);
    assert_eq!(moved.projects[0].rows[0].sessions[0].id, "a");
}

#[test]
#[ignore = "requires this repository to be a local Codex project with an existing session"]
fn local_snapshot() {
    let home = codex_home().unwrap();
    let mut monitor = Monitor::default();
    let current = std::env::current_dir()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf();
    for _ in 0..2 {
        let start = std::time::Instant::now();
        let data = monitor.snapshot(&home);
        let rows: Vec<_> = data.projects.iter().flat_map(|p| &p.rows).collect();
        let sessions: Vec<_> = rows
            .iter()
            .flat_map(|r| &r.sessions)
            .chain(&data.unassigned)
            .collect();
        let known = sessions
            .iter()
            .filter(|s| s.status != Status::Unknown)
            .count();
        println!(
            "projects={} rows={} sessions={} recognized={} warnings={} elapsed={:?}",
            data.projects.len(),
            rows.len(),
            sessions.len(),
            known,
            data.warnings.len(),
            start.elapsed()
        );
        assert!(data.index_available && known > 0);
        let matches: Vec<_> = data
            .projects
            .iter()
            .flat_map(|project| project.rows.iter().map(move |row| (&project.name, row)))
            .filter(|(_, row)| Path::new(&row.id) == current)
            .collect();
        assert_eq!(
            matches.len(),
            1,
            "current repository should be discovered exactly once without adding it manually"
        );
        let (name, row) = matches[0];
        println!(
            "discovered project={} branch={} sessions={} recent={}",
            name,
            row.branch.as_deref().unwrap(),
            row.sessions.len(),
            row.sessions.first().is_some_and(|s| s.recent)
        );
        assert!(!row.sessions.is_empty());
        assert!(
            data.sampled_at
                <= SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap()
                    .as_secs() as i64
        );
        monitor
            .tree(current.to_str().unwrap())
            .unwrap()
            .changes()
            .unwrap();
    }
}
