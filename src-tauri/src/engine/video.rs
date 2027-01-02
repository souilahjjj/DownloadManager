use serde::Serialize;
use serde_json::Value;
use std::{path::PathBuf, process::Stdio};
use tokio::process::Command;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VideoFormat {
    pub format_id: String,
    pub ext: String,
    pub resolution: String,
    pub height: Option<u64>,
    pub note: String,
    pub has_video: bool,
    pub has_audio: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VideoInfo {
    pub title: String,
    pub duration: Option<f64>,
    pub formats: Vec<VideoFormat>,
    pub subtitles: Vec<String>,
    pub automatic_captions: Vec<String>,
}

pub fn validate_format_selection(format_id: &str) -> Result<bool, String> {
    let merge_audio = format_id.ends_with("+bestaudio/best");
    let base_format = format_id.strip_suffix("+bestaudio/best").unwrap_or(format_id);
    if base_format.is_empty()
        || base_format.len() > 100
        || !base_format.bytes().all(|b| b.is_ascii_alphanumeric() || b == 45 || b == 95 || b == 46)
    {
        return Err("Invalid video format selection.".into());
    }
    Ok(merge_audio)
}

#[cfg(test)]
mod format_selection_tests {
    use super::validate_format_selection;

    #[test]
    fn accepts_plain_ytdlp_format_ids() {
        assert_eq!(validate_format_selection("137").unwrap(), false);
        assert_eq!(validate_format_selection("dash-720.1").unwrap(), false);
    }

    #[test]
    fn accepts_only_the_app_generated_audio_merge_selector() {
        assert_eq!(validate_format_selection("137+bestaudio/best").unwrap(), true);
    }

    #[test]
    fn rejects_arbitrary_format_expressions() {
        assert!(validate_format_selection("").is_err());
        assert!(validate_format_selection("137;echo-bad").is_err());
        assert!(validate_format_selection("137+bestaudio").is_err());
        assert!(validate_format_selection("137/ best").is_err());
    }
}

fn ytdlp_path(resource_dir: Option<PathBuf>) -> PathBuf {
    if let Some(dir) = resource_dir {
        let candidate = dir.join("yt-dlp.exe");
        if candidate.is_file() { return candidate; }
    }
    PathBuf::from("yt-dlp.exe")
}

pub async fn inspect(url: &str, resource_dir: Option<PathBuf>) -> Result<VideoInfo, String> {
    let parsed = reqwest::Url::parse(url).map_err(|_| "Invalid video URL.")?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err("Only HTTP and HTTPS video URLs are allowed.".into());
    }
    let output = Command::new(ytdlp_path(resource_dir))
        .arg("--dump-single-json")
        .arg("--skip-download")
        .arg("--no-warnings")
        .arg("--no-playlist")
        .arg("--")
        .arg(parsed.as_str())
        .stdin(Stdio::null())
        .stderr(Stdio::piped())
        .stdout(Stdio::piped())
        .output().await
        .map_err(|e| format!("Could not start yt-dlp. The bundled media engine may be missing: {e}"))?;
    if !output.status.success() {
        let error = String::from_utf8_lossy(&output.stderr);
        return Err(error.lines().rev().find(|line| !line.trim().is_empty())
            .unwrap_or("The media site could not provide video information.").to_string());
    }
    let data: Value = serde_json::from_slice(&output.stdout)
        .map_err(|e| format!("yt-dlp returned invalid metadata: {e}"))?;
    let title = data.get("title").and_then(Value::as_str).unwrap_or("video").to_string();
    let duration = data.get("duration").and_then(Value::as_f64);
    let mut formats = Vec::new();
    if let Some(items) = data.get("formats").and_then(Value::as_array) {
        for item in items {
            let id = item.get("format_id").and_then(Value::as_str).unwrap_or_default();
            if id.is_empty() { continue; }
            let vcodec = item.get("vcodec").and_then(Value::as_str).unwrap_or("none");
            let acodec = item.get("acodec").and_then(Value::as_str).unwrap_or("none");
            let has_video = vcodec != "none";
            let has_audio = acodec != "none";
            let height = item.get("height").and_then(Value::as_u64);
            let resolution = item.get("resolution").and_then(Value::as_str)
                .map(str::to_owned)
                .or_else(|| height.map(|h| format!("{h}p")))
                .unwrap_or_else(|| if has_audio { "Audio".into() } else { "Unknown".into() });
            let ext = item.get("ext").and_then(Value::as_str).unwrap_or("?").to_string();
            let note = item.get("format_note").and_then(Value::as_str).unwrap_or("").to_string();
            formats.push(VideoFormat { format_id: id.to_string(), ext, resolution, height, note, has_video, has_audio });
        }
    }
    formats.sort_by(|a,b| b.has_video.cmp(&a.has_video).then_with(|| b.height.cmp(&a.height)).then_with(|| b.has_audio.cmp(&a.has_audio)));
    let languages = |key: &str| -> Vec<String> {
        data.get(key).and_then(Value::as_object).map(|map| map.keys().cloned().collect()).unwrap_or_default()
    };
    Ok(VideoInfo { title, duration, formats, subtitles: languages("subtitles"), automatic_captions: languages("automatic_captions") })
}

pub async fn download(url: &str, format_id: &str, subtitle_lang: Option<&str>, destination: &std::path::Path, resource_dir: Option<PathBuf>, mut progress: impl FnMut(u64,u64)) -> Result<(),String> {
 let parsed=reqwest::Url::parse(url).map_err(|_| "Invalid video URL.")?;
 if !matches!(parsed.scheme(),"http"|"https") { return Err("Only HTTP and HTTPS video URLs are allowed.".into()); }
 if destination.exists() {
  return Err("A file with this name already exists. Choose another name or remove the existing file first.".into());
 }
 let merge_audio = validate_format_selection(format_id)?;
 let ffmpeg_path = resource_dir.as_ref().map(|dir| dir.join("ffmpeg.exe"));
 let mut command=Command::new(ytdlp_path(resource_dir));
 if merge_audio {
  let ffmpeg = ffmpeg_path.filter(|path| path.is_file())
   .ok_or_else(|| "FFmpeg is missing. Rebuild or reinstall the application to enable high-quality video merging.".to_string())?;
  command.arg("--ffmpeg-location").arg(ffmpeg).arg("--merge-output-format").arg("mkv");
 }
 command.arg("--no-playlist").arg("--newline").arg("--continue").arg("--no-overwrites").arg("--concurrent-fragments").arg("8").arg("--format").arg(format_id).arg("--output").arg(destination).arg("--progress-template").arg("download:DM_PROGRESS:%(progress.downloaded_bytes)s|%(progress.total_bytes)s|%(progress.total_bytes_estimate)s")
  .arg("--retries").arg("10").arg("--fragment-retries").arg("10").arg("--socket-timeout").arg("30").arg("--").arg(parsed.as_str()).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
 if let Some(language)=subtitle_lang.filter(|s| !s.is_empty()) {
  if language.len()>32 || !language.bytes().all(|b| b.is_ascii_alphanumeric() || b==45 || b==95) { return Err("Invalid subtitle language selection.".into()); }
  command.arg("--write-subs").arg("--write-auto-subs").arg("--sub-langs").arg(language).arg("--sub-format").arg("best");
 }
 #[cfg(windows)]
 {
  use std::os::windows::process::CommandExt;
  command.as_std_mut().creation_flags(0x08000000);
 }
 let mut child=command.spawn().map_err(|e|format!("Could not start yt-dlp: {e}"))?;
 let stdout=child.stdout.take().ok_or_else(||"Could not read media engine progress.".to_string())?;
 let stderr=child.stderr.take().ok_or_else(||"Could not read media engine errors.".to_string())?;
 use tokio::io::{AsyncBufReadExt,AsyncReadExt,BufReader};
 let stderr_task=tokio::spawn(async move {
  let mut bytes=Vec::new();
  let mut reader=stderr;
  reader.read_to_end(&mut bytes).await.map(|_| bytes)
 });
 let mut lines=BufReader::new(stdout).lines();
 while let Some(line)=lines.next_line().await.map_err(|e|format!("Could not read media engine output: {e}"))? {
  if let Some(values)=line.strip_prefix("DM_PROGRESS:") {
   let mut p=values.split('|');
   let d=p.next().and_then(|x|x.parse::<u64>().ok()).unwrap_or(0);
   let exact=p.next().and_then(|x|x.parse::<u64>().ok()).unwrap_or(0);
   let estimate=p.next().and_then(|x|x.parse::<u64>().ok()).unwrap_or(0);
   let total=if exact>0 {exact} else {estimate};
   progress(d,total);
  }
 }
 let status=child.wait().await.map_err(|e|format!("Could not wait for media engine: {e}"))?;
 let stderr=stderr_task.await.ok().and_then(Result::ok).unwrap_or_default();
 if !status.success() {
  let detail=String::from_utf8_lossy(&stderr);
  let reason=detail.lines().rev().find(|line|!line.trim().is_empty())
   .unwrap_or("The selected format may no longer be available.");
  return Err(format!("Video download failed (yt-dlp exit code: {}): {}",status.code().map(|x|x.to_string()).unwrap_or_else(||"unknown".into()),reason));
 }
 Ok(())
}
