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
use tokio::sync::Mutex as AsyncMutex;
use super::manifest::{self, DownloadManifest, SegmentRecord};

const TARGET_SEGMENT_SIZE: u64 = 8 * 1024 * 1024;
const MAX_SEGMENTS: usize = 16;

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
    #[error("manifest operation failed: {0}")]
    Manifest(#[from] manifest::ManifestError),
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

fn work_dir(destination: &Path) -> PathBuf {
    let mut name = destination.as_os_str().to_os_string();
    name.push(".download-manager");
    PathBuf::from(name)
}

fn part_path(work_dir: &Path, index: usize) -> PathBuf {
    work_dir.join(format!("segment-{index:04}.part"))
}

fn manifest_validator(
    validator: &Option<(reqwest::header::HeaderName, reqwest::header::HeaderValue)>,
) -> Option<(String, String)> {
    let (name, value) = validator.as_ref()?;
    Some((
        if *name == reqwest::header::ETAG { "etag" } else { "last-modified" }.into(),
        value.to_str().ok()?.to_owned(),
    ))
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

    let count = total.div_ceil(TARGET_SEGMENT_SIZE).clamp(1, MAX_SEGMENTS as u64) as usize;
    let work_dir = work_dir(destination);
    tokio::fs::create_dir_all(&work_dir).await?;
    // Recover an interrupted final-file promotion before touching the work
    // directory. If the new destination exists, promotion had succeeded and
    // only backup cleanup was interrupted; otherwise restore the old file.
    let destination_backup = work_dir.join("destination.previous");
    if tokio::fs::try_exists(&destination_backup).await? {
        if tokio::fs::try_exists(destination).await? {
            tokio::fs::remove_file(&destination_backup).await?;
        } else {
            tokio::fs::rename(&destination_backup, destination).await?;
        }
    }
    let validator_record = manifest_validator(&validator).ok_or(RangeDownloadError::RangeUnsupported)?;
    let mut ranges = Vec::with_capacity(count);
    let mut segments = Vec::with_capacity(count);
    for index in 0..count {
        let start = total.saturating_mul(index as u64) / count as u64;
        let end = total.saturating_mul((index + 1) as u64) / count as u64 - 1;
        ranges.push((index, start, end));
        segments.push(SegmentRecord { index: index as u32, start, end, completed_bytes: 0 });
    }
    let mut manifest_state = DownloadManifest {
        version: 1, url: parsed.to_string(), destination: destination.to_path_buf(), total_bytes: total,
        validator_name: validator_record.0, validator_value: validator_record.1, segments,
    };
    if let Some(saved) = manifest::read_latest_snapshot(&work_dir).await? {
        let compatible = saved.url == manifest_state.url && saved.destination == manifest_state.destination
            && saved.total_bytes == manifest_state.total_bytes
            && saved.validator_name == manifest_state.validator_name
            && saved.validator_value == manifest_state.validator_value
            && saved.segments.iter().map(|x| (x.index, x.start, x.end))
                .eq(manifest_state.segments.iter().map(|x| (x.index, x.start, x.end)));
        if compatible { manifest_state = saved; } else {
            tokio::fs::remove_dir_all(&work_dir).await?;
            tokio::fs::create_dir_all(&work_dir).await?;
        }
    }
    for segment in &mut manifest_state.segments {
        if segment.completed_bytes != 0 {
            let expected = segment.end - segment.start + 1;
            let valid = tokio::fs::metadata(part_path(&work_dir, segment.index as usize)).await
                .map(|m| m.is_file() && m.len() == expected).unwrap_or(false);
            if !valid { segment.completed_bytes = 0; }
        }
    }
    manifest::write_snapshot(&work_dir, &manifest_state).await?;
    let completed = std::sync::Arc::new(AtomicU64::new(
        manifest_state.segments.iter().map(|x| x.completed_bytes).sum()));
    let on_progress = std::sync::Arc::new(on_progress);
    on_progress(completed.load(Ordering::Relaxed), total);
    let shared_manifest = std::sync::Arc::new(AsyncMutex::new(manifest_state));
    let mut pending = Vec::new();
    {
        let state = shared_manifest.lock().await;
        for range in ranges { if state.segments[range.0].completed_bytes == 0 { pending.push(range); } }
    }
    let workers_result = stream::iter(pending.into_iter().map(|(index, start, end)| {
        let client = client.clone(); let url = parsed.clone();
        let path = part_path(&work_dir, index); let completed = completed.clone();
        let on_progress = on_progress.clone(); let validator = validator.clone();
        let shared_manifest = shared_manifest.clone(); let work_dir = work_dir.clone();
        async move {
            let mut request = client.get(url).header(reqwest::header::RANGE, format!("bytes={start}-{end}"));
            if let Some((_, value)) = &validator { request = request.header(reqwest::header::IF_RANGE, value.clone()); }
            let response = request.send().await?;
            if !validator_matches(response.headers(), &validator) { return Err(RangeDownloadError::ValidatorMismatch); }
            if response.status() != reqwest::StatusCode::PARTIAL_CONTENT { return Err(RangeDownloadError::SegmentMismatch); }
            let actual = response.headers().get(reqwest::header::CONTENT_RANGE).and_then(|v| v.to_str().ok())
                .and_then(parse_content_range).ok_or(RangeDownloadError::InvalidContentRange)?;
            if actual != (start, end, total) { return Err(RangeDownloadError::SegmentMismatch); }
            let expected = end - start + 1; let mut received = 0u64;
            let mut file = tokio::fs::File::create(&path).await?; let mut body = response.bytes_stream();
            while let Some(chunk) = body.next().await {
                let chunk = chunk?;
                if received.saturating_add(chunk.len() as u64) > expected { return Err(RangeDownloadError::LengthMismatch); }
                file.write_all(&chunk).await?; received += chunk.len() as u64;
                let total_received = completed.fetch_add(chunk.len() as u64, Ordering::Relaxed) + chunk.len() as u64;
                on_progress(total_received, total);
            }
            file.flush().await?; file.sync_all().await?;
            if received != expected { return Err(RangeDownloadError::LengthMismatch); }
            let mut state = shared_manifest.lock().await;
            state.segments[index].completed_bytes = received;
            manifest::write_snapshot(&work_dir, &state).await?;
            Ok::<(), RangeDownloadError>(())
        }
    })).buffer_unordered(count.min(16)).try_collect::<Vec<_>>().await;
    workers_result?;
    let merged_path = work_dir.join("merged.tmp");
    let merge_result = async {
        let mut output = tokio::fs::File::create(&merged_path).await?;
        for index in 0..count {
            let mut part = tokio::fs::File::open(part_path(&work_dir, index)).await?;
            tokio::io::copy(&mut part, &mut output).await?;
        }
        output.flush().await?; output.sync_all().await?; drop(output);
        if tokio::fs::metadata(&merged_path).await?.len() != total { return Err(RangeDownloadError::LengthMismatch); }
        if tokio::fs::try_exists(destination).await? {
            let backup = work_dir.join("destination.previous");
            if tokio::fs::try_exists(&backup).await? {
                return Err(RangeDownloadError::Io(std::io::Error::new(
                    std::io::ErrorKind::AlreadyExists,
                    "an interrupted destination replacement needs recovery",
                )));
            }
            tokio::fs::rename(destination, &backup).await?;
            if let Err(error) = tokio::fs::rename(&merged_path, destination).await {
                if let Err(restore_error) = tokio::fs::rename(&backup, destination).await {
                    return Err(RangeDownloadError::Io(std::io::Error::new(
                        restore_error.kind(),
                        format!("promotion failed ({error}) and restore failed ({restore_error})"),
                    )));
                }
                return Err(RangeDownloadError::Io(error));
            }
            tokio::fs::remove_file(backup).await?;
        } else {
            tokio::fs::rename(&merged_path, destination).await?;
        }
        Ok::<(), RangeDownloadError>(())
    }.await;
    if merge_result.is_ok() { tokio::fs::remove_dir_all(&work_dir).await?; }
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
