mod engine;

use std::path::PathBuf;

#[tauri::command]
fn app_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// Downloads a file to the current Windows user's Downloads directory.
/// `file_name` must be a plain filename, never a path.
#[tauri::command]
async fn start_range_download(url: String, file_name: String) -> Result<String, String> {
    let name = file_name.trim();
    if name.is_empty()
        || name == "."
        || name == ".."
        || name.chars().any(|c| c.is_control() || matches!(c, '/' | '\\' | ':'))
    {
        return Err("Invalid file name. Enter a file name without a folder path.".into());
    }

    let profile = std::env::var_os("USERPROFILE")
        .ok_or_else(|| "Could not locate the current Windows user profile.".to_string())?;
    let downloads = PathBuf::from(profile).join("Downloads");
    tokio::fs::create_dir_all(&downloads)
        .await
        .map_err(|e| format!("Could not prepare Downloads folder: {e}"))?;
    let destination = downloads.join(name);

    let client = reqwest::Client::builder()
        .user_agent(concat!("DownloadManager/", env!("CARGO_PKG_VERSION")))
        .redirect(reqwest::redirect::Policy::limited(10))
        .build()
        .map_err(|e| format!("Could not initialize HTTP client: {e}"))?;

    match engine::range::download_ranges(&client, &url, &destination).await {
        Ok(()) => {}
        Err(engine::range::RangeDownloadError::RangeUnsupported) => {
            // Some servers ignore Range or only support ordinary GET requests.
            // Fall back to the single-stream downloader rather than failing.
            engine::downloader::download_to_path(&client, &url, &destination)
                .await
                .map_err(|e| e.to_string())?;
        }
        Err(error) => return Err(error.to_string()),
    }

    Ok(destination.to_string_lossy().into_owned())
}

pub fn run() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![app_version, start_range_download])
        .run(tauri::generate_context!())
        .expect("error while running DownloadManager");
}
