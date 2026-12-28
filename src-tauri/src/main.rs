#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod codex;
mod git;
mod workbench;

use std::{path::PathBuf, sync::Mutex};
use tauri::{AppHandle, Manager};
use tauri_plugin_dialog::DialogExt;
use workbench::{Monitor, Snapshot};

fn monitor(app: &AppHandle) -> Result<std::sync::MutexGuard<'_, Monitor>, String> {
    app.state::<Mutex<Monitor>>()
        .inner()
        .lock()
        .map_err(|_| "采集状态不可用，请重新启动".into())
}

fn codex_home() -> Result<PathBuf, String> {
    std::env::var_os("CODEX_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::home_dir().map(|p| p.join(".codex")))
        .ok_or_else(|| "无法定位本地 Codex 目录".into())
}

#[tauri::command]
async fn workbench_snapshot(app: AppHandle) -> Result<Snapshot, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let home = codex_home()?;
        Ok(monitor(&app)?.snapshot(&home))
    })
    .await
    .map_err(|_| "采集工作台失败")?
}

#[tauri::command]
async fn choose_project(app: AppHandle) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let Some(folder) = app.dialog().file().blocking_pick_folder() else {
            return Ok(None);
        };
        let path = folder.into_path().map_err(|_| "请选择本机目录")?;
        let root = dunce::canonicalize(path).map_err(|_| "目录不可用")?;
        if !root.is_dir() {
            return Err("请选择目录".into());
        }
        Ok(Some(monitor(&app)?.add(root)))
    })
    .await
    .map_err(|_| "无法打开目录选择器")?
}

#[tauri::command]
async fn git_changes(app: AppHandle, tree_id: String) -> Result<Vec<git::Change>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let tree = monitor(&app)?.tree(&tree_id)?;
        tree.changes()
    })
    .await
    .map_err(|_| "读取变更失败")?
}

#[cfg(not(windows))]
fn open(target: impl AsRef<std::ffi::OsStr>) -> Result<(), String> {
    if std::process::Command::new("/usr/bin/open")
        .arg(target)
        .status()
        .is_ok_and(|s| s.success())
    {
        Ok(())
    } else {
        Err("系统无法打开目标，请检查应用或目录是否可用".into())
    }
}

#[cfg(windows)]
fn open(target: impl AsRef<std::ffi::OsStr>) -> Result<(), String> {
    use std::{os::windows::ffi::OsStrExt, ptr::null};
    use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};

    let target: Vec<u16> = target.as_ref().encode_wide().chain([0]).collect();
    // SAFETY: the validated directory or Codex URI stays NUL-terminated for the call.
    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            null(),
            target.as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        )
    };
    if result as isize <= 32 {
        return Err("系统无法打开目标，请检查应用或目录是否可用".into());
    }
    Ok(())
}

#[tauri::command]
async fn open_releases() -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(|| {
        open("https://github.com/GitHub-Stephen/BranchWise/releases/latest")
    })
    .await
    .map_err(|_| "打开下载页失败")?
}

#[tauri::command]
async fn open_thread(app: AppHandle, thread_id: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let link = monitor(&app)?.link(&thread_id)?;
        open(link)
    })
    .await
    .map_err(|_| "打开会话失败")?
}

#[tauri::command]
async fn open_worktree(app: AppHandle, tree_id: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let tree = monitor(&app)?.tree(&tree_id)?;
        tree.validate()?;
        open(tree.root)
    })
    .await
    .map_err(|_| "打开工作树失败")?
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(Mutex::new(Monitor::default()))
        .invoke_handler(tauri::generate_handler![
            workbench_snapshot,
            choose_project,
            git_changes,
            open_releases,
            open_thread,
            open_worktree
        ])
        .run(tauri::generate_context!())
        .expect("无法启动 BranchWise");
}

#[cfg(test)]
mod tests;
