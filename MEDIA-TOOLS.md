# Bundled media tools

The Windows build bundles two separately licensed third-party tools:

- **yt-dlp 2026.12.12** — upstream release; SHA-256: `4ecf269cf8d492df9a1e5c8b52658a2b531bb18cb7739045229707fa3d8c76b6`.
- **FFmpeg 9.1 (LGPL build)** — Windows x64 static build `n9.1-69-g8cae55430e` from [FFmpeg-Builds release autobuild-2026-12-30-12-43](https://github.com/FFmpeg-Builds/FFmpeg-Builds/releases/tag/autobuild-2026-12-30-12-43). Archive SHA-256: `fec2fd4e14d59e99288f6f0adf8b3e842e485ade5cb4edfca0d25e331ae6f64b`.

The FFmpeg package is the upstream **LGPL variant**, not the GPL variant. FFmpeg licensing depends on enabled components and build configuration; see [FFmpeg legal information](https://www.ffmpeg.org/legal.html). The LGPL 2.1 license text is included in the repository and bundled with the Windows application. The matching FFmpeg source revision is identified by [commit 8cae55430e](https://github.com/FFmpeg/FFmpeg/commit/8cae55430e). The yt-dlp public-domain dedication is also included in the repository and application resources.

The media-tool script pins versions and verifies SHA-256 before bundling. It extracts only `ffmpeg.exe` from the static archive.
