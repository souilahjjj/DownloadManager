const urlInput = document.getElementById("url");
const nameInput = document.getElementById("filename");
const startButton = document.getElementById("start");
const statusLine = document.getElementById("status");
const fileTab = document.getElementById("file-tab");
const videoTab = document.getElementById("video-tab");
const filePanel = document.getElementById("file-panel");
const videoPanel = document.getElementById("video-panel");

function selectMode(mode) {
  const video = mode === "video";
  filePanel.hidden = video;
  videoPanel.hidden = !video;
  fileTab.classList.toggle("active", !video);
  videoTab.classList.toggle("active", video);
  fileTab.setAttribute("aria-selected", String(!video));
  videoTab.setAttribute("aria-selected", String(video));
  statusLine.textContent = video
    ? "تحليل الفيديو غير متاح في هذه النسخة بعد."
    : "جاهز. أدخل رابط الملف لبدء التنزيل.";
}

fileTab.addEventListener("click", () => selectMode("file"));
videoTab.addEventListener("click", () => selectMode("video"));

startButton.addEventListener("click", async () => {
  const url = urlInput.value.trim();
  const fileName = nameInput.value.trim();
  if (!url || !fileName) {
    statusLine.textContent = "أدخل رابط التحميل واسم الملف.";
    return;
  }

  let parsed;
  try { parsed = new URL(url); } catch {
    statusLine.textContent = "الرابط غير صالح.";
    return;
  }
  if (parsed.protocol !== "https:" && parsed.protocol !== "http:") {
    statusLine.textContent = "يسمح فقط بروابط HTTP وHTTPS.";
    return;
  }

  startButton.disabled = true;
  startButton.textContent = "جارٍ التحميل…";
  statusLine.textContent = "جارٍ فحص دعم الاتصالات المتوازية وبدء التنزيل…";
  try {
    const savedPath = await window.__TAURI__.core.invoke("start_range_download", {
      url,
      fileName
    });
    statusLine.textContent = `اكتمل التنزيل: ${savedPath}`;
  } catch (error) {
    statusLine.textContent = `فشل التنزيل: ${String(error)}`;
  } finally {
    startButton.disabled = false;
    startButton.textContent = "ابدأ التحميل";
  }
});
