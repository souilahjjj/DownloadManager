# Dependency Governance

## Initial direct dependency inventory

| Component | Purpose | License to verify |
|---|---|---|
| Rust standard library | Core language/runtime | MIT OR Apache-2.0 |
| Tauri 2 | Desktop shell | MIT OR Apache-2.0 |
| Tokio | Async runtime and filesystem I/O | MIT |
| Reqwest | HTTP client | MIT OR Apache-2.0 |
| Rustls | TLS via Reqwest | Apache-2.0 OR ISC |
| futures-util | Async stream utilities | MIT OR Apache-2.0 |
| thiserror | Error types | MIT OR Apache-2.0 |
| tracing | Diagnostics | MIT |
| tracing-subscriber | Logging | MIT |

This is an initial inventory, not a substitute for checking exact resolved versions and transitive dependencies.

## Rules
1. Commit and review `Cargo.lock` for application builds.
2. Prefer actively maintained upstream projects and official release channels.
3. Review licenses and notices for all direct and transitive dependencies before distribution.
4. Run `cargo audit` and `cargo deny check` in CI once configured.
5. Do not bundle a media extractor or FFmpeg binary until its license, provenance, redistribution terms, and update process have been reviewed.
6. Document the reason for every new direct dependency.

## Media subsystem
Keep media extraction behind an internal interface. Do not assume third-party extractors permit commercial redistribution or production use; review current upstream licenses and terms before selecting or bundling one.
