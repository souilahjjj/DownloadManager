$ErrorActionPreference = "Stop"
$binaryDir = "src-tauri/binaries"
New-Item -ItemType Directory -Force $binaryDir | Out-Null
$ytUrl = "https://github.com/yt-dlp/yt-dlp/releases/download/2026.12.12/yt-dlp.exe"
$ytPath = Join-Path $binaryDir "yt-dlp.exe"
Invoke-WebRequest -Uri $ytUrl -OutFile $ytPath
$ytHash = (Get-FileHash -Path $ytPath -Algorithm SHA256).Hash.ToLowerInvariant()
if ($ytHash -ne "4ecf269cf8d492df9a1e5c8b52658a2b531bb18cb7739045229707fa3d8c76b6") { throw "yt-dlp.exe SHA-256 verification failed." }
$ffUrl = "https://github.com/FFmpeg-Builds/FFmpeg-Builds/releases/download/autobuild-2026-12-30-12-43/ffmpeg-n9.1-69-g8cae55430e-win64-lgpl-9.1.zip"
$zip = Join-Path $env:RUNNER_TEMP "ffmpeg-lgpl.zip"
$extract = Join-Path $env:RUNNER_TEMP "ffmpeg-lgpl"
Invoke-WebRequest -Uri $ffUrl -OutFile $zip
$ffHash = (Get-FileHash -Path $zip -Algorithm SHA256).Hash.ToLowerInvariant()
if ($ffHash -ne "fec2fd4e14d59e99288f6f0adf8b3e842e485ade5cb4edfca0d25e331ae6f64b") { throw "FFmpeg archive SHA-256 verification failed." }
if (Test-Path $extract) { Remove-Item $extract -Recurse -Force }
Expand-Archive -Path $zip -DestinationPath $extract -Force
$ffmpeg = Get-ChildItem -Path $extract -Filter "ffmpeg.exe" -File -Recurse | Select-Object -First 1
if ($null -eq $ffmpeg -or $ffmpeg.Length -lt 10000000) { throw "The verified FFmpeg archive did not contain a valid ffmpeg.exe." }
Copy-Item $ffmpeg.FullName (Join-Path $binaryDir "ffmpeg.exe") -Force

$ffmpegPath = Join-Path $binaryDir "ffmpeg.exe"
& $ytPath --version | Out-Null
if ($LASTEXITCODE -ne 0) { throw "yt-dlp executable smoke test failed." }
& $ffmpegPath -version | Out-Null
if ($LASTEXITCODE -ne 0) { throw "FFmpeg executable smoke test failed." }

$smokeFile = Join-Path $env:RUNNER_TEMP "ffmpeg-merge-smoke.mkv"
& $ffmpegPath -hide_banner -loglevel error -f lavfi -i "color=c=black:s=320x240:d=1" -f lavfi -i "sine=frequency=1000:duration=1" -shortest -c:v mpeg4 -c:a aac $smokeFile
if ($LASTEXITCODE -ne 0 -or !(Test-Path $smokeFile) -or (Get-Item $smokeFile).Length -lt 1000) { throw "FFmpeg audio/video mux smoke test failed." }
Remove-Item $smokeFile -Force
