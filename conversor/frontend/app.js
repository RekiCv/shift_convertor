"use strict";

const api = window.__TAURI__;
const invoke = api?.core?.invoke;
const mediaFiles = [];
const imageFiles = [];
const pdfFiles = [];
let currentJob = null;
let currentProgressName = null;
let currentMode = "video";

const byId = (id) => document.getElementById(id);
const setStatus = (message) => { byId("status").textContent = message; };
const showError = (error) => {
  const message = typeof error === "string" ? error : error?.message || String(error);
  setStatus(message);
};

function renderFiles(kind) {
  const files = kind === "pdf" ? pdfFiles : kind === "images" ? imageFiles : mediaFiles;
  const targets = kind === "pdf"
    ? [byId("pdf-files")]
    : kind === "images"
      ? [byId("image-files")]
      : [byId("media-files"), byId("media-files-audio")];
  for (const target of targets) {
    if (!target) continue;
    target.replaceChildren();
    files.forEach((path, index) => {
      const chip = document.createElement("div");
      chip.className = "file-chip";
      const name = document.createElement("span");
      name.textContent = path.split(/[\\/]/).pop() || path;
      name.title = path;
      if (kind === "pdf" && files.length > 1) {
        const up = document.createElement("button");
        up.type = "button";
        up.textContent = "↑";
        up.title = "Mover arriba";
        up.disabled = index === 0;
        up.addEventListener("click", () => movePdf(index, -1));
        chip.append(up);
        const down = document.createElement("button");
        down.type = "button";
        down.textContent = "↓";
        down.title = "Mover abajo";
        down.disabled = index === files.length - 1;
        down.addEventListener("click", () => movePdf(index, 1));
        chip.append(down);
      }
      const remove = document.createElement("button");
      remove.type = "button";
      remove.textContent = "×";
      remove.title = "Quitar archivo";
      remove.addEventListener("click", () => {
        files.splice(index, 1);
        renderFiles(kind);
      });
      chip.append(name, remove);
      target.append(chip);
    });
  }
}

function movePdf(index, offset) {
  const next = index + offset;
  if (next < 0 || next >= pdfFiles.length) return;
  [pdfFiles[index], pdfFiles[next]] = [pdfFiles[next], pdfFiles[index]];
  renderFiles("pdf");
}

function addFiles(kind, paths) {
  const list = kind === "pdf" ? pdfFiles : kind === "images" ? imageFiles : mediaFiles;
  for (const path of paths) {
    if (path && !list.includes(path)) list.push(path);
  }
  renderFiles(kind);
  if (paths.length) setStatus(`${paths.length} archivo(s) listos.`);
}

async function chooseFiles(kind) {
  if (!invoke) return showError("La aplicación debe abrirse desde LocalShift.");
  try {
    const files = await invoke("pick_files");
    addFiles(kind, files || []);
  } catch (error) { showError(error); }
}

async function chooseFolder(inputIds) {
  if (!invoke) return showError("La aplicación debe abrirse desde LocalShift.");
  try {
    const folder = await invoke("pick_output_folder");
    if (folder) inputIds.forEach((id) => { if (byId(id)) byId(id).value = folder; });
  } catch (error) { showError(error); }
}

function updatePdfControls() {
  const action = byId("pdf-action").value;
  byId("pdf-range-wrap").classList.toggle("visible", action === "split");
  byId("pdf-password-wrap").classList.toggle("visible", action === "decrypt");
  byId("pdf-new-password-wrap").classList.toggle("visible", action === "encrypt");
  byId("pdf-confirm-wrap").classList.toggle("visible", action === "encrypt");
  byId("pdf-hint").textContent = action === "compress"
    ? "Ghostscript realiza recompresión local y puede reducir la resolución de imágenes."
    : "Cifrado AES-256 y manipulación local mediante qpdf.";
}

async function runMedia(kind) {
  const files = mediaFiles.slice();
  if (!files.length) return showError("Añade al menos un archivo.");
  const audio = kind === "audio";
  const format = byId(audio ? "audio-format" : "video-format").value;
  const jobId = `media-${Date.now()}`;
  const request = {
    jobId, files, kind: audio ? "audio" : "video", format,
    outputDir: byId(audio ? "output-dir-audio" : "output-dir").value.trim() || null,
    remux: !audio && byId("video-remux").checked,
    extractAudio: !audio && byId("video-extract").checked,
    resolution: !audio ? (byId("video-resolution").value || null) : null,
    preset: !audio ? byId("video-preset").value : null,
    crf: !audio ? Number(byId("video-crf").value) : null,
    bitrate: audio ? byId("audio-bitrate").value : null,
    lossless: audio && byId("audio-lossless").checked,
    normalize: audio && byId("audio-normalize").checked,
    trimStart: audio && byId("trim-start").value ? Number(byId("trim-start").value) : null,
    trimEnd: audio && byId("trim-end").value ? Number(byId("trim-end").value) : null
  };
  await runJob(jobId, audio ? "audio" : "media", () => invoke("convert_media", { request }));
}

async function runPdf() {
  if (!pdfFiles.length) return showError("Añade al menos un PDF.");
  const action = byId("pdf-action").value;
  const jobId = `pdf-${Date.now()}`;
  const request = {
    jobId, files: pdfFiles.slice(), action,
    outputDir: byId("output-dir-pdf").value.trim() || null,
    password: action === "encrypt" ? byId("pdf-new-password").value : (action === "decrypt" ? byId("pdf-password").value : null),
    confirmPassword: action === "encrypt" ? byId("pdf-confirm").value : null,
    pageRange: action === "split" ? (byId("pdf-range").value.trim().toLowerCase() === "todo" ? "all" : byId("pdf-range").value.trim()) : null
  };
  await runJob(jobId, "pdf", () => invoke("process_pdf", { request }));
}

async function runImages() {
  if (!imageFiles.length) return showError("Añade al menos una imagen.");
  const jobId = `images-${Date.now()}`;
  const request = {
    jobId,
    files: imageFiles.slice(),
    outputDir: byId("image-output-dir").value.trim() || null,
    format: byId("image-format").value,
    quality: Number(byId("image-quality").value),
    width: byId("image-width").value ? Number(byId("image-width").value) : null,
    height: byId("image-height").value ? Number(byId("image-height").value) : null
  };
  await runJob(jobId, "images", () => invoke("convert_images", { request }));
}

async function runJob(jobId, progressName, operation) {
  if (!invoke) return showError("La aplicación debe abrirse desde LocalShift.");
  if (currentJob) return showError("Ya hay una tarea en curso.");
  currentJob = jobId;
  currentProgressName = progressName;
  const button = document.querySelector(`[data-run="${progressName}"]`);
  const progress = byId(`progress-${progressName}`);
  if (button) button.disabled = true;
  progress.classList.add("visible");
  progress.querySelector(".progress-track span").style.width = "0%";
  progress.querySelector("p").textContent = "Iniciando…";
  try {
    const outputs = await operation();
    progress.querySelector(".progress-track span").style.width = "100%";
    progress.querySelector("p").textContent = "Terminado.";
    setStatus(`Listo: ${outputs.length} archivo(s) generado(s).`);
    const folder = outputFolderFor(progressName) || (outputs[0] ? outputs[0].replace(/[\\/][^\\/]+$/, "") : "");
    if (folder && confirm("Proceso terminado. ¿Quieres abrir la carpeta de destino?")) {
      await invoke("open_output_folder", { path: folder });
    }
  } catch (error) {
    showError(error);
    progress.querySelector("p").textContent = "La operación no pudo completarse.";
  } finally {
    currentJob = null;
    currentProgressName = null;
    if (button) button.disabled = false;
  }
}

function outputFolderFor(name) {
  const id = name === "pdf"
    ? "output-dir-pdf"
    : name === "audio"
      ? "output-dir-audio"
      : name === "images"
        ? "image-output-dir"
        : "output-dir";
  return byId(id).value.trim();
}

async function convertText() {
  if (!invoke) return showError("La aplicación debe abrirse desde LocalShift.");
  try {
    const result = await invoke("convert_text", { request: {
      input: byId("text-input").value,
      from: byId("text-from").value,
      to: byId("text-to").value,
      minify: byId("text-minify").checked
    } });
    byId("text-output").value = result;
    setStatus("Conversión de texto completada.");
  } catch (error) { showError(error); }
}

document.querySelectorAll(".tab").forEach((tab) => tab.addEventListener("click", () => {
  document.querySelectorAll(".tab").forEach((item) => item.classList.toggle("active", item === tab));
  document.querySelectorAll(".panel").forEach((item) => item.classList.toggle("active", item.id === `panel-${tab.dataset.tab}`));
  currentMode = tab.dataset.tab;
}));
document.querySelectorAll("[data-pick]").forEach((button) => button.addEventListener("click", () => chooseFiles(button.dataset.pick)));
document.querySelectorAll("[data-pick-folder]").forEach((button) => button.addEventListener("click", () => chooseFolder(["output-dir", "output-dir-audio", "image-output-dir", "output-dir-pdf"])));
document.querySelectorAll("[data-run]").forEach((button) => button.addEventListener("click", () => {
  if (button.dataset.run === "pdf") runPdf();
  else if (button.dataset.run === "images") runImages().catch(showError);
  else runMedia(button.dataset.run).catch(showError);
}));
document.querySelectorAll("[data-file-drop]").forEach((zone) => {
  zone.addEventListener("dragover", (event) => { event.preventDefault(); zone.classList.add("drag-over"); });
  zone.addEventListener("dragleave", () => zone.classList.remove("drag-over"));
  zone.addEventListener("drop", (event) => {
    event.preventDefault();
    zone.classList.remove("drag-over");
    const paths = Array.from(event.dataTransfer?.files || []).map((file) => file.path).filter(Boolean);
    if (paths.length) addFiles(zone.dataset.fileDrop, paths);
    else setStatus("Suelta archivos en la ventana de LocalShift para importarlos.");
  });
});
byId("pdf-action").addEventListener("change", updatePdfControls);
byId("video-crf").addEventListener("input", (event) => { byId("crf-label").textContent = event.target.value; });
byId("image-quality").addEventListener("input", (event) => { byId("image-quality-label").textContent = event.target.value; });
byId("audio-lossless").addEventListener("change", (event) => {
  byId("audio-bitrate").disabled = event.target.checked;
  if (event.target.checked && !["flac", "wav"].includes(byId("audio-format").value)) byId("audio-format").value = "flac";
});
byId("audio-format").addEventListener("change", () => {
  if (byId("audio-lossless").checked && !["flac", "wav"].includes(byId("audio-format").value)) byId("audio-format").value = "flac";
});
byId("convert-text").addEventListener("click", convertText);
byId("copy-result").addEventListener("click", async () => {
  try {
    await navigator.clipboard.writeText(byId("text-output").value);
    setStatus("Resultado copiado.");
  } catch (_) { showError("No se pudo copiar el resultado."); }
});

if (api?.event?.listen) {
  api.event.listen("task-progress", (event) => {
    const update = event.payload;
    if (!update || update.jobId !== currentJob) return;
    const name = currentProgressName;
    const progress = byId(`progress-${name}`);
    progress.querySelector(".progress-track span").style.width = `${update.percent}%`;
    progress.querySelector("p").textContent = update.message;
  }).catch(showError);
}
if (api?.webview?.getCurrentWebview) {
  api.webview.getCurrentWebview().onDragDropEvent((event) => {
    if (event.payload.type !== "drop") return;
    const paths = event.payload.paths || [];
    const target = currentMode === "pdf" ? "pdf" : currentMode === "images" ? "images" : "media";
    const filtered = target === "pdf"
      ? paths.filter((path) => path.toLowerCase().endsWith(".pdf"))
      : target === "images"
        ? paths.filter((path) => /\.(png|jpe?g|webp|bmp|tiff?|gif)$/i.test(path))
        : paths;
    addFiles(target, filtered);
  }).catch(showError);
}
updatePdfControls();
