// Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
// SPDX-License-Identifier: Apache-2.0

// TMO create page: Markdown in, fixed pages out. Typesetting, font
// subsetting, PDF export and encryption all run in WebAssembly
// (crates/tmo-wasm, feature `create`). Nothing leaves the browser; the
// draft is kept in this browser's local storage.

import init, { TmoBuilder, TmoDocument, encryptTmo, importWord } from "./pkg-create/tmo_wasm.js";

const $ = (id) => document.getElementById(id);
const nf = new Intl.NumberFormat("ar-EG");
const n = (v) => nf.format(v);
const DRAFT = "tmo-create-draft";

const STARTER = `# عنوان المستند

اكتب هنا بالعربي أو English، والصفحات اللي جنبك بتتحدّث وأنت بتكتب.

## إزاي أنسّق النص؟

- سطر يبدأ بـ \`#\` بيبقى عنوان، و\`##\` عنوان أصغر.
- سطر يبدأ بـ \`-\` بيبقى قائمة، و\`1.\` قائمة مرقمة.
- أو استخدم الأزرار اللي فوق.

| البند | القيمة |
|---|---|
| مثال | 100 |

> لما تخلص، دوس «تنزيل الملف». الملف فيه الخط والصفحات والنص الحقيقي، ويتفتح بنفس الشكل في أي مكان.
`;

const state = {
  builder: null,
  defaultFont: null,
  userFont: null,
  bytes: null, // the latest built file
  pages: 0,
  timer: 0,
};

// ---------------------------------------------------------------- start

async function start() {
  restoreDraft();
  try {
    await init();
    state.defaultFont = await fetchFont();
    state.builder = new TmoBuilder(state.defaultFont, undefined);
  } catch (e) {
    setStatus(`تعذّر تحميل محرك الصفحات: ${e.message || e}`, true);
    return;
  }
  rebuild();
}

async function fetchFont() {
  for (const url of ["NotoNaskhArabic-Regular.ttf", "../fonts/NotoNaskhArabic-Regular.ttf"]) {
    const res = await fetch(url).catch(() => null);
    if (res && res.ok) return new Uint8Array(await res.arrayBuffer());
  }
  throw new Error("الخط الافتراضي غير موجود");
}

// ---------------------------------------------------------------- build

function schedule() {
  clearTimeout(state.timer);
  state.timer = setTimeout(rebuild, 300);
  saveDraft();
}

function rebuild() {
  if (!state.builder) return;
  let bytes;
  try {
    bytes = state.builder.build($("src").value, $("paper").value, $("dir").value, $("title").value, $("author").value);
  } catch (e) {
    setStatus(`في مشكلة في النص: ${e.message || e}`, true);
    return;
  }
  const doc = new TmoDocument(bytes);
  try {
    drawPages(doc);
    state.bytes = bytes;
    state.pages = doc.pageCount();
    const pages = state.pages === 1 ? "صفحة واحدة" : state.pages === 2 ? "صفحتان" : `${n(state.pages)} صفحات`;
    setStatus([pages, sizeText(bytes.length), "الخط مدمج جوه الملف"]);
  } finally {
    doc.free();
  }
}

function drawPages(doc) {
  const box = $("sheets");
  const count = doc.pageCount();
  while (box.children.length > count) box.lastChild.remove();
  for (let i = 0; i < count; i++) {
    let sheet = box.children[i];
    if (!sheet) {
      sheet = document.createElement("div");
      sheet.className = "sheet";
      sheet.setAttribute("aria-label", `صفحة ${n(i + 1)}`);
      box.append(sheet);
    }
    // The SVG comes from our own renderer: paths, rects and validated colours.
    sheet.innerHTML = doc.pageSvg(i);
    const svg = sheet.firstElementChild;
    svg.removeAttribute("width");
    svg.removeAttribute("height");
    svg.setAttribute("aria-hidden", "true");
  }
}

// `parts` is a message, or a list of facts shown with separators.
function setStatus(parts, bad = false) {
  const el = $("status");
  el.textContent = "";
  for (const part of [].concat(parts)) {
    const span = document.createElement("span");
    span.textContent = part;
    el.append(span);
  }
  el.classList.toggle("bad", bad);
}

function sizeText(bytes) {
  if (bytes < 1024) return `${n(bytes)} بايت`;
  if (bytes < 1024 * 1024) return `${n(Math.round(bytes / 102.4) / 10)} ك.ب`;
  return `${n(Math.round(bytes / 104857.6) / 10)} م.ب`;
}

// ---------------------------------------------------------------- draft

function saveDraft() {
  try {
    localStorage.setItem(DRAFT, JSON.stringify({
      src: $("src").value,
      title: $("title").value,
      author: $("author").value,
      paper: $("paper").value,
      dir: $("dir").value,
    }));
  } catch {
    // Private mode or full storage: the draft just is not kept.
  }
}

function restoreDraft() {
  let d = null;
  try {
    d = JSON.parse(localStorage.getItem(DRAFT));
  } catch {
    d = null;
  }
  $("src").value = d && typeof d.src === "string" ? d.src : STARTER;
  if (d) {
    $("title").value = d.title || "";
    $("author").value = d.author || "";
    if (["a4", "letter"].includes(d.paper)) $("paper").value = d.paper;
    if (["auto", "rtl", "ltr"].includes(d.dir)) $("dir").value = d.dir;
  }
}

// ------------------------------------------------------------ downloads

function baseName() {
  const fromTitle = ($("title").value || firstHeading() || "مستند").replace(/[\\/:*?"<>|\u0000-\u001f]/g, "").trim();
  return fromTitle.slice(0, 60) || "مستند";
}

function firstHeading() {
  const m = $("src").value.match(/^#{1,6}\s+(.+)$/m);
  return m ? m[1] : "";
}

function download(data, name, type) {
  const url = URL.createObjectURL(new Blob([data], { type }));
  const a = document.createElement("a");
  a.href = url;
  a.download = name;
  document.body.append(a);
  a.click();
  a.remove();
  setTimeout(() => URL.revokeObjectURL(url), 10000);
}

function needBytes() {
  if (state.bytes) return true;
  toast("لسه مفيش صفحات: اكتب حاجة الأول");
  return false;
}

$("saveBtn").addEventListener("click", () => {
  if (!needBytes()) return;
  download(state.bytes, `${baseName()}.tmo`, "application/octet-stream");
  toast("نُزّل الملف");
});

$("pdfBtn").addEventListener("click", () => {
  if (!needBytes()) return;
  const doc = new TmoDocument(state.bytes);
  try {
    download(doc.toPdf(`${baseName()}.tmo`), `${baseName()}.pdf`, "application/pdf");
    toast("نُزّل ملف PDF، وملف ‎.tmo‎ مرفق جواه");
  } catch (e) {
    toast(`تعذّر إنشاء PDF: ${e.message || e}`);
  } finally {
    doc.free();
  }
});

// Hands the file to the viewer through this tab's session storage.
$("viewBtn").addEventListener("click", () => {
  if (!needBytes()) return;
  let bin = "";
  for (let i = 0; i < state.bytes.length; i += 0x8000) {
    bin += String.fromCharCode.apply(null, state.bytes.subarray(i, i + 0x8000));
  }
  try {
    sessionStorage.setItem("tmo-handoff", JSON.stringify({ name: `${baseName()}.tmo`, data: btoa(bin) }));
  } catch {
    toast("الملف أكبر من إنه يتنقل للعارض؛ نزّله وافتحه");
    return;
  }
  location.href = "view.html?from=create";
});

// ----------------------------------------------------------------- lock

const dlg = $("lockDlg");
$("lockBtn").addEventListener("click", () => {
  if (!needBytes()) return;
  $("pw1").value = "";
  $("pw2").value = "";
  $("lockStatus").textContent = "";
  dlg.showModal();
  $("pw1").focus();
});
$("lockCancel").addEventListener("click", () => dlg.close());
$("lockForm").addEventListener("submit", async (e) => {
  e.preventDefault();
  const status = $("lockStatus");
  status.classList.remove("bad");
  if ($("pw1").value !== $("pw2").value) {
    status.textContent = "كلمتين السر مش زي بعض.";
    status.classList.add("bad");
    return;
  }
  $("lockGo").disabled = true;
  status.textContent = "جارٍ التشفير…";
  // Let the status paint: deriving the key takes about a second.
  await new Promise((r) => setTimeout(r, 30));
  try {
    const locked = encryptTmo(state.bytes, $("pw1").value);
    download(locked, `${baseName()} (مقفول).tmo`, "application/octet-stream");
    dlg.close();
    toast("نُزّلت النسخة المقفولة");
  } catch (err) {
    status.textContent = `تعذّر التشفير: ${err.message || err}`;
    status.classList.add("bad");
  } finally {
    $("lockGo").disabled = false;
    $("pw1").value = "";
    $("pw2").value = "";
  }
});

// ----------------------------------------------------------------- font

$("fontBtn").addEventListener("click", () => $("fontFile").click());
$("fontFile").addEventListener("change", async (e) => {
  const file = e.target.files[0];
  e.target.value = "";
  if (!file) return;
  const data = new Uint8Array(await file.arrayBuffer());
  try {
    const b = new TmoBuilder(state.defaultFont, data);
    state.builder.free();
    state.builder = b;
    state.userFont = data;
    $("fontName").textContent = file.name.replace(/\.(ttf|otf)$/i, "");
    $("fontReset").hidden = false;
    toast("الخط ده هيتدمج في الملف؛ اتأكد إن رخصته بتسمح بكده");
    rebuild();
  } catch (err) {
    toast(`الملف ده مش خط مدعوم: ${err.message || err}`);
  }
});
$("fontReset").addEventListener("click", () => {
  const b = new TmoBuilder(state.defaultFont, undefined);
  state.builder.free();
  state.builder = b;
  state.userFont = null;
  $("fontName").textContent = "Noto Naskh";
  $("fontReset").hidden = true;
  rebuild();
});

// ----------------------------------------------------------------- Word

const WORD_ERRORS = {
  legacy: "ده ملف ‎.doc‎ قديم أو ملف Word عليه كلمة سر. افتحه في Word واحفظه بصيغة ‎.docx‎ من غير كلمة سر، وبعدين جرّب تاني.",
  notzip: "الملف ده مش ملف Word بصيغة ‎.docx‎.",
  invalid: "ملف Word ده ناقص أو تالف، ومقدرناش نقراه.",
};

async function loadWord(file) {
  if (!state.builder) {
    toast("استنى لحد ما المحرك يحمّل، وبعدين جرّب تاني");
    return;
  }
  const data = new Uint8Array(await file.arrayBuffer());
  let doc;
  try {
    doc = JSON.parse(importWord(data));
  } catch (e) {
    toast(WORD_ERRORS[e.message] || `تعذّر فتح ملف Word: ${e.message || e}`, 6000);
    return;
  }
  const current = $("src").value.trim();
  if (current && current !== STARTER.trim()
      && !confirm("النص اللي في المحرر هيتبدّل بمحتوى ملف Word. نكمّل؟")) return;
  $("src").value = doc.markdown;
  // The title field stays empty when the first heading already says it.
  $("title").value = doc.title && doc.title !== firstHeading() ? doc.title : "";
  if (doc.author) $("author").value = doc.author;
  $("dir").value = doc.dir;
  $("src").scrollTop = 0;
  saveDraft();
  rebuild();
  toast(doc.images
    ? `اتنقل محتوى «${file.name}». الصور (${n(doc.images)}) لسه مش بتتنقل، فمكانها هيظهر وصفها.`
    : `اتنقل محتوى «${file.name}». راجعه وعدّل اللي تحبه، وبعدين نزّل الملف.`, 5000);
}

$("wordBtn").addEventListener("click", () => $("wordFile").click());
$("wordFile").addEventListener("change", (e) => {
  const file = e.target.files[0];
  e.target.value = "";
  if (file) loadWord(file);
});

// Dropping a Word or Markdown file on the editor opens it.
const writeArea = document.querySelector(".write");
writeArea.addEventListener("dragover", (e) => {
  if (![...e.dataTransfer.types].includes("Files")) return;
  e.preventDefault();
  writeArea.classList.add("dropping");
});
writeArea.addEventListener("dragleave", (e) => {
  if (!writeArea.contains(e.relatedTarget)) writeArea.classList.remove("dropping");
});
writeArea.addEventListener("drop", async (e) => {
  const file = e.dataTransfer.files[0];
  writeArea.classList.remove("dropping");
  if (!file) return;
  e.preventDefault();
  if (/\.docx$/i.test(file.name)) {
    loadWord(file);
  } else if (/\.(md|markdown|txt)$/i.test(file.name)) {
    const text = await file.text();
    const current = $("src").value.trim();
    if (current && current !== STARTER.trim()
        && !confirm("النص اللي في المحرر هيتبدّل بمحتوى الملف. نكمّل؟")) return;
    $("src").value = text;
    saveDraft();
    rebuild();
  } else {
    toast("اسحب ملف Word ‎(.docx)‎ أو ملف Markdown ‎(.md)‎");
  }
});

// ----------------------------------------------------------- formatting

const src = $("src");

function replaceSelection(text, selectFrom, selectTo) {
  const start = src.selectionStart;
  src.focus();
  src.setRangeText(text, src.selectionStart, src.selectionEnd, "end");
  if (selectFrom !== undefined) src.setSelectionRange(start + selectFrom, start + selectTo);
  schedule();
}

function wrap(before, after, placeholder) {
  const sel = src.value.slice(src.selectionStart, src.selectionEnd) || placeholder;
  replaceSelection(before + sel + after, before.length, before.length + sel.length);
}

function prefixLines(prefix) {
  const v = src.value;
  const from = v.lastIndexOf("\n", src.selectionStart - 1) + 1;
  let to = v.indexOf("\n", src.selectionEnd);
  if (to === -1) to = v.length;
  src.setSelectionRange(from, to);
  const lines = v.slice(from, to).split("\n");
  const out = lines.map((l, i) => (typeof prefix === "function" ? prefix(i) : prefix) + l.replace(/^(#{1,6}\s|[-*]\s|\d+\.\s|>\s)/, ""));
  replaceSelection(out.join("\n"));
}

function block(text) {
  const before = src.value.slice(0, src.selectionStart);
  const pad = before === "" || before.endsWith("\n\n") ? "" : before.endsWith("\n") ? "\n" : "\n\n";
  replaceSelection(`${pad}${text}\n`);
}

const FORMATS = {
  h1: () => prefixLines("# "),
  h2: () => prefixLines("## "),
  bold: () => wrap("**", "**", "نص عريض"),
  ul: () => prefixLines("- "),
  ol: () => prefixLines((i) => `${i + 1}. `),
  quote: () => prefixLines("> "),
  code: () => block("```\nكود هنا\n```"),
  table: () => block("| العمود الأول | العمود الثاني |\n|---|---|\n| خانة | خانة |"),
  link: () => wrap("[", "](https://)", "نص الرابط"),
};
document.querySelectorAll("[data-fmt]").forEach((b) =>
  b.addEventListener("click", () => FORMATS[b.dataset.fmt]()));

// ---------------------------------------------------------------- input

for (const id of ["src", "title", "author"]) $(id).addEventListener("input", schedule);
for (const id of ["paper", "dir"]) $(id).addEventListener("change", () => {
  saveDraft();
  rebuild();
});

window.addEventListener("keydown", (e) => {
  const mod = e.ctrlKey || e.metaKey;
  if (mod && e.key === "s") {
    e.preventDefault();
    $("saveBtn").click();
  } else if (mod && e.key === "b" && document.activeElement === src) {
    e.preventDefault();
    FORMATS.bold();
  }
});

function setMode(mode) {
  $("studio").dataset.mode = mode;
  $("modeWrite").setAttribute("aria-selected", String(mode === "write"));
  $("modePreview").setAttribute("aria-selected", String(mode === "preview"));
}
$("modeWrite").addEventListener("click", () => setMode("write"));
$("modePreview").addEventListener("click", () => setMode("preview"));

function toast(text, ms = 2600) {
  const t = $("toast");
  t.textContent = text;
  t.hidden = false;
  clearTimeout(toast.timer);
  toast.timer = setTimeout(() => (t.hidden = true), ms);
}

// Exposed for automated tests.
window.tmoCreate = { state, rebuild, loadWord };

start();
