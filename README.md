# DownloadManager

A native Windows download manager built with Rust and Tauri 2.

## Current implementation status

This is an active development build, not yet a complete public release.

Implemented and covered by automated tests:
- HTTP and HTTPS file downloads with parallel byte ranges when the server provides valid ranges and a stable validator; otherwise a single-stream fallback is used.
- Up to three queued downloads at a time.
- Live progress and transfer-speed display.
- Pause, resume, cancel, and recovery of queued/interrupted tasks after restarting the app.
- Durable manifests for verified range segments, allowing safe resume when the remote file validator still matches.
- User-selected destination folders and Windows Downloads as the default.
- Clipboard link detection (HTTP/HTTPS only); copying a link never starts a download automatically.
- Direct-link inspection using HTTP headers, final redirect URL, content type, size, and range support.
- Website video metadata and format inspection through yt-dlp, including available video/audio formats and subtitle languages.
- Selection of combined formats or separate video-only streams with audio merging through the bundled LGPL FFmpeg build. Merged separate streams are saved as MKV; selected subtitles are saved as sidecar files.
- Download history, safe temporary-file cleanup, and separate actions to remove a record or a completed file.
- Arabic and English interface.

Not yet implemented:
- Runtime verification against a representative set of real video sites, including pause/resume/cancel during FFmpeg merge.
- Embedded subtitles (currently saved as sidecar files).
- Automatic retries, configurable bandwidth limits, and advanced scheduling.
- Signed Windows installers and a public release.

## Download behavior

The ordinary file downloader accepts direct HTTP(S) URLs and does not restrict file extensions. Parallel mode is used only when the server returns valid byte-range responses and exposes a stable ETag or Last-Modified validator. Otherwise the app falls back to a single HTTP stream. The fallback restarts from the beginning after interruption; verified range segments can be resumed when the server representation remains unchanged.

A webpage URL is not necessarily a direct file URL. For supported media sites, the video panel uses yt-dlp to inspect available formats and extract streams; support depends on yt-dlp's current site extractors. Some sites may require user authentication, cookies, or other access that is not configured by default. DRM, private content, and server-side access restrictions are not bypassed. Separate video/audio streams are merged into MKV with the bundled FFmpeg executable; subtitles are saved separately.

## Application icon and desktop shortcut

The branded icon source is `src-tauri/icons/download-manager.svg`. The Windows build generates the platform icon set with `cargo tauri icon icons/download-manager.svg` before packaging. The NSIS installer creates a `DownloadManager` shortcut on the current user's desktop and removes it when the app is uninstalled. The MSI package continues to use its standard shortcuts.

## Windows installer and security warning

The GitHub Actions workflow builds MSI and NSIS installers. Successful compilation and packaging do not mean the installers are code-signed or that the app has been runtime-tested on every Windows configuration.

Unsigned installers may trigger Microsoft Defender SmartScreen's “Windows protected your PC” or unknown-publisher warning. This is expected for unsigned builds. A trustworthy publisher identity requires a valid Windows code-signing certificate and signing each distributed executable/installer. There is no safe source-code change that can guarantee removal of SmartScreen warnings without signing and publisher reputation. See WINDOWS-SIGNING.md.

## Stack

Rust stable, Tauri 2, Tokio, Reqwest with Rustls, yt-dlp, and FFmpeg.

## Development

Install stable Rust and the Windows prerequisites for Tauri 2 (Microsoft C++ Build Tools and WebView2).

Run cargo check --workspace, cargo test --workspace, and cargo run --manifest-path src-tauri/Cargo.toml from the repository root.

## Security

Read SECURITY.md and WINDOWS-SIGNING.md. The project has not undergone an independent security audit. Do not treat a successful CI build as a security certification.

## Roadmap

1. Strengthen transfer correctness, cancellation, retries, and recovery.
2. Finish the Windows user experience and verify real installation/runtime behavior.
3. Verify real-site media downloads, high-resolution stream merging, and video-task pause/resume/cancel behavior.
4. Add signed installers and a repeatable public release process.

## License

Project code is MIT-licensed. Third-party dependencies and bundled tools retain their own licenses. See [MEDIA-TOOLS.md](MEDIA-TOOLS.md) for pinned versions, checksums, and notices.
