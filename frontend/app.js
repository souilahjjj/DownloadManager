const urlInput = document.getElementById("url");
const nameInput = document.getElementById("filename");
const startButton = document.getElementById("start");
const statusLine = document.getElementById("status");

startButton.addEventListener("click", async () => {
  const url = urlInput.value.trim();
  const fileName = nameInput.value.trim();
  if (!url || !fileName) {
    statusLine.textContent = "Enter both a download URL and a file name.";
    return;
  }

  startButton.disabled = true;
  startButton.textContent = "Downloading…";
  statusLine.textContent = "Checking server range support and downloading segments…";
  try {
    const savedPath = await window.__TAURI__.core.invoke("start_range_download", {
      url,
      fileName
    });
    statusLine.textContent = `Download complete: ${savedPath}`;
  } catch (error) {
    statusLine.textContent = `Download failed: ${String(error)}`;
  } finally {
    startButton.disabled = false;
    startButton.textContent = "Start download";
  }
});
