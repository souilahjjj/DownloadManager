mod engine;

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{atomic::{AtomicU64, Ordering}, Arc, Mutex},
};
use serde::{Deserialize, Serialize};
use tauri::{Emitter, Manager, State};
use tokio::sync::Semaphore;

static NEXT_TASK_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DownloadTask {
    id: String,
    url: String,
    file_name: String,
    status: String,
    downloaded: u64,
    total: u64,
    path: Option<String>,
    destination_dir: String,
    error: Option<String>,
    #[serde(default)] kind: String,
    #[serde(default)] format_id: Option<String>,
    #[serde(default)] subtitle_lang: Option<String>,
}

struct DownloadManagerState {
    tasks: Mutex<HashMap<String, DownloadTask>>,
    slots: Arc<Semaphore>,
    store_path: PathBuf,
    task_handles: Mutex<HashMap<String, tokio::task::AbortHandle>>,
}

impl DownloadManagerState {
    fn persist_locked(&self, tasks: &HashMap<String, DownloadTask>) {
        if let Err(error) = persist_tasks(&self.store_path, tasks) {
            tracing::error!("Could not persist download task list: {error}");
        }
    }

    fn update(&self, task: &DownloadTask) {
        if let Ok(mut tasks) = self.tasks.lock() {
            tasks.insert(task.id.clone(), task.clone());
            self.persist_locked(&tasks);
        }
    }

    // Progress events can arrive many times per second. Keep them in memory;
    // durable task status is checkpointed at queue/start/finish boundaries,
    // while completed byte-range segments have their own fsynced manifests.
    fn update_progress(&self, task_id: &str, downloaded: u64, total: u64) -> Option<DownloadTask> {
        let mut tasks = self.tasks.lock().ok()?;
        let task = tasks.get_mut(task_id)?;
        task.downloaded = downloaded;
        task.total = total;
        Some(task.clone())
    }
}

fn persist_tasks(path: &Path, tasks: &HashMap<String, DownloadTask>) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let snapshot: Vec<&DownloadTask> = tasks.values().collect();
    let bytes = serde_json::to_vec_pretty(&snapshot)
        .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))?;
    let temp = path.with_extension("json.tmp");
    let backup = path.with_extension("json.bak");
    {
        use std::io::Write;
        let mut file = std::fs::File::create(&temp)?;
        file.write_all(&bytes)?;
        file.sync_all()?;
    }

    // Windows rename does not replace an existing destination. Keep a backup
    // while promoting the new snapshot so a crash cannot destroy the last one.
    if path.exists() {
        if backup.exists() { std::fs::remove_file(&backup)?; }
        std::fs::rename(path, &backup)?;
    }
    if let Err(error) = std::fs::rename(&temp, path) {
        if backup.exists() && !path.exists() {
            let _ = std::fs::rename(&backup, path);
        }
        return Err(error);
    }
    if backup.exists() { std::fs::remove_file(backup)?; }
    Ok(())
}

fn load_tasks(path: &Path) -> HashMap<String, DownloadTask> {
    let backup = path.with_extension("json.bak");
    let mut candidates = Vec::new();
    if path.exists() { candidates.push(path.to_path_buf()); }
    if backup.exists() { candidates.push(backup); }

    for source in candidates {
        let bytes = match std::fs::read(&source) {
            Ok(bytes) => bytes,
            Err(error) => {
                tracing::warn!("Could not read saved download tasks from {}: {error}", source.display());
                continue;
            }
        };
        let saved: Vec<DownloadTask> = match serde_json::from_slice(&bytes) {
            Ok(tasks) => tasks,
            Err(error) => {
                tracing::warn!("Ignoring invalid saved download task list at {}: {error}", source.display());
                continue;
            }
        };
        return saved.into_iter().map(|mut task| {
            // A process exit leaves active work in one of these states. Queue it
            // again; the range manifest will validate and reuse completed parts.
            if task.status == "queued" || task.status == "downloading" {
                task.status = "queued".into();
                task.error = None;
            }
            (task.id.clone(), task)
        }).collect();
    }
    HashMap::new()
}

#[tauri::command]
async fn inspect_video_url(app: tauri::AppHandle, url: String) -> Result<engine::video::VideoInfo, String> {
    let resources = app.path().resource_dir().ok();
    engine::video::inspect(&url, resources).await
}

#[tauri::command]
async fn inspect_download_url(url: String) -> Result<engine::link_inspector::LinkInfo, String> {
    engine::link_inspector::inspect_url(&url).await
}

#[tauri::command]
fn app_version() -> &'static str { env!("CARGO_PKG_VERSION") }

fn append_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(suffix);
    PathBuf::from(name)
}

async fn cleanup_task_artifacts(task: &DownloadTask, destination: &Path) -> Result<(), String> {
    // The single-stream temporary file is a sibling with an exact, app-owned name.
    let single_part = append_suffix(destination, ".download-part");
    match tokio::fs::symlink_metadata(&single_part).await {
        Ok(meta) if meta.file_type().is_file() => {
            tokio::fs::remove_file(&single_part).await
                .map_err(|e| format!("Could not remove temporary download file: {e}"))?;
        }
        Ok(_) => return Err("Refusing to remove a non-file temporary download artifact.".into()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(format!("Could not inspect temporary download file: {error}")),
    }

    // Only remove a range work directory when its validated manifest names this
    // exact destination. Never recursively delete an unverified directory.
    let work_dir = append_suffix(destination, ".download-manager");
    match tokio::fs::symlink_metadata(&work_dir).await {
        Ok(meta) if meta.file_type().is_dir() && !meta.file_type().is_symlink() => {
            let manifest = engine::manifest::read_latest_snapshot(&work_dir).await
                .map_err(|e| format!("Could not verify temporary download data: {e}"))?;
            if manifest.is_some_and(|saved| saved.destination == destination) {
                tokio::fs::remove_dir_all(&work_dir).await
                    .map_err(|e| format!("Could not remove temporary download data: {e}"))?;
            }
        }
        Ok(_) => return Err("Refusing to remove an unexpected download work path.".into()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(format!("Could not inspect download work path: {error}")),
    }
    let _ = task;
    Ok(())
}

#[tauri::command]
async fn delete_download(
    state: State<'_, Arc<DownloadManagerState>>,
    task_id: String,
    delete_file: bool,
) -> Result<(), String> {
    let task = {
        let tasks = state.tasks.lock().map_err(|_| "Download task state is unavailable.")?;
        let task = tasks.get(&task_id).ok_or_else(|| "Download task was not found.".to_string())?;
        if task.status != "completed" && task.status != "failed" && task.status != "cancelled" {
            return Err("Only completed or failed downloads can be deleted right now.".into());
        }
        task.clone()
    };

    let destination_dir = PathBuf::from(&task.destination_dir);
    let file_name = Path::new(&task.file_name);
    if file_name.components().count() != 1 || file_name.file_name().is_none() {
        return Err("Refusing to delete a task with an unsafe destination name.".into());
    }
    let destination = destination_dir.join(file_name);
    if let Some(saved_path) = task.path.as_deref() {
        let saved = PathBuf::from(saved_path);
        if saved != destination {
            return Err("The saved file path does not match this task's destination.".into());
        }
    }

    if delete_file {
        if let Some(saved_path) = task.path.as_deref() {
            let file = PathBuf::from(saved_path);
            match tokio::fs::symlink_metadata(&file).await {
                Ok(meta) if meta.file_type().is_file() => {
                    tokio::fs::remove_file(&file).await
                        .map_err(|e| format!("Could not delete downloaded file: {e}"))?;
                }
                Ok(_) => return Err("Refusing to delete a path that is not a regular file.".into()),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(format!("Could not inspect downloaded file: {error}")),
            }
        }
    }

    // Removing a record also removes verified, task-owned temporary data. The
    // completed destination itself is retained unless delete_file was selected.
    cleanup_task_artifacts(&task, &destination).await?;

    let mut tasks = state.tasks.lock().map_err(|_| "Download task state is unavailable.")?;
    let removed = tasks.remove(&task_id).ok_or_else(|| "Download task was not found.".to_string())?;
    if let Err(error) = persist_tasks(&state.store_path, &tasks) {
        tasks.insert(task_id, removed);
        return Err(format!("Could not save the updated download list: {error}"));
    }
    Ok(())
}


#[tauri::command]
async fn start_video_download(app: tauri::AppHandle, state: State<'_, Arc<DownloadManagerState>>, url: String, file_name: String, destination_dir: Option<String>, format_id: String, subtitle_lang: Option<String>) -> Result<String,String> {
 let name=file_name.trim();
 if name.is_empty() || name=="." || name==".." || name.chars().any(|c| c.is_control() || matches!(c,'/'|'\\'|':')) { return Err("Invalid file name.".into()); }
 let parsed=reqwest::Url::parse(&url).map_err(|_| "Invalid video URL.")?;
 if !matches!(parsed.scheme(),"http"|"https") { return Err("Only HTTP and HTTPS URLs are allowed.".into()); }
 let merge_audio = format_id.ends_with("+bestaudio/best");
 let base_format = format_id.strip_suffix("+bestaudio/best").unwrap_or(format_id);
 if base_format.is_empty() || base_format.len()>100 || !base_format.bytes().all(|b| b.is_ascii_alphanumeric() || b==45 || b==95 || b==46) {
  return Err("Invalid video format selection.".into());
 }
 let requested=destination_dir.filter(|s|!s.trim().is_empty()).map(PathBuf::from).unwrap_or_else(||PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default()).join("Downloads"));
 std::fs::create_dir_all(&requested).map_err(|e|format!("Could not prepare destination folder: {e}"))?;
 let dir=std::fs::canonicalize(&requested).map_err(|e|format!("Could not resolve destination folder: {e}"))?;
 if !dir.is_dir(){return Err("The selected destination is not a folder.".into());}
 let key=dir.join(name).to_string_lossy().to_lowercase();
 let id=format!("dl-{}",NEXT_TASK_ID.fetch_add(1,Ordering::Relaxed));
 let task=DownloadTask{id:id.clone(),url:parsed.to_string(),file_name:name.to_owned(),status:"queued".into(),downloaded:0,total:0,path:None,destination_dir:dir.to_string_lossy().into_owned(),error:None,kind:"video".into(),format_id:Some(format_id),subtitle_lang};
 {
  let mut tasks=state.tasks.lock().map_err(|_|"Download task state is unavailable.")?;
  if tasks.values().any(|t| (t.status=="queued"||t.status=="downloading"||t.status=="paused") && PathBuf::from(&t.destination_dir).join(&t.file_name).to_string_lossy().to_lowercase()==key) { return Err("A download is already active for this destination.".into()); }
  tasks.insert(id.clone(),task.clone()); state.persist_locked(&tasks);
 }
 let _=app.emit("download-task-updated",&task); launch_download(app,Arc::clone(&state),task); Ok(id)
}

#[tauri::command]
fn default_download_dir() -> Result<String, String> {
    let profile = std::env::var_os("USERPROFILE").ok_or_else(|| "Could not locate the current Windows user profile.".to_string())?;
    let downloads = PathBuf::from(profile).join("Downloads");
    std::fs::create_dir_all(&downloads).map_err(|e| format!("Could not prepare Downloads folder: {e}"))?;
    std::fs::canonicalize(downloads).map(|p| p.to_string_lossy().into_owned()).map_err(|e| format!("Could not resolve Downloads folder: {e}"))
}

#[tauri::command]
fn read_clipboard_text() -> Option<String> {
    arboard::Clipboard::new().ok()?.get_text().ok()
}

#[tauri::command]
fn list_downloads(state: State<'_, Arc<DownloadManagerState>>) -> Result<Vec<DownloadTask>, String> {
    let tasks = state.tasks.lock().map_err(|_| "Download task state is unavailable.")?;
    let mut result: Vec<_> = tasks.values().cloned().collect();
    result.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(result)
}

fn launch_download(app: tauri::AppHandle, state: Arc<DownloadManagerState>, task: DownloadTask) {
    let task_id_for_handle = task.id.clone();
    let task_state = Arc::clone(&state);
    let handle = tokio::spawn(async move {
        let permit = match Arc::clone(&task_state.slots).acquire_owned().await {
            Ok(permit) => permit,
            Err(error) => {
                let mut failed = task;
                failed.status = "failed".into();
                failed.error = Some(error.to_string());
                task_state.update(&failed);
                let _ = app.emit("download-task-updated", &failed);
                return;
            }
        };
        let mut current = task;
        current.status = "downloading".into();
        task_state.update(&current);
        let _ = app.emit("download-task-updated", &current);
        let task_id = current.id.clone();

        let result = async {
            let downloads = PathBuf::from(&current.destination_dir);
            if !downloads.is_dir() { return Err("The selected destination folder is no longer available.".into()); }
            let destination = downloads.join(&current.file_name);
            if current.kind == "video" {
                let progress_state = Arc::clone(&task_state);
                let progress_app = app.clone();
                let progress_id = task_id.clone();
                let format_id = current.format_id.as_deref().ok_or_else(|| "Video format was not selected.".to_string())?;
                engine::video::download(&current.url, format_id, current.subtitle_lang.as_deref(), &destination, app.path().resource_dir().ok(), move |downloaded, total| {
                    if let Some(snapshot) = progress_state.update_progress(&progress_id, downloaded, total) {
                        let _ = progress_app.emit("download-progress", &snapshot);
                    }
                }).await?;
                return Ok::<String, String>(destination.to_string_lossy().into_owned());
            }
            let client = reqwest::Client::builder()
                .user_agent(concat!("DownloadManager/", env!("CARGO_PKG_VERSION")))
                .redirect(reqwest::redirect::Policy::limited(10))
                .build().map_err(|e| format!("Could not initialize HTTP client: {e}"))?;

            let progress_state = Arc::clone(&task_state);
            let progress_app = app.clone();
            let progress_id = task_id.clone();
            let progress = move |downloaded: u64, total: u64| {
                if let Some(snapshot) = progress_state.update_progress(&progress_id, downloaded, total) {
                    let _ = progress_app.emit("download-progress", &snapshot);
                }
            };

            match engine::range::download_ranges(&client, &current.url, &destination, progress.clone()).await {
                Ok(()) => {}
                Err(engine::range::RangeDownloadError::RangeUnsupported) => {
                    engine::downloader::download_to_path(&client, &current.url, &destination, progress)
                        .await.map_err(|e| e.to_string())?;
                }
                Err(error) => return Err(error.to_string()),
            }
            Ok::<String, String>(destination.to_string_lossy().into_owned())
        }.await;

        current = {
            let tasks = task_state.tasks.lock().ok();
            tasks.and_then(|tasks| tasks.get(&task_id).cloned()).unwrap_or(current)
        };
        match result {
            Ok(path) => { current.status = "completed".into(); current.path = Some(path); current.error = None; }
            Err(error) => { current.status = "failed".into(); current.error = Some(error); }
        }
        task_state.update(&current);
        let _ = app.emit("download-task-updated", &current);
        drop(permit);
    });
    if let Ok(mut handles) = state.task_handles.lock() {
        handles.insert(task_id_for_handle, handle.abort_handle());
    }
}

#[tauri::command]
fn pause_download(app: tauri::AppHandle, state: State<'_, Arc<DownloadManagerState>>, task_id: String) -> Result<(), String> {
    let handle = state.task_handles.lock().map_err(|_| "Download controls are unavailable.")?
        .get(&task_id).cloned().ok_or_else(|| "Download task is not currently running.".to_string())?;
    handle.abort();
    let task = {
        let mut tasks = state.tasks.lock().map_err(|_| "Download task state is unavailable.")?;
        let task = tasks.get_mut(&task_id).ok_or_else(|| "Download task was not found.".to_string())?;
        if task.status != "queued" && task.status != "downloading" {
            return Err("Only queued or downloading tasks can be paused.".into());
        }
        task.status = "paused".into();
        task.error = None;
        task.clone()
    };
    if let Ok(mut handles) = state.task_handles.lock() { handles.remove(&task_id); }
    state.update(&task);
    let _ = app.emit("download-task-updated", &task);
    Ok(())
}

#[tauri::command]
fn resume_download(app: tauri::AppHandle, state: State<'_, Arc<DownloadManagerState>>, task_id: String) -> Result<(), String> {
    let task = {
        let mut tasks = state.tasks.lock().map_err(|_| "Download task state is unavailable.")?;
        let task = tasks.get_mut(&task_id).ok_or_else(|| "Download task was not found.".to_string())?;
        if task.status != "paused" { return Err("Only paused downloads can be resumed.".into()); }
        task.status = "queued".into();
        task.error = None;
        task.clone()
    };
    state.update(&task);
    let _ = app.emit("download-task-updated", &task);
    launch_download(app, Arc::clone(&state), task);
    Ok(())
}

#[tauri::command]
fn cancel_download(app: tauri::AppHandle, state: State<'_, Arc<DownloadManagerState>>, task_id: String) -> Result<(), String> {
    if let Ok(handles) = state.task_handles.lock() {
        if let Some(handle) = handles.get(&task_id) { handle.abort(); }
    }
    let task = {
        let mut tasks = state.tasks.lock().map_err(|_| "Download task state is unavailable.")?;
        let task = tasks.get_mut(&task_id).ok_or_else(|| "Download task was not found.".to_string())?;
        if task.status != "queued" && task.status != "downloading" && task.status != "paused" {
            return Err("Only active or paused downloads can be cancelled.".into());
        }
        task.status = "cancelled".into();
        task.error = None;
        task.clone()
    };
    if let Ok(mut handles) = state.task_handles.lock() { handles.remove(&task_id); }
    state.update(&task);
    let _ = app.emit("download-task-updated", &task);
    Ok(())
}

/// Queues a download and returns immediately. Up to three transfers run concurrently.
#[tauri::command]
async fn start_range_download(
    app: tauri::AppHandle,
    state: State<'_, Arc<DownloadManagerState>>,
    url: String,
    file_name: String,
    destination_dir: Option<String>,
) -> Result<String, String> {
    let name = file_name.trim();
    if name.is_empty() || name == "." || name == ".."
        || name.chars().any(|c| c.is_control() || matches!(c, '/' | '\\' | ':'))
    {
        return Err("Invalid file name. Enter a file name without a folder path.".into());
    }
    let parsed = reqwest::Url::parse(&url).map_err(|_| "Invalid URL.")?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err("Only HTTP and HTTPS URLs are allowed.".into());
    }
    let requested_dir = match destination_dir {
        Some(value) if !value.trim().is_empty() => PathBuf::from(value.trim()),
        _ => {
            let profile = std::env::var_os("USERPROFILE").ok_or_else(|| "Could not locate the current Windows user profile.".to_string())?;
            PathBuf::from(profile).join("Downloads")
        }
    };
    std::fs::create_dir_all(&requested_dir).map_err(|e| format!("Could not prepare destination folder: {e}"))?;
    let destination_dir = std::fs::canonicalize(&requested_dir).map_err(|e| format!("Could not resolve destination folder: {e}"))?;
    if !destination_dir.is_dir() { return Err("The selected destination is not a folder.".into()); }
    let destination_dir_text = destination_dir.to_string_lossy().into_owned();
    let destination_key = destination_dir.join(name).to_string_lossy().to_lowercase();
    let id = format!("dl-{}", NEXT_TASK_ID.fetch_add(1, Ordering::Relaxed));
    let task = DownloadTask {
        id: id.clone(), url: parsed.to_string(), file_name: name.to_owned(),
        status: "queued".into(), downloaded: 0, total: 0, path: None, destination_dir: destination_dir_text, error: None, kind: "file".into(), format_id: None, subtitle_lang: None,
    };
    {
        // Check and insert under one lock so two simultaneous requests cannot
        // both claim the same destination.
        let mut tasks = state.tasks.lock().map_err(|_| "Download task state is unavailable.")?;
        let already_active = tasks.values().any(|existing| {
            if existing.status != "queued" && existing.status != "downloading" && existing.status != "paused" { return false; }
            PathBuf::from(&existing.destination_dir).join(&existing.file_name)
                .to_string_lossy().to_lowercase() == destination_key
        });
        if already_active {
            return Err("A download is already active for this destination.".into());
        }
        tasks.insert(id.clone(), task.clone());
        state.persist_locked(&tasks);
    }
    let _ = app.emit("download-task-updated", &task);
    launch_download(app, Arc::clone(&state), task);
    Ok(id)
}

pub fn run() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let store_path = app.path().app_data_dir()?.join("downloads.json");
            let tasks = load_tasks(&store_path);
            let next_id = tasks.keys()
                .filter_map(|id| id.strip_prefix("dl-")?.parse::<u64>().ok())
                .max().unwrap_or(0).saturating_add(1);
            NEXT_TASK_ID.store(next_id, Ordering::Relaxed);
            let state = Arc::new(DownloadManagerState {
                tasks: Mutex::new(tasks.clone()),
                slots: Arc::new(Semaphore::new(3)),
                store_path,
                task_handles: Mutex::new(HashMap::new()),
            });
            app.manage(Arc::clone(&state));
            // Relaunch interrupted transfers after the application state is
            // registered. The downloader validates the remote validator and
            // resumes only fully verified segments from its durable manifest.
            for task in tasks.into_values().filter(|task| task.status == "queued") {
                launch_download(app.handle().clone(), Arc::clone(&state), task);
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            app_version, inspect_download_url, inspect_video_url, read_clipboard_text, list_downloads, default_download_dir, start_range_download, start_video_download, delete_download, pause_download, resume_download, cancel_download
        ])
        .run(tauri::generate_context!())
        .expect("error while running DownloadManager");
}


#[cfg(test)]
mod persistence_tests {
    use super::{load_tasks, persist_tasks, DownloadTask};
    use std::{collections::HashMap, path::PathBuf, sync::atomic::{AtomicU64, Ordering}};

    static NEXT_TEST_DIR: AtomicU64 = AtomicU64::new(1);

    fn test_path() -> PathBuf {
        std::env::temp_dir().join(format!(
            "download-manager-persistence-{}-{}",
            std::process::id(),
            NEXT_TEST_DIR.fetch_add(1, Ordering::Relaxed)
        )).join("downloads.json")
    }

    fn task(status: &str) -> DownloadTask {
        DownloadTask {
            id: "dl-7".into(),
            url: "https://example.com/file.zip".into(),
            file_name: "file.zip".into(),
            status: status.into(),
            downloaded: 128,
            total: 1024,
            path: None,
            destination_dir: "C:\\\\Downloads".into(),
            error: (status == "downloading").then(|| "interrupted".into()),
            kind: "file".into(), format_id: None, subtitle_lang: None,
        }
    }

    #[test]
    fn persists_and_restores_download_tasks() {
        let path = test_path();
        let mut tasks = HashMap::new();
        tasks.insert("dl-7".into(), task("completed"));
        persist_tasks(&path, &tasks).unwrap();
        let restored = load_tasks(&path);
        assert_eq!(restored.get("dl-7").map(|item| item.status.as_str()), Some("completed"));
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn interrupted_tasks_are_requeued_on_restore() {
        let path = test_path();
        let mut tasks = HashMap::new();
        tasks.insert("dl-7".into(), task("downloading"));
        persist_tasks(&path, &tasks).unwrap();
        let restored = load_tasks(&path);
        let restored_task = restored.get("dl-7").unwrap();
        assert_eq!(restored_task.status, "queued");
        assert!(restored_task.error.is_none());
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn corrupt_primary_snapshot_falls_back_to_backup() {
        let path = test_path();
        let backup = path.with_extension("json.bak");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut tasks = HashMap::new();
        tasks.insert("dl-7".into(), task("queued"));
        persist_tasks(&backup.with_extension("json"), &tasks).unwrap();
        // Move the valid snapshot into the backup location, simulating a crash
        // after preserving the old snapshot but before promoting the new one.
        std::fs::rename(backup.with_extension("json"), &backup).unwrap();
        std::fs::write(&path, b"{corrupt").unwrap();
        assert!(load_tasks(&path).contains_key("dl-7"));
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }
}
