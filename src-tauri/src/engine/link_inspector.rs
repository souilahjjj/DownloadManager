//! Lightweight inspection for direct HTTP(S) download URLs.
//! This deliberately does not pretend to extract media formats from website pages.

use serde::Serialize;
use std::time::Duration;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkInfo {
    pub final_url: String,
    pub file_name: String,
    pub content_type: String,
    pub size: Option<u64>,
    pub supports_ranges: bool,
    pub is_direct_download: bool,
    pub http_status: u16,
}

fn total_from_content_range(value: &str) -> Option<u64> {
    let (_, total) = value.strip_prefix("bytes ")?.split_once('/')?;
    if total == "*" { return None; }
    total.parse().ok()
}

fn filename_from_url(url: &reqwest::Url) -> String {
    url.path_segments()
        .and_then(|mut segments| segments.next_back())
        .filter(|name| !name.is_empty())
        .map(|name| {
            let safe: String = name.chars()
                .map(|c| if c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') { '_' } else { c })
                .take(180)
                .collect();
            if safe.is_empty() { "download".into() } else { safe }
        })
        .unwrap_or_else(|| "download".into())
}

pub async fn inspect_url(raw_url: &str) -> Result<LinkInfo, String> {
    let parsed = reqwest::Url::parse(raw_url).map_err(|_| "الرابط غير صالح.".to_string())?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err("يسمح فقط بروابط HTTP وHTTPS.".into());
    }

    let client = reqwest::Client::builder()
        .user_agent(concat!("DownloadManager/", env!("CARGO_PKG_VERSION")))
        .redirect(reqwest::redirect::Policy::limited(10))
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(25))
        .build()
        .map_err(|error| format!("Could not initialize link inspection: {error}"))?;

    let mut response = client.head(parsed.clone()).send().await
        .map_err(|error| format!("Could not inspect link: {error}"))?;
    if response.status() == reqwest::StatusCode::METHOD_NOT_ALLOWED
        || response.status() == reqwest::StatusCode::NOT_IMPLEMENTED
    {
        response = client.get(parsed)
            .header(reqwest::header::RANGE, "bytes=0-0")
            .send().await
            .map_err(|error| format!("Could not inspect link: {error}"))?;
    }

    let status = response.status();
    if !status.is_success() && status != reqwest::StatusCode::PARTIAL_CONTENT {
        return Err(format!("The server returned HTTP {status}. The link may require access or may have expired."));
    }
    let final_url = response.url().clone();
    let headers = response.headers();
    let content_type = headers.get(reqwest::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("application/octet-stream")
        .split(';').next().unwrap_or("application/octet-stream").trim().to_ascii_lowercase();
    let is_html = content_type == "text/html" || content_type == "application/xhtml+xml";
    let size = headers.get(reqwest::header::CONTENT_RANGE)
        .and_then(|value| value.to_str().ok())
        .and_then(total_from_content_range)
        .or_else(|| response.content_length());
    let accepts_ranges = headers.get("accept-ranges")
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.split(',').any(|item| item.trim().eq_ignore_ascii_case("bytes")));
    let supports_ranges = accepts_ranges || status == reqwest::StatusCode::PARTIAL_CONTENT;

    Ok(LinkInfo {
        file_name: filename_from_url(&final_url),
        final_url: final_url.to_string(),
        content_type,
        size,
        supports_ranges,
        is_direct_download: !is_html,
        http_status: status.as_u16(),
    })
}

#[cfg(test)]
mod tests {
    use super::{filename_from_url, total_from_content_range};

    #[test]
    fn parses_total_size_from_content_range() {
        assert_eq!(total_from_content_range("bytes 0-0/12345"), Some(12345));
        assert_eq!(total_from_content_range("bytes 0-0/*"), None);
        assert_eq!(total_from_content_range("invalid"), None);
    }

    #[test]
    fn extracts_safe_filename_from_url() {
        let url = reqwest::Url::parse("https://example.test/files/archive.zip").unwrap();
        assert_eq!(filename_from_url(&url), "archive.zip");
        let url = reqwest::Url::parse("https://example.test/").unwrap();
        assert_eq!(filename_from_url(&url), "download");
    }
}
