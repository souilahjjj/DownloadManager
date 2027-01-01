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
    #[error("server representation changed during the download")]
    ValidatorMismatch,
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

/// Prefer a strong ETag; weak ETags are not valid If-Range validators.
/// Last-Modified is the fallback when no strong ETag is supplied.
fn response_validator(headers: &reqwest::header::HeaderMap) -> Option<(reqwest::header::HeaderName, reqwest::header::HeaderValue)> {
    if let Some(etag) = headers.get(reqwest::header::ETAG) {
        if etag.to_str().ok().is_some_and(|value| !value.trim_start().starts_with("W/")) {
            return Some((reqwest::header::ETAG, etag.clone()));
        }
    }
    headers.get(reqwest::header::LAST_MODIFIED)
        .cloned()
        .map(|value| (reqwest::header::LAST_MODIFIED, value))
}

fn validator_matches(
    headers: &reqwest::header::HeaderMap,
    validator: &Option<(reqwest::header::HeaderName, reqwest::header::HeaderValue)>,
) -> bool {
    match validator {
        Some((name, expected)) => headers.get(name).is_some_and(|actual| actual == expected),
        None => true,
    }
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
    let validator = response_validator(probe.headers());
    if !is_probe_range(probe_start, probe_end) {
        return Err(RangeDownloadError::InvalidContentRange);
    }
    // Parallel segments can only be safely combined when the server exposes
    // a stable representation validator. Otherwise let the caller use the
    // single-stream downloader instead of risking a mixed-version file.
    if validator.is_none() {
        return Err(RangeDownloadError::RangeUnsupported);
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
        let validator = validator.clone();
        async move {
            let mut request = client.get(url)
                .header(reqwest::header::RANGE, format!("bytes={start}-{end}"));
            if let Some((_, value)) = &validator {
                request = request.header(reqwest::header::IF_RANGE, value.clone());
            }
            let response = request.send().await?;
            if !validator_matches(response.headers(), &validator) {
                return Err(RangeDownloadError::ValidatorMismatch);
            }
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
    use super::{parse_content_range, response_validator, validator_matches};
    use reqwest::header::{HeaderMap, HeaderValue, ETAG, LAST_MODIFIED};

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
    fn prefers_strong_etag_and_falls_back_to_last_modified() {
        let mut headers = HeaderMap::new();
        headers.insert(ETAG, HeaderValue::from_static("\"v1\""));
        headers.insert(LAST_MODIFIED, HeaderValue::from_static("Wed, 21 Oct 2015 07:28:00 GMT"));
        let selected = response_validator(&headers).unwrap();
        assert_eq!(selected.0, ETAG);
        assert_eq!(selected.1, "\"v1\"");
        headers.insert(ETAG, HeaderValue::from_static("W/\"weak\""));
        assert_eq!(response_validator(&headers).unwrap().0, LAST_MODIFIED);
    }

    #[test]
    fn missing_validator_disables_parallel_range_mode() {
        let headers = HeaderMap::new();
        assert!(response_validator(&headers).is_none());
    }

    #[test]
    fn validator_must_match_on_every_segment() {
        let mut headers = HeaderMap::new();
        headers.insert(ETAG, HeaderValue::from_static("\"v1\""));
        let validator = response_validator(&headers);
        assert!(validator_matches(&headers, &validator));
        headers.insert(ETAG, HeaderValue::from_static("\"v2\""));
        assert!(!validator_matches(&headers, &validator));
    }

    #[test]
    fn probe_must_describe_exactly_the_first_byte() {
        assert!(super::is_probe_range(0, 0));
        assert!(!super::is_probe_range(1, 1));
        assert!(!super::is_probe_range(0, 1));
    }
}
