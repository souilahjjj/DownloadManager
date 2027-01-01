# DownloadManager

A native Windows download manager built with Rust and Tauri 2.

## Goals
- Compact desktop interface for Windows 10 and Windows 11+.
- Rust-first HTTP engine with adaptive parallel transfers, pause/resume, and recovery.
- Persistent task metadata using SQLite.
- Isolated media inspection/download subsystem.
- Dependency review, signed updates, and transparent licensing.

## Status
The repository now includes an initial verified HTTP Range transfer implementation and a Tauri command that saves a requested file in the Windows user's Downloads folder. It probes byte-range support, validates each `206 Partial Content` response and `Content-Range`, downloads up to 16 segments concurrently, and merges them in order. This is an early engine milestone, **not a finished download manager**. Progress reporting, cancellation/pause/resume, durable queue recovery, media extraction, packaging, and release signing remain to be implemented and verified.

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
5. Add an isolated media backend after licensing and terms review.
6. Add dependency checks, Windows packaging, signing, and releases.

## License
Project code is MIT-licensed. Third-party dependencies and bundled tools retain their own licenses; see [DEPENDENCIES.md](DEPENDENCIES.md).
