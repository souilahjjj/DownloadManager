mod engine;

use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{atomic::{AtomicU64, Ordering}, Arc, Mutex},
};
use serde::Serialize;
use tauri::{Emitter, State};
use tokio::sync::Semaphore;

static NEXT_TASK_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Serialize)]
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
}

struct DownloadManagerState {
    tasks: Mutex<HashMap<String, DownloadTask>>,
    slots: Arc<Semaphore>,
}

impl DownloadManagerState {
    fn update(&self, task: &DownloadTask) {
        if let Ok(mut tasks) = self.tasks.lock() {
            tasks.insert(task.id.clone(), task.clone());
        }
    }
}

#[tauri::command]
fn app_version() -> &'static str { env!("CARGO_PKG_VERSION") }

#[tauri::command]
async fn delete_download(
    state: State<'_, Arc<DownloadManagerState>>,
    task_id: String,
    delete_file: bool,
) -> Result<(), String> {
    let task = {
        let tasks = state.tasks.lock().map_err(|_| "Download task state is unavailable.")?;
        let task = tasks.get(&task_id).ok_or_else(|| "Download task was not found.".to_string())?;
        if task.status != "completed" && task.status != "failed" {
            return Err("Only completed or failed downloads can be deleted right now.".into());
        }
        task.clone()
    };
    if delete_file {
        if let Some(path) = task.path.as_ref() {
            let file = PathBuf::from(path);
            if file.exists() {
                tokio::fs::remove_file(&file).await
                    .map_err(|e| format!("Could not delete downloaded file: {e}"))?;
            }
        }
    }
    let mut tasks = state.tasks.lock().map_err(|_| "Download task state is unavailable.")?;
    tasks.remove(&task_id);
    Ok(())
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
    {
        let tasks = state.tasks.lock().map_err(|_| "Download task state is unavailable.")?;
        let already_active = tasks.values().any(|task| {
            if task.status != "queued" && task.status != "downloading" { return false; }
            PathBuf::from(&task.destination_dir).join(&task.file_name)
                .to_string_lossy().to_lowercase() == destination_key
        });
        if already_active {
            return Err("A download is already active for this destination.".into());
        }
    }

    let id = format!("dl-{}", NEXT_TASK_ID.fetch_add(1, Ordering::Relaxed));
    let task = DownloadTask {
        id: id.clone(), url: parsed.to_string(), file_name: name.to_owned(),
        status: "queued".into(), downloaded: 0, total: 0, path: None, destination_dir: destination_dir_text, error: None,
    };
    state.update(&task);
    let _ = app.emit("download-task-updated", &task);

    let state = Arc::clone(&state);
    let app_handle = app.clone();
    let task_id = id.clone();
    tokio::spawn(async move {
        let permit = match Arc::clone(&state.slots).acquire_owned().await {
            Ok(permit) => permit,
            Err(error) => {
                let mut failed = task;
                failed.status = "failed".into();
                failed.error = Some(error.to_string());
                state.update(&failed);
                let _ = app_handle.emit("download-task-updated", &failed);
                return;
            }
        };
        let mut current = task;
        current.status = "downloading".into();
        state.update(&current);
        let _ = app_handle.emit("download-task-updated", &current);

        let result = async {
            let downloads = PathBuf::from(&current.destination_dir);
            if !downloads.is_dir() { return Err("The selected destination folder is no longer available.".into()); }
            let destination = downloads.join(&current.file_name);
            let client = reqwest::Client::builder()
                .user_agent(concat!("DownloadManager/", env!("CARGO_PKG_VERSION")))
                .redirect(reqwest::redirect::Policy::limited(10))
                .build().map_err(|e| format!("Could not initialize HTTP client: {e}"))?;

            let progress_state = Arc::clone(&state);
            let progress_app = app_handle.clone();
            let progress_id = task_id.clone();
            let progress = move |downloaded: u64, total: u64| {
                let snapshot = {
                    let mut tasks = match progress_state.tasks.lock() { Ok(v) => v, Err(_) => return };
                    let Some(task) = tasks.get_mut(&progress_id) else { return };
                    task.downloaded = downloaded;
                    task.total = total;
                    task.clone()
                };
                let _ = progress_app.emit("download-progress", &snapshot);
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
            let tasks = state.tasks.lock().ok();
            tasks.and_then(|tasks| tasks.get(&task_id).cloned()).unwrap_or(current)
        };
        match result {
            Ok(path) => { current.status = "completed".into(); current.path = Some(path); }
            Err(error) => { current.status = "failed".into(); current.error = Some(error); }
        }
        state.update(&current);
        let _ = app_handle.emit("download-task-updated", &current);
        drop(permit);
    });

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
        .manage(Arc::new(DownloadManagerState {
            tasks: Mutex::new(HashMap::new()),
            slots: Arc::new(Semaphore::new(3)),
        }))
        .invoke_handler(tauri::generate_handler![
            app_version, read_clipboard_text, list_downloads, default_download_dir, start_range_download, delete_download
        ])
        .run(tauri::generate_context!())
        .expect("error while running DownloadManager");
}
