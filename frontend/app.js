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
    fileTab: "تنزيل ملف", videoTab: "تحليل فيديو",
    fileHint: "أدخل رابط الملف واسم الحفظ. سيستخدم المحرك الاتصالات المتوازية عندما يدعمها الخادم.",
    urlLabel: "رابط التحميل", filenameLabel: "اسم الملف", start: "ابدأ التحميل",
    videoHint: "ميزة تحليل الفيديو قيد التطوير. عند اكتمالها ستعرض الجودات والصيغ ومسارات الصوت والدبلجة والترجمات المتاحة، لتختار ما تريد تنزيله.",
    videoUrlLabel: "رابط الفيديو", analyze: "تحليل الرابط — قيد التطوير",
    ready: "جاهز. تُحفظ الملفات في مجلد التنزيلات في Windows.",
    videoUnavailable: "تحليل الفيديو غير متاح في هذه النسخة بعد.",
    fileReady: "جاهز. أدخل رابط الملف لبدء التنزيل.",
    missing: "أدخل رابط التحميل واسم الملف.", invalid: "الرابط غير صالح.",
    protocol: "يسمح فقط بروابط HTTP وHTTPS.",
    checking: "جارٍ فحص دعم الاتصالات المتوازية وبدء التنزيل…",
    downloading: "جارٍ التحميل…", complete: "اكتمل التنزيل: ",
    failed: "فشل التنزيل: ", foot: "يدعم التنزيل المتوازي عندما يسمح الخادم بذلك. الإيقاف والاستئناف واستعادة المهام وتحليل الفيديو ستضاف في المراحل التالية.",
    switch: "English", langName: "ar"
  },
  en: {
    subtitle: "A lightweight, fast download manager for Windows",
    fileTab: "File download", videoTab: "Video analysis",
    fileHint: "Enter a file URL and a name. Parallel connections are used when supported by the server.",
    urlLabel: "Download URL", filenameLabel: "File name", start: "Start download",
    videoHint: "Video analysis is under development. When ready, it will show available qualities, formats, audio and dubbed tracks, and subtitles so you can choose what to download.",
    videoUrlLabel: "Video URL", analyze: "Analyze link — coming soon",
    ready: "Ready. Files are saved in your Windows Downloads folder.",
    videoUnavailable: "Video analysis is not available in this version yet.",
    fileReady: "Ready. Enter a file URL to start downloading.",
    missing: "Enter both a download URL and a file name.", invalid: "The URL is invalid.",
    protocol: "Only HTTP and HTTPS URLs are allowed.",
    checking: "Checking parallel range support and starting download…",
    downloading: "Downloading…", complete: "Download complete: ",
    failed: "Download failed: ", foot: "Parallel downloads are used when supported by the server. Pause, resume, task recovery and video analysis are planned for upcoming stages.",
    switch: "العربية", langName: "en"
  }
};

let language = "ar";
let currentMode = "file";
let busy = false;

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
  fileTab.textContent = t("fileTab");
  videoTab.textContent = t("videoTab");
  fileTab.parentElement.setAttribute("aria-label", en ? "Download mode" : "نوع التنزيل");
  document.getElementById("file-hint").textContent = t("fileHint");
  document.getElementById("url-label").textContent = t("urlLabel");
  document.getElementById("filename-label").textContent = t("filenameLabel");
  document.getElementById("video-hint").textContent = t("videoHint");
  document.getElementById("video-url-label").textContent = t("videoUrlLabel");
  document.getElementById("analyze").textContent = t("analyze");
  document.getElementById("footnote").textContent = t("foot");
  languageToggle.textContent = t("switch");
  languageToggle.setAttribute("aria-label", en ? "Switch to Arabic" : "التبديل إلى الإنجليزية");
  startButton.textContent = busy ? t("downloading") : t("start");
  setStatus(currentMode === "video" ? "videoUnavailable" : "ready");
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
  setStatus(video ? "videoUnavailable" : "fileReady");
}

languageToggle.addEventListener("click", () => applyLanguage(language === "ar" ? "en" : "ar"));
fileTab.addEventListener("click", () => selectMode("file"));
videoTab.addEventListener("click", () => selectMode("video"));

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
  try {
    const savedPath = await window.__TAURI__.core.invoke("start_range_download", { url, fileName });
    setStatus("complete", savedPath);
  } catch (error) {
    setStatus("failed", String(error));
  } finally {
    busy = false;
    startButton.disabled = false;
    startButton.textContent = t("start");
  }
});

let savedLanguage = "ar";
try { savedLanguage = localStorage.getItem("download-manager-language") || "ar"; } catch { /* Storage may be unavailable. */ }
applyLanguage(savedLanguage);
