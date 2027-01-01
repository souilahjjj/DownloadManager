# DownloadManager

A native Windows download manager built with Rust and Tauri 2.

## Goals
- Compact desktop interface for Windows 10 and Windows 11+.
- General-purpose downloads for files of any type: games, installers, applications, archives, disk images, video, audio, images, documents, and unknown or custom file extensions. The downloader must not impose an allowlist of file extensions.
- Broad website compatibility: support direct file URLs from ordinary websites and, through a separate site-adapter/media-extraction layer, supported pages that expose downloadable files or media.
- Rust-first HTTP engine with adaptive parallel transfers, pause/resume, and recovery.
- Persistent task metadata using SQLite.
- Isolated, replaceable media/site extraction subsystem.
- Dependency review, signed updates, and transparent licensing.

## Universal file-download behavior
The ordinary file-download engine is intended to download any file that the supplied server URL makes available, regardless of its extension or whether it is a game, program, installer, archive, media file, or document. It should preserve the server-provided filename when safe, allow a user-selected filename and destination, and handle large files without loading the entire download into memory.

High-speed mode should use HTTP byte ranges and parallel segments only when the server correctly supports them. The engine should adapt concurrency to server behavior, network throughput, file size, and disk performance, and fall back to a safe single-stream transfer when range requests are unsupported. No download manager can exceed limits imposed by the hosting server, network connection, storage device, authentication, or access restrictions.

## Website compatibility
The target is broad compatibility, not a promise that every URL on every website can be downloaded. A direct downloadable HTTP(S) URL can be handled by the general file engine. A webpage URL may require a dedicated extractor or site adapter to discover the actual download URL, available media formats, and permitted audio/subtitle tracks. Adapters must be isolated from the core downloader, replaceable as sites change, and reviewed for licensing, site terms, security, and maintenance before inclusion.

Some websites require login, cookies, JavaScript challenges, or region-specific access. DRM-protected media, private content, and server-side restrictions cannot be bypassed by this application. The app must not claim universal support where an extractor cannot reliably access the content.

## Clipboard convenience
While the desktop app is running, it can detect copied HTTP(S) links from the system clipboard and prefill the download URL. It must not start a download without the user's explicit action.

## Status
The repository includes an initial HTTP Range transfer implementation and a Tauri command that saves a requested file in the Windows user's Downloads folder. It probes byte-range support, validates each `206 Partial Content` response and `Content-Range`, downloads up to 16 segments concurrently, and merges them in order. The desktop app also includes clipboard-link detection. This is an early milestone, **not a finished download manager**. Progress reporting, cancellation/pause/resume, durable queue recovery, robust website/media extraction, packaging, and release signing remain to be implemented and verified.

## Stack
Rust stable, Tauri 2, Tokio, Reqwest with Rustls. SQLite is planned for task persistence.

## Development
Install stable Rust and the Windows prerequisites for Tauri 2 (Microsoft C++ Build Tools and WebView2).

```powershell
cargo check --workspace
cargo run --manifest-path src-tauri/Cargo.toml
```

## Security
Read [SECURITY.md](SECURITY.md) and [DEPENDENCIES.md](DEPENDENCIES.md). A successful build is not a security audit.

## Roadmap
1. Establish the desktop shell and safe HTTP transfer foundation. (in progress)
2. Add progress reporting, adaptive HTTP Range transfers, pause/resume, retries, and cancellation.
3. Add SQLite persistence and crash-safe recovery.
4. Build the compact task UI and Windows integration.
5. Add a replaceable site-adapter/media extraction layer after licensing, security, and terms review.
6. Add dependency checks, Windows packaging, signing, and releases.

## License
Project code is MIT-licensed. Third-party dependencies and bundled tools retain their own licenses; see [DEPENDENCIES.md](DEPENDENCIES.md).
