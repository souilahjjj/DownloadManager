//! Initial single-stream HTTP transfer primitive with safe partial-file resume.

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
    #[error("downloaded data length did not match the advertised length")]
    LengthMismatch,
    #[error("server returned an invalid range while resuming")]
    InvalidResumeRange,
    #[error("file operation failed: {0}")]
    Io(#[from] std::io::Error),
}

fn temporary_path(destination: &Path) -> PathBuf {
    let mut name = destination.as_os_str().to_os_string();
    name.push(".download-part");
    PathBuf::from(name)
}

fn parse_content_range(value: &str) -> Option<(u64, u64, u64)> {
    let value = value.strip_prefix("bytes ")?;
    let (span, total) = value.split_once('/')?;
    let (start, end) = span.split_once('-')?;
    let start = start.parse().ok()?;
    let end = end.parse().ok()?;
    let total = total.parse().ok()?;
    (start <= end && end < total).then_some((start, end, total))
}

#[cfg(test)]
mod content_range_tests {
    use super::parse_content_range;

    #[test]
    fn parses_valid_content_range() {
        assert_eq!(parse_content_range("bytes 128-255/1024"), Some((128, 255, 1024)));
    }

    #[test]
    fn rejects_malformed_or_impossible_content_ranges() {
        assert_eq!(parse_content_range("bytes 128-255/*"), None);
        assert_eq!(parse_content_range("bytes 255-128/1024"), None);
        assert_eq!(parse_content_range("bytes 0-1024/1024"), None);
        assert_eq!(parse_content_range("items 0-1/2"), None);
    }
}

/// Streams into an app-owned sibling partial file. If a previous attempt left
/// bytes behind, request the remaining range; if the server ignores Range,
/// safely restart from byte zero rather than appending a full response.
pub async fn download_to_path(
    client: &reqwest::Client,
    url: &str,
    destination: &Path,
    on_progress: impl Fn(u64, u64) + Send + Sync + 'static,
) -> Result<(), DownloadError> {
    let parsed = reqwest::Url::parse(url).map_err(|_| DownloadError::UnsupportedScheme)?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(DownloadError::UnsupportedScheme);
    }

    let temp = temporary_path(destination);
    let mut offset = tokio::fs::metadata(&temp).await
        .map(|metadata| if metadata.is_file() { metadata.len() } else { 0 })
        .unwrap_or(0);
    let mut request = client.get(parsed.clone());
    if offset > 0 {
        request = request.header(reqwest::header::RANGE, format!("bytes={offset}-"));
    }
    let mut response = request.send().await?;

    // A stale or oversized partial file can make a server answer 416.
    // Discard that partial file and retry once from byte zero.
    if response.status() == reqwest::StatusCode::RANGE_NOT_SATISFIABLE && offset > 0 {
        drop(response);
        tokio::fs::remove_file(&temp).await?;
        offset = 0;
        response = client.get(parsed.clone()).send().await?;
    }
    let mut response = response.error_for_status()?;

    let mut total = 0u64;
    let append = if offset > 0 && response.status() == reqwest::StatusCode::PARTIAL_CONTENT {
        let range = response.headers().get(reqwest::header::CONTENT_RANGE)
            .and_then(|value| value.to_str().ok())
            .and_then(parse_content_range)
            .ok_or(DownloadError::InvalidResumeRange)?;
        if range.0 != offset {
            return Err(DownloadError::InvalidResumeRange);
        }
        total = range.2;
        true
    } else {
        // A 200 response means the server ignored Range. Truncate the old
        // partial file and restart; never append a complete body to old bytes.
        offset = 0;
        total = response.content_length().unwrap_or(0);
        false
    };
    if total == 0 {
        total = response.content_length().unwrap_or(0).saturating_add(offset);
    }

    let mut options = tokio::fs::OpenOptions::new();
    options.create(true).write(true);
    if append { options.append(true); } else { options.truncate(true); }
    let mut file = options.open(&temp).await?;
    let mut downloaded = offset;
    let mut stream = response.bytes_stream();

    on_progress(downloaded, total);
    while let Some(chunk) = stream.next().await {
        let chunk = chunk?;
        file.write_all(&chunk).await?;
        downloaded = downloaded.saturating_add(chunk.len() as u64);
        on_progress(downloaded, total);
    }

    file.flush().await?;
    file.sync_all().await?;
    drop(file);

    if total > 0 && downloaded != total {
        return Err(DownloadError::LengthMismatch);
    }

    if tokio::fs::try_exists(destination).await? {
        return Err(DownloadError::Io(std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            "destination already exists",
        )));
    }
    tokio::fs::rename(&temp, destination).await?;
    Ok(())
}
