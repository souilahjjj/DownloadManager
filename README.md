# DownloadManager

A native Windows download manager built with Rust and Tauri 2.

## Goals
- Compact desktop interface for Windows 10 and Windows 11+.
- Rust-first HTTP engine with adaptive parallel transfers, pause/resume, and recovery.
- Persistent task metadata using SQLite.
- Isolated media inspection/download subsystem.
- Dependency review, signed updates, and transparent licensing.

## Status
This is the initial application foundation, **not a finished download manager**. Segmented transfers, durable pause/resume, recovery, media extraction, packaging, and release signing remain to be implemented and verified.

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
1. Establish the desktop shell and safe HTTP transfer foundation.
2. Add adaptive HTTP Range transfers, pause/resume, retries, and cancellation.
3. Add SQLite persistence and crash-safe recovery.
4. Build the compact task UI and Windows integration.
5. Add an isolated media backend after licensing and terms review.
6. Add dependency checks, Windows packaging, signing, and releases.

## License
Project code is MIT-licensed. Third-party dependencies and bundled tools retain their own licenses; see [DEPENDENCIES.md](DEPENDENCIES.md).
