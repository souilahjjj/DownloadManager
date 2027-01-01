async fn cleanup_task_artifacts(task: &DownloadTask, destination: &Path) -> Result<(), String> {
    async fn remove_owned_file(path: &Path) -> Result<(), String> {
        match tokio::fs::symlink_metadata(path).await {
            Ok(meta) if meta.file_type().is_file() => {
                tokio::fs::remove_file(path).await
                    .map_err(|e| format!("Could not remove temporary download artifact: {e}"))?;
            }
            Ok(_) => return Err("Refusing to remove a non-file download artifact.".into()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(format!("Could not inspect download artifact: {error}")),
        }
        Ok(())
    }

    // HTTP fallback and yt-dlp both use a sibling .part file. yt-dlp may also
    // leave a .ytdl state file when a video transfer is interrupted.
    remove_owned_file(&append_suffix(destination, ".download-part")).await?;
    if task.kind == "video" {
        remove_owned_file(&append_suffix(destination, ".part")).await?;
        remove_owned_file(&append_suffix(destination, ".ytdl")).await?;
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
    Ok(())
}