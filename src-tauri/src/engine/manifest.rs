//! Durable, append-only snapshots for resumable range downloads.
//!
//! Each snapshot is written to a unique file and renamed into place. Keeping
//! snapshots immutable avoids replace-existing rename differences on Windows.
//! The downloader does not consume this module yet; it is the persistence
//! primitive for the subsequent resume integration.

use std::{
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};
use thiserror::Error;
use tokio::io::AsyncWriteExt;

const MANIFEST_VERSION: u32 = 1;
const SNAPSHOT_PREFIX: &str = "manifest-";
static NEXT_SNAPSHOT_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DownloadManifest {
    pub version: u32,
    pub url: String,
    pub destination: PathBuf,
    pub total_bytes: u64,
    pub validator_name: String,
    pub validator_value: String,
    pub segments: Vec<SegmentRecord>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SegmentRecord {
    pub index: u32,
    pub start: u64,
    pub end: u64,
    /// Only fully verified segments are marked complete.
    pub completed_bytes: u64,
}

#[derive(Debug, Error)]
pub enum ManifestError {
    #[error("manifest format is invalid: {0}")]
    Invalid(String),
    #[error("manifest I/O failed: {0}")]
    Io(#[from] std::io::Error),
    #[error("manifest serialization failed: {0}")]
    Json(#[from] serde_json::Error),
}

impl DownloadManifest {
    /// Rejects snapshots that could cause an incorrect merge or unsafe resume.
    pub fn validate(&self) -> Result<(), ManifestError> {
        if self.version != MANIFEST_VERSION {
            return Err(ManifestError::Invalid("unsupported version".into()));
        }
        let parsed = reqwest::Url::parse(&self.url)
            .map_err(|_| ManifestError::Invalid("invalid URL".into()))?;
        if !matches!(parsed.scheme(), "http" | "https") {
            return Err(ManifestError::Invalid("unsupported URL scheme".into()));
        }
        if self.total_bytes == 0 || self.destination.as_os_str().is_empty() {
            return Err(ManifestError::Invalid("missing size or destination".into()));
        }
        if !matches!(self.validator_name.as_str(), "etag" | "last-modified")
            || self.validator_value.trim().is_empty()
        {
            return Err(ManifestError::Invalid("missing stable validator".into()));
        }
        if self.segments.is_empty() {
            return Err(ManifestError::Invalid("no segments".into()));
        }

        let mut next_start = 0u64;
        for (expected_index, segment) in self.segments.iter().enumerate() {
            if segment.index != expected_index as u32
                || segment.start != next_start
                || segment.end < segment.start
                || segment.end >= self.total_bytes
            {
                return Err(ManifestError::Invalid("segments are not a contiguous partition".into()));
            }
            let length = segment.end - segment.start + 1;
            if segment.completed_bytes != 0 && segment.completed_bytes != length {
                return Err(ManifestError::Invalid("segment is not fully verified".into()));
            }
            next_start = segment.end + 1;
        }
        if next_start != self.total_bytes {
            return Err(ManifestError::Invalid("segments do not cover the full file".into()));
        }
        Ok(())
    }
}

fn snapshot_name() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let sequence = NEXT_SNAPSHOT_ID.fetch_add(1, Ordering::Relaxed);
    format!("{SNAPSHOT_PREFIX}{nanos:032}-{sequence:08}.json")
}

/// Persists a validated immutable snapshot. The final rename targets a new
/// filename, so it does not depend on platform-specific replacement semantics.
pub async fn write_snapshot(
    work_dir: &Path,
    manifest: &DownloadManifest,
) -> Result<PathBuf, ManifestError> {
    manifest.validate()?;
    tokio::fs::create_dir_all(work_dir).await?;

    let name = snapshot_name();
    let final_path = work_dir.join(&name);
    let temp_path = work_dir.join(format!(".{name}.tmp"));
    let bytes = serde_json::to_vec(manifest)?;

    let write_result = async {
        let mut file = tokio::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp_path)
            .await?;
        file.write_all(&bytes).await?;
        file.flush().await?;
        file.sync_all().await?;
        drop(file);
        tokio::fs::rename(&temp_path, &final_path).await?;
        Ok::<(), std::io::Error>(())
    }
    .await;

    if let Err(error) = write_result {
        let _ = tokio::fs::remove_file(&temp_path).await;
        return Err(ManifestError::Io(error));
    }
    Ok(final_path)
}

/// Loads the newest valid snapshot. Invalid or interrupted snapshots are
/// ignored; callers must still re-probe the server before resuming any bytes.
pub async fn read_latest_snapshot(work_dir: &Path) -> Result<Option<DownloadManifest>, ManifestError> {
    let mut entries = match tokio::fs::read_dir(work_dir).await {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    let mut candidates = Vec::new();
    while let Some(entry) = entries.next_entry().await? {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with(SNAPSHOT_PREFIX) && name.ends_with(".json") {
            candidates.push(entry.path());
        }
    }
    candidates.sort();
    while let Some(path) = candidates.pop() {
        let bytes = match tokio::fs::read(&path).await {
            Ok(bytes) => bytes,
            Err(_) => continue,
        };
        let manifest: DownloadManifest = match serde_json::from_slice(&bytes) {
            Ok(manifest) => manifest,
            Err(_) => continue,
        };
        if manifest.validate().is_ok() {
            return Ok(Some(manifest));
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::{DownloadManifest, SegmentRecord};

    fn sample() -> DownloadManifest {
        DownloadManifest {
            version: 1,
            url: "https://example.com/archive.bin".into(),
            destination: "C:/Downloads/archive.bin".into(),
            total_bytes: 10,
            validator_name: "etag".into(),
            validator_value: "\"v1\"".into(),
            segments: vec![
                SegmentRecord { index: 0, start: 0, end: 4, completed_bytes: 5 },
                SegmentRecord { index: 1, start: 5, end: 9, completed_bytes: 0 },
            ],
        }
    }

    #[test]
    fn accepts_complete_segment_partition() {
        assert!(sample().validate().is_ok());
    }

    #[test]
    fn rejects_gaps_and_partially_verified_segments() {
        let mut manifest = sample();
        manifest.segments[1].start = 6;
        assert!(manifest.validate().is_err());

        let mut manifest = sample();
        manifest.segments[0].completed_bytes = 3;
        assert!(manifest.validate().is_err());
    }

    #[test]
    fn rejects_unsupported_validator_and_version() {
        let mut manifest = sample();
        manifest.validator_name = "none".into();
        assert!(manifest.validate().is_err());

        let mut manifest = sample();
        manifest.version = 99;
        assert!(manifest.validate().is_err());
    }
}
    #[tokio::test]
    async fn snapshot_round_trip_uses_validated_persisted_data() {
        let dir = std::env::temp_dir().join(format!(
            "download-manager-manifest-test-{}-{}",
            std::process::id(),
            super::NEXT_SNAPSHOT_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        let expected = sample();
        let path = super::write_snapshot(&dir, &expected).await.unwrap();
        assert!(path.file_name().unwrap().to_string_lossy().starts_with("manifest-"));

        let actual = super::read_latest_snapshot(&dir).await.unwrap().unwrap();
        assert_eq!(actual, expected);

        tokio::fs::remove_dir_all(&dir).await.unwrap();
    }

    #[tokio::test]
    async fn reader_ignores_interrupted_snapshot_files() {
        let dir = std::env::temp_dir().join(format!(
            "download-manager-manifest-corrupt-test-{}-{}",
            std::process::id(),
            super::NEXT_SNAPSHOT_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        tokio::fs::create_dir_all(&dir).await.unwrap();
        tokio::fs::write(dir.join("manifest-00000000000000000000000000000001-00000001.json"), b"{")
            .await.unwrap();

        assert!(super::read_latest_snapshot(&dir).await.unwrap().is_none());
        tokio::fs::remove_dir_all(&dir).await.unwrap();
    }

