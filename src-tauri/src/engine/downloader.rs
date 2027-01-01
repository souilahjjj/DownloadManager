//! Initial single-stream HTTP transfer primitive. Segmentation and resume are
//! intentionally deferred until range validation and durable state are added.

use std::path::{Path, PathBuf};

use futures_util::StreamExt;
use thiserror::Error;
use tokio::io::AsyncWriteExt;

#[derive(Debug, Error)]
pub enum DownloadError {
    #[error("only HTTP and HTTPS URLs are supported")]
    UnsupportedScheme,
    #[error("request failed: {0}")]
    Request(#[from] reqwest::Error),
    #[error("file operation failed: {0}")]
    Io(#[from] std::io::Error),
}

fn temporary_path(destination: &Path) -> PathBuf {
    let mut name = destination.as_os_str().to_os_string();
    name.push(".download-part");
    PathBuf::from(name)
}

/// Stream an HTTP(S) response into a temporary sibling file, then rename it.
/// The parent directory must exist and callers must validate destination policy.
pub async fn download_to_path(
    client: &reqwest::Client,
    url: &str,
    destination: &Path,
) -> Result<(), DownloadError> {
    let parsed = reqwest::Url::parse(url).map_err(|_| DownloadError::UnsupportedScheme)?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(DownloadError::UnsupportedScheme);
    }

    let response = client.get(parsed).send().await?.error_for_status()?;
    let temp = temporary_path(destination);
    let mut file = tokio::fs::File::create(&temp).await?;
    let mut stream = response.bytes_stream();

    while let Some(chunk) = stream.next().await {
        file.write_all(&chunk?).await?;
    }

    file.flush().await?;
    file.sync_all().await?;
    drop(file);

    if tokio::fs::try_exists(destination).await? {
        tokio::fs::remove_file(destination).await?;
    }
    tokio::fs::rename(&temp, destination).await?;
    Ok(())
}
