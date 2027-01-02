const urlInput = document.getElementById("url");
const nameInput = document.getElementById("filename");
const startButton = document.getElementById("start");
const statusLine = document.getElementById("status");
const fileTab = document.getElementById("file-tab");
const videoTab = document.getElementById("video-tab");
const filePanel = document.getElementById("file-panel");
const videoPanel = document.getElementById("video-panel");
const languageToggle = document.getElementById("language-toggle");

const messages = {
  ar: {
    subtitle: "مدير تحميلات خفيف وسريع لنظام Windows",
    fileTab: "تنزيل ملف", videoTab: "تنزيل فيديو",
    fileHint: "انسخ أي رابط تحميل وسيظهر هنا تلقائياً. لن يبدأ التنزيل إلا بعد ضغطك على زر البدء.",
    urlLabel: "رابط التحميل", filenameLabel: "اسم الملف", start: "ابدأ التحميل",
    videoHint: "حلّل رابط فيديو لاستخراج العنوان والجودات والصيغ والترجمات التي يتيحها الموقع.",
    videoUrlLabel: "رابط الفيديو", analyze: "تحليل الفيديو", analyzing: "جارٍ تحليل الفيديو…", videoEngineNote: "يمكن دمج مسارات الفيديو والصوت عالية الجودة عبر FFmpeg، وتُحفظ الترجمة كملف جانبي.", inspectReady: "أدخل رابطاً مباشراً لفحصه.", linkReady: "الرابط مباشر ويمكن تنزيله. ", notDirect: "هذا رابط صفحة ويب وليس ملفاً مباشراً؛ استخراج الفيديوهات من المواقع غير متاح بعد. النوع: ",
    ready: "جاهز. تُحفظ الملفات في مجلد التنزيلات في Windows.",
    videoUnavailable: "فحص الرابط المباشر.",
    fileReady: "جاهز. انسخ رابط HTTP أو HTTPS وسألتقطه تلقائياً.",
    captured: "تم التقاط الرابط المنسوخ. راجع الاسم ثم اضغط ابدأ التحميل.",
    missing: "أدخل رابط التحميل واسم الملف.", missingUrl: "أدخل الرابط المراد فحصه.",
    invalid: "الرابط غير صالح.", protocol: "يسمح فقط بروابط HTTP وHTTPS.",
    checking: "جارٍ فحص دعم الاتصالات المتوازية وبدء التنزيل…",
    downloading: "جارٍ التحميل…", complete: "اكتمل التنزيل: ",
    failed: "فشل التنزيل: ",
    foot: "يلتقط البرنامج روابط HTTP وHTTPS دون بدء التنزيل تلقائياً، ويدعم تحليل مواقع الفيديو واختيار الصيغ ودمج الصوت والفيديو عبر FFmpeg؛ يختلف الدعم حسب الموقع.",
    progress: "التقدم", speed: "السرعة", averageSpeed: "المتوسط", eta: "الوقت المتبقي", downloaded: "تم تنزيل",
    chooseFolder: "اختيار مجلد الحفظ", defaultFolder: "Downloads",
    switch: "English", tasks: "التنزيلات", langName: "ar"
  },
  en: {
    subtitle: "A lightweight, fast download manager for Windows",
    fileTab: "File download", videoTab: "Video download",
    fileHint: "Copy any download link and it will appear here automatically. Nothing downloads until you press Start.",
    urlLabel: "Download URL", filenameLabel: "File name", start: "Start download",
    videoHint: "Analyze a video URL to list its title, available formats, qualities and subtitles.",
    videoUrlLabel: "Video URL", analyze: "Analyze video", analyzing: "Analyzing video…", videoEngineNote: "Separate high-quality video and audio streams can be merged with FFmpeg; subtitles are saved as sidecar files.", inspectReady: "Enter a direct URL to inspect.", linkReady: "This is a direct download link. ", notDirect: "This is a webpage, not a direct file. Website video extraction is not available yet. Type: ",
    ready: "Ready. Files are saved in your Windows Downloads folder.",
    videoUnavailable: "Direct link inspection.",
    fileReady: "Ready. Copy an HTTP or HTTPS link and it will be picked up automatically.",
    captured: "Copied link detected. Check the filename, then press Start download.",
    missing: "Enter both a download URL and a file name.", missingUrl: "Enter a URL to inspect.",
    invalid: "The URL is invalid.", protocol: "Only HTTP and HTTPS URLs are allowed.",
    checking: "Checking parallel range support and starting download…",
    downloading: "Downloading…", complete: "Download complete: ",
    failed: "Download failed: ",
    foot: "The app detects copied HTTP and HTTPS links without auto-starting downloads. Video sites can be inspected with yt-dlp, formats selected, and separate audio/video streams merged with FFmpeg; support varies by site.",
    progress: "Progress", speed: "Speed", averageSpeed: "Average", eta: "Time left", downloaded: "Downloaded",
    chooseFolder: "Choose save folder", defaultFolder: "Downloads",
    switch: "العربية", tasks: "Downloads", langName: "en"
  }
};

let language = "ar";
let currentMode = "file";
let busy = false;
let lastClipboardUrl = "";
let speedSamples = new Map();
let destinationDir = null;

function t(key) { return messages[language][key]; }

function setStatus(key, suffix = "") {
  statusLine.textContent = t(key) + suffix;
}

function applyLanguage(nextLanguage) {
  language = nextLanguage === "en" ? "en" : "ar";
  const en = language === "en";
  document.documentElement.lang = language;
  document.documentElement.dir = en ? "ltr" : "rtl";
  document.getElementById("subtitle").textContent = t("subtitle");
  document.getElementById("tasks-heading").textContent = t("tasks");
  fileTab.textContent = t("fileTab");
  videoTab.textContent = t("videoTab");
  fileTab.parentElement.setAttribute("aria-label", en ? "Download mode" : "نوع التنزيل");
  document.getElementById("file-hint").textContent = t("fileHint");
  document.getElementById("url-label").textContent = t("urlLabel");
  document.getElementById("filename-label").textContent = t("filenameLabel");
  document.getElementById("video-hint").textContent = t("videoHint");
  document.getElementById("video-url-label").textContent = t("videoUrlLabel");
  document.getElementById("analyze").textContent = t("analyze");
  document.getElementById("video-engine-note").textContent = t("videoEngineNote");
  document.getElementById("footnote").textContent = t("foot");
  languageToggle.textContent = t("switch");
  languageToggle.setAttribute("aria-label", en ? "Switch to Arabic" : "التبديل إلى الإنجليزية");
  startButton.textContent = busy ? t("downloading") : t("start");
  setStatus(currentMode === "video" ? "inspectReady" : "ready");
  document.getElementById("progress-label").textContent = t("progress");
  document.getElementById("speed-label").textContent = t("speed");
  document.getElementById("average-speed-label").textContent = t("averageSpeed");
  document.getElementById("downloaded-label").textContent = t("downloaded");
  document.getElementById("eta-label").textContent = t("eta");
  document.getElementById("choose-folder").textContent = t("chooseFolder");
  document.getElementById("destination-path").textContent = destinationDir || t("defaultFolder");
  try { localStorage.setItem("download-manager-language", language); } catch { /* Storage may be unavailable. */ }
}

function selectMode(mode) {
  currentMode = mode === "video" ? "video" : "file";
  const video = currentMode === "video";
  filePanel.hidden = video;
  videoPanel.hidden = !video;
  fileTab.classList.toggle("active", !video);
  videoTab.classList.toggle("active", video);
  fileTab.setAttribute("aria-selected", String(!video));
  videoTab.setAttribute("aria-selected", String(video));
  setStatus(video ? "inspectReady" : "fileReady");
}

function filenameFromUrl(parsed) {
  const segment = parsed.pathname.split("/").filter(Boolean).pop();
  if (!segment) return "download";
  try {
    const decoded = decodeURIComponent(segment);
    return decoded.replace(/[\\/:*?"<>|\x00-\x1f]/g, "_").slice(0, 180) || "download";
  } catch {
    return "download";
  }
}

async function checkClipboard() {
  if (busy) return;
  try {
    const text = await window.__TAURI__.core.invoke("read_clipboard_text");
    if (typeof text !== "string") return;
    const candidate = text.trim();
    if (!candidate || candidate === lastClipboardUrl) return;
    let parsed;
    try { parsed = new URL(candidate); } catch { return; }
    if (parsed.protocol !== "http:" && parsed.protocol !== "https:") return;
    lastClipboardUrl = candidate;
    urlInput.value = candidate;
    if (!nameInput.value.trim()) nameInput.value = filenameFromUrl(parsed);
    if (currentMode === "file") setStatus("captured");
  } catch {
    // Clipboard may be temporarily unavailable or locked by another application.
  }
}

languageToggle.addEventListener("click", () => applyLanguage(language === "ar" ? "en" : "ar"));
async function chooseDestination() {
  try {
    const selected = await window.__TAURI__.dialog.open({ directory: true, multiple: false });
    if (typeof selected === "string" && selected) {
      destinationDir = selected;
      document.getElementById("destination-path").textContent = selected;
      document.getElementById("video-destination-path").textContent = selected;
    }
  } catch (error) { setStatus("failed", String(error)); }
}
document.getElementById("choose-folder").addEventListener("click", chooseDestination);
document.getElementById("choose-video-folder").addEventListener("click", chooseDestination);
fileTab.addEventListener("click", () => selectMode("file"));
videoTab.addEventListener("click", () => selectMode("video"));

document.getElementById("analyze").addEventListener("click", async () => {
  const rawUrl = document.getElementById("video-url").value.trim();
  if (!rawUrl) { setStatus("missingUrl"); return; }
  let parsed;
  try { parsed = new URL(rawUrl); } catch { setStatus("invalid"); return; }
  if (parsed.protocol !== "http:" && parsed.protocol !== "https:") {
    setStatus("protocol");
    return;
  }

  const button = document.getElementById("analyze");
  button.disabled = true;
  button.textContent = t("analyzing");
  setStatus("analyzing");
  try {
    const info = await window.__TAURI__.core.invoke("inspect_video_url", { url: rawUrl });
    document.getElementById("video-results").hidden = false;
    document.getElementById("video-title").textContent = info.title;
    const videoDownloadButton = document.getElementById("download-video");
    videoDownloadButton.disabled = true;
    const videoFilename = document.getElementById("video-filename");
    if (!videoFilename.value.trim()) videoFilename.value = (info.title || "video").replace(/[\\/:*?"<>|\\x00-\\x1f]/g, "_").slice(0, 140);
    const select = document.getElementById("video-format");
    select.replaceChildren();
    for (const format of info.formats.filter(item => item.hasVideo || item.hasAudio)) {
      const option = document.createElement("option");
      const needsMerge = format.hasVideo && !format.hasAudio;
      option.value = needsMerge ? `${format.formatId}+bestaudio/best` : format.formatId;
      option.dataset.outputExt = needsMerge ? "mkv" : format.ext;
      option.textContent = `${format.resolution} · ${needsMerge ? "MKV (video + audio)" : format.ext} · ${format.hasVideo ? "video" : "audio"}${format.hasAudio || needsMerge ? " + audio" : ""} ${format.note}`;
      select.append(option);
    }
    const langs = [...new Set([...(info.subtitles || []), ...(info.automaticCaptions || [])])];
    const subtitleSelect = document.getElementById("video-subtitle");
    subtitleSelect.replaceChildren();
    const none = document.createElement("option");
    none.value = "";
    none.textContent = language === "ar" ? "بدون ترجمة" : "No subtitles";
    subtitleSelect.append(none);
    for (const lang of langs) {
      const option = document.createElement("option");
      option.value = lang;
      option.textContent = lang;
      subtitleSelect.append(option);
    }
    document.getElementById("video-subtitles").textContent = (language === "ar" ? "الترجمات المتاحة: " : "Available subtitles: ") + (langs.join(", ") || (language === "ar" ? "لا توجد" : "none"));
    videoDownloadButton.disabled = select.options.length === 0;
    setStatus("linkReady", ` · ${info.formats.length} ${language === "ar" ? "صيغة متاحة" : "formats found"}`);
  } catch (error) {
    setStatus("failed", String(error));
  } finally {
    button.disabled = false;
    button.textContent = t("analyze");
  }
});


document.getElementById("download-video").addEventListener("click", async () => {
  const rawUrl = document.getElementById("video-url").value.trim();
  const select = document.getElementById("video-format");
  if (!rawUrl || !select.value) { setStatus("missingUrl"); return; }
  const button = document.getElementById("download-video");
  button.disabled = true;
  try {
    const title = document.getElementById("video-title").textContent || "video";
    const safeTitle = title.split("").map(c => ["/", "\\", ":", "*", "?", "\"", "<", ">", "|"].includes(c) ? "_" : c).join("").slice(0, 140) || "video";
    const ext = select.selectedOptions[0]?.dataset.outputExt || "mp4";
    let fileName = document.getElementById("video-filename").value.trim() || (safeTitle + "." + ext);
    fileName = fileName.replace(/[\\/:*?"<>|\\x00-\\x1f]/g, "_").slice(0, 180);
    if (!/\\.[A-Za-z0-9]{2,5}$/.test(fileName)) fileName += "." + ext;
    const taskId = await window.__TAURI__.core.invoke("start_video_download", {
      url: rawUrl,
      fileName,
      destinationDir,
      formatId: select.value,
      subtitleLang: document.getElementById("video-subtitle").value || null
    });
    setStatus("checking", " (" + taskId + ")");
    await refreshTasks();
  } catch (error) {
    setStatus("failed", String(error));
  } finally {
    button.disabled = false;
  }
});

startButton.addEventListener("click", async () => {
  const url = urlInput.value.trim();
  const fileName = nameInput.value.trim();
  if (!url || !fileName) { setStatus("missing"); return; }

  let parsed;
  try { parsed = new URL(url); } catch { setStatus("invalid"); return; }
  if (parsed.protocol !== "https:" && parsed.protocol !== "http:") {
    setStatus("protocol");
    return;
  }

  busy = true;
  startButton.disabled = true;
  startButton.textContent = t("downloading");
  setStatus("checking");
  const progressBar = document.getElementById("progress-bar");
  const progressText = document.getElementById("progress-text");
  const downloadedText = document.getElementById("downloaded-value");
  progressBar.style.width = "0%";
  progressText.textContent = "0%";

  try {
    const taskId = await window.__TAURI__.core.invoke("start_range_download", { url, fileName, destinationDir });
    setStatus("checking", ` (${taskId})`);
    await refreshTasks();
  } catch (error) {
    setStatus("failed", String(error));
  } finally {
    busy = false;
    startButton.disabled = false;
    startButton.textContent = t("start");
  }
});

function formatDuration(seconds) {\n  if (!Number.isFinite(seconds) || seconds < 0) return "—";\n  const total = Math.ceil(seconds);\n  const hours = Math.floor(total / 3600), minutes = Math.floor((total % 3600) / 60), secs = total % 60;\n  if (hours) return language === "ar" ? `${hours} س ${minutes} د` : `${hours}h ${minutes}m`;\n  if (minutes) return language === "ar" ? `${minutes} د ${secs} ث` : `${minutes}m ${secs}s`;\n  return language === "ar" ? `${secs} ث` : `${secs}s`;\n}\n\nfunction formatBytes(value) {
  if (!Number.isFinite(value) || value < 0) return "0 B";
  const units = ["B", "KB", "MB", "GB", "TB"];
  let amount = value, unit = 0;
  while (amount >= 1024 && unit < units.length - 1) { amount /= 1024; unit++; }
  return `${amount.toFixed(unit === 0 ? 0 : 1)} ${units[unit]}`;
}

function renderTasks(tasks) {
  const list = document.getElementById("task-list");
  list.replaceChildren();
  const labels = {
    queued: language === "ar" ? "في الانتظار" : "Queued",
    downloading: language === "ar" ? "جارٍ التنزيل" : "Downloading",
    paused: language === "ar" ? "متوقف مؤقتاً" : "Paused",
    cancelled: language === "ar" ? "ملغى" : "Cancelled",
    completed: language === "ar" ? "مكتمل" : "Completed",
    failed: language === "ar" ? "فشل" : "Failed"
  };
  for (const task of tasks) {
    const card = document.createElement("article");
    card.className = "task-card";
    const name = document.createElement("strong");
    name.textContent = task.fileName;
    const status = document.createElement("span");
    status.textContent = labels[task.status] || task.status;
    const detail = document.createElement("small");
    const percent = task.total > 0 ? ` · ${(task.downloaded / task.total * 100).toFixed(1)}%` : "";
    const destination = task.destinationDir
      ? `${language === "ar" ? "مجلد الحفظ" : "Destination"}: ${task.destinationDir}`
      : "";
    const result = task.path || task.error || task.url;
    detail.textContent = [destination, result].filter(Boolean).join(" · ") + percent;
    card.append(name, status, detail);

    const addTaskAction = (label, command) => {
      const action = document.createElement("button");
      action.type = "button";
      action.textContent = label;
      action.addEventListener("click", async () => {
        action.disabled = true;
        try {
          await window.__TAURI__.core.invoke(command, { taskId: task.id });
          await refreshTasks();
        } catch (error) {
          action.disabled = false;
          setStatus("failed", String(error));
        }
      });
      card.append(action);
    };

    if (task.status === "queued" || task.status === "downloading") {
      addTaskAction(language === "ar" ? "إيقاف مؤقت" : "Pause", "pause_download");
      addTaskAction(language === "ar" ? "إلغاء" : "Cancel", "cancel_download");
    } else if (task.status === "paused") {
      addTaskAction(language === "ar" ? "استئناف" : "Resume", "resume_download");
      addTaskAction(language === "ar" ? "إلغاء" : "Cancel", "cancel_download");
    }
    if (task.status === "completed" || task.status === "failed" || task.status === "cancelled") {
      const addDeleteAction = (deleteFile) => {
        const remove = document.createElement("button");
        remove.type = "button";
        remove.textContent = deleteFile
          ? (language === "ar" ? "حذف السجل والملف" : "Delete record and file")
          : (language === "ar" ? "حذف السجل فقط" : "Delete record only");
        remove.addEventListener("click", async () => {
          const message = deleteFile
            ? (language === "ar"
              ? "سيُحذف الملف المكتمل نهائياً مع سجل التنزيل. هل تريد المتابعة؟"
              : "The completed file and its download record will be permanently deleted. Continue?")
            : (language === "ar"
              ? "سيُحذف سجل التنزيل والملفات المؤقتة التابعة له، وسيبقى الملف المكتمل كما هو. هل تريد المتابعة؟"
              : "The download record and its temporary data will be removed. The completed file will be kept. Continue?");
          if (!window.confirm(message)) return;
          remove.disabled = true;
          try {
            await window.__TAURI__.core.invoke("delete_download", {
              taskId: task.id,
              deleteFile
            });
            await refreshTasks();
          } catch (error) {
            remove.disabled = false;
            setStatus("failed", String(error));
          }
        });
        card.append(remove);
      };
      addDeleteAction(false);
      if (task.status === "completed" && task.path) addDeleteAction(true);
    }
    list.append(card);
  }
}

async function refreshTasks() {
  try {
    const tasks = await window.__TAURI__.core.invoke("list_downloads");
    renderTasks(tasks);
  } catch { /* The backend may still be starting. */ }
}

window.__TAURI__.event.listen("download-task-updated", event => {
  const task = event.payload;
  if (!task || typeof task !== "object") return;
  refreshTasks();
  if (task.status === "completed") {
    setStatus("complete", task.path ? ` ${task.path}` : "");
  } else if (task.status === "failed") {
    setStatus("failed", task.error ? ` ${task.error}` : "");
  }
});

window.__TAURI__.event.listen("download-progress", event => {
  const data = event.payload;
  if (!data || typeof data !== "object") return;
  const now = Date.now();
  const sample = speedSamples.get(data.id) || {
    startedAt: now,
    initialBytes: data.downloaded,
    lastAt: now,
    lastBytes: data.downloaded,
    lastUiAt: 0,
    current: 0
  };
  const elapsed = (now - sample.lastAt) / 1000;
  if (elapsed >= 0.25) {
    sample.current = Math.max(0, data.downloaded - sample.lastBytes) / elapsed;
    sample.lastBytes = data.downloaded;
    sample.lastAt = now;
  }
  const totalElapsed = Math.max(0.001, (now - sample.startedAt) / 1000);
  const average = Math.max(0, data.downloaded - sample.initialBytes) / totalElapsed;
  speedSamples.set(data.id, sample);
  if (now - sample.lastUiAt < 200) return;
  sample.lastUiAt = now;
  const percent = data.total > 0 ? Math.min(100, data.downloaded / data.total * 100) : 0;
  document.getElementById("progress-bar").style.width = `${percent}%`;
  document.querySelector(".track").setAttribute("aria-valuenow", String(Math.round(percent)));
  document.getElementById("progress-text").textContent = data.total > 0 ? `${percent.toFixed(1)}%` : "—";
  document.getElementById("speed-value").textContent = `${formatBytes(sample.current)}/s`;
  document.getElementById("average-speed-value").textContent = `${formatBytes(average)}/s`;
  document.getElementById("eta-value").textContent = data.total > data.downloaded && sample.current > 0 ? formatDuration((data.total - data.downloaded) / sample.current) : "—";
  document.getElementById("downloaded-value").textContent = data.total > 0 ? `${formatBytes(data.downloaded)} / ${formatBytes(data.total)}` : formatBytes(data.downloaded);
});

let savedLanguage = "ar";
try { savedLanguage = localStorage.getItem("download-manager-language") || "ar"; } catch { /* Storage may be unavailable. */ }
applyLanguage(savedLanguage);
window.__TAURI__.core.invoke("default_download_dir").then(path => {
  if (!destinationDir) destinationDir = path;
  document.getElementById("destination-path").textContent = destinationDir;
  document.getElementById("video-destination-path").textContent = destinationDir;
}).catch(() => {});
refreshTasks();
checkClipboard();
setInterval(checkClipboard, 1200);
