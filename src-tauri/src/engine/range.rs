//! Verified HTTP Range downloader.
//!
//! The server is probed with `Range: bytes=0-0` before any
//! parallel work starts. Every worker validates status, Content-Range and body
//! length. Each segment is written to its own temporary file and merged in
//! order, avoiding concurrent writes to a shared file handle.

use std::{
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

use futures_util::{stream, StreamExt, TryStreamExt};
use thiserror::Error;
use tokio::io::AsyncWriteExt;

const TARGET_SEGMENT_SIZE: u64 = 8 * 1024 * 1024;
const MAX_SEGMENTS: usize = 16;
static NEXT_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Error)]
pub enum RangeDownloadError {
    #[error("only HTTP and HTTPS URLs are supported")]
    UnsupportedScheme,
    #[error("server does not provide a valid byte-range response")]
    RangeUnsupported,
    #[error("invalid Content-Range response")]
    InvalidContentRange,
    #[error("segment response did not match the requested byte range")]
    SegmentMismatch,
    #[error("downloaded data length did not match the advertised length")]
    LengthMismatch,
    #[error("request failed: {0}")]
    Request(#[from] reqwest::Error),
    #[error("file operation failed: {0}")]
    Io(#[from] std::io::Error),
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

fn is_probe_range(start: u64, end: u64) -> bool {
    start == 0 && end == 0
}

fn temp_base(destination: &Path) -> PathBuf {
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let mut name = destination.as_os_str().to_os_string();
    name.push(format!(".dm-{}-{id}", std::process::id()));
    PathBuf::from(name)
}

/// Downloads a file using verified HTTP byte ranges and merges the segments.
/// The parent directory must exist. Callers must enforce destination policy.
pub async fn download_ranges(
    client: &reqwest::Client,
    url: &str,
    destination: &Path,
    on_progress: impl Fn(u64, u64) + Send + Sync + 'static,
) -> Result<(), RangeDownloadError> {
    let parsed = reqwest::Url::parse(url).map_err(|_| RangeDownloadError::UnsupportedScheme)?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(RangeDownloadError::UnsupportedScheme);
    }

    let probe = client
        .get(parsed.clone())
        .header(reqwest::header::RANGE, "bytes=0-0")
        .send()
        .await?;
    if probe.status() != reqwest::StatusCode::PARTIAL_CONTENT {
        return Err(RangeDownloadError::RangeUnsupported);
    }
    let content_range = probe
        .headers()
        .get(reqwest::header::CONTENT_RANGE)
        .and_then(|v| v.to_str().ok())
        .and_then(parse_content_range)
        .ok_or(RangeDownloadError::InvalidContentRange)?;
    let (probe_start, probe_end, total) = content_range;
    if !is_probe_range(probe_start, probe_end) {
        return Err(RangeDownloadError::InvalidContentRange);
    }
    let probe_body = probe.bytes().await?;
    if probe_body.len() != 1 {
        return Err(RangeDownloadError::SegmentMismatch);
    }

    let count = total.div_ceil(TARGET_SEGMENT_SIZE)
        .clamp(1, MAX_SEGMENTS as u64) as usize;
    let base = temp_base(destination);
    let completed = std::sync::Arc::new(AtomicU64::new(0));
    let on_progress = std::sync::Arc::new(on_progress);
    let mut ranges = Vec::with_capacity(count);
    for index in 0..count {
        let start = total.saturating_mul(index as u64) / count as u64;
        let end = total.saturating_mul((index + 1) as u64) / count as u64 - 1;
        ranges.push((index, start, end));
    }

    let workers_result = stream::iter(ranges.into_iter().map(|(index, start, end)| {
        let client = client.clone();
        let url = parsed.clone();
        let part_path = PathBuf::from(format!("{}.part-{index}", base.display()));
        let completed = completed.clone();
        let on_progress = on_progress.clone();
        async move {
            let response = client
                .get(url)
                .header(reqwest::header::RANGE, format!("bytes={start}-{end}"))
                .send()
                .await?;
            if response.status() != reqwest::StatusCode::PARTIAL_CONTENT {
                return Err(RangeDownloadError::SegmentMismatch);
            }
            let actual = response
                .headers()
                .get(reqwest::header::CONTENT_RANGE)
                .and_then(|v| v.to_str().ok())
                .and_then(parse_content_range)
                .ok_or(RangeDownloadError::InvalidContentRange)?;
            if actual != (start, end, total) {
                return Err(RangeDownloadError::SegmentMismatch);
            }
            let expected = end - start + 1;
            let mut file = tokio::fs::File::create(&part_path).await?;
            let mut received = 0u64;
            let mut body = response.bytes_stream();
            while let Some(chunk) = body.next().await {
                let chunk = chunk?;
                file.write_all(&chunk).await?;
                received = received.saturating_add(chunk.len() as u64);
                let all = completed.fetch_add(chunk.len() as u64, Ordering::Relaxed)
                    .saturating_add(chunk.len() as u64);
                on_progress(all, total);
            }
            file.flush().await?;
            if received != expected {
                return Err(RangeDownloadError::LengthMismatch);
            }
            Ok::<_, RangeDownloadError>((index, part_path))
        }
    }))
    .buffer_unordered(count.min(16))
    .try_collect::<Vec<_>>()
    .await;

    let mut workers = match workers_result {
        Ok(workers) => workers,
        Err(error) => {
            for index in 0..count {
                let part_path = PathBuf::from(format!("{}.part-{index}", base.display()));
                let _ = tokio::fs::remove_file(part_path).await;
            }
            return Err(error);
        }
    };
    workers.sort_by_key(|(index, _)| *index);
    let merged_path = PathBuf::from(format!("{}.merged", base.display()));
    let merge_result = async {
        let mut output = tokio::fs::File::create(&merged_path).await?;
        for (_, part_path) in &workers {
            let mut part = tokio::fs::File::open(part_path).await?;
            tokio::io::copy(&mut part, &mut output).await?;
        }
        output.flush().await?;
        output.sync_all().await?;
        drop(output);

        let metadata = tokio::fs::metadata(&merged_path).await?;
        if metadata.len() != total {
            return Err(RangeDownloadError::LengthMismatch);
        }
        if tokio::fs::try_exists(destination).await? {
            tokio::fs::remove_file(destination).await?;
        }
        tokio::fs::rename(&merged_path, destination).await?;
        Ok::<(), RangeDownloadError>(())
    }
    .await;

    for (_, part_path) in workers {
        let _ = tokio::fs::remove_file(part_path).await;
    }
    if merge_result.is_err() {
        let _ = tokio::fs::remove_file(&merged_path).await;
    }
    merge_result
}

#[cfg(test)]
mod tests {
    use super::parse_content_range;

    #[test]
    fn parses_valid_content_range() {
        assert_eq!(parse_content_range("bytes 0-99/1000"), Some((0, 99, 1000)));
    }

    #[test]
    fn rejects_invalid_content_range() {
        assert_eq!(parse_content_range("bytes 99-0/1000"), None);
        assert_eq!(parse_content_range("bytes 0-1000/1000"), None);
        assert_eq!(parse_content_range("items 0-1/2"), None);
    }

    #[test]
    fn probe_must_describe_exactly_the_first_byte() {
        assert!(super::is_probe_range(0, 0));
        assert!(!super::is_probe_range(1, 1));
        assert!(!super::is_probe_range(0, 1));
    }
}
