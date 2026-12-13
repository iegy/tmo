// Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
// SPDX-License-Identifier: Apache-2.0

// TMO create page: Markdown in, fixed pages out. Typesetting, font
// subsetting, PDF export and encryption all run in WebAssembly
// (crates/tmo-wasm, feature `create`). Nothing leaves the browser; the
// draft is kept in this browser's local storage.

import init, { TmoBuilder, TmoDocument, encryptTmo } from "./pkg-create/tmo_wasm.js";
import { preparePrint, cleanupPrint } from "./print.js";
import { takeHandOff } from "./handoff.js";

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
  // Images the text can show: name → { data: Uint8Array, width }.
  images: new Map(),
};

// ---------------------------------------------------------------- start

async function start() {
  restoreDraft();
  try {
    await init();
    state.defaultFont = await fetchFont();
    state.builder = new TmoBuilder(state.defaultFont, undefined);
    await restoreImages();
  } catch (e) {
    setStatus(`تعذّر تحميل محرك الصفحات: ${e.message || e}`, true);
    return;
  }
  rebuild();
  // "Edit" in the viewer left a file here to open.
  const params = new URLSearchParams(location.search);
  if (params.has("edit")) {
    history.replaceState(null, "", location.pathname);
    const file = await takeHandOff().catch(() => null);
    if (file) loadImport(file, "tmo");
  }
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
    // The SVG comes from our own renderer: paths, rects, validated colours,
    // and images as data: URIs with escaped alt text.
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
    if ([...$("paper").options].some((o) => o.value === d.paper)) $("paper").value = d.paper;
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

// Printing: the pages as they are in the preview, each at its paper size,
// with nothing added by the browser (see print.js).
function preparePrintCopy() {
  if (!state.bytes) return false;
  const doc = new TmoDocument(state.bytes);
  try {
    return preparePrint(doc) > 0;
  } finally {
    doc.free();
  }
}
$("printBtn").addEventListener("click", () => {
  if (!needBytes() || !preparePrintCopy()) return;
  window.print();
});
window.addEventListener("beforeprint", () => {
  if (!document.getElementById("tmo-print")) preparePrintCopy();
});
window.addEventListener("afterprint", cleanupPrint);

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
    feedImages();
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
  feedImages();
  state.userFont = null;
  $("fontName").textContent = "Noto Naskh";
  $("fontReset").hidden = true;
  rebuild();
});

// ----------------------------------------------- Word, PDF, HTML and .tmo

const IMPORT_ERRORS = {
  word: {
    legacy: "ده ملف ‎.doc‎ قديم أو ملف Word عليه كلمة سر. افتحه في Word واحفظه بصيغة ‎.docx‎ من غير كلمة سر، وبعدين جرّب تاني.",
    notzip: "الملف ده مش ملف Word بصيغة ‎.docx‎.",
    invalid: "ملف Word ده ناقص أو تالف، ومقدرناش نقراه.",
  },
  pdf: {
    encrypted: "ملف PDF ده محتاج كلمة سر علشان يتفتح. افتحه في برنامج PDF واحفظ نسخة من غير كلمة سر، وبعدين جرّب تاني.",
    empty: "ملف PDF ده مفيهوش نص نقدر نقراه ولا صور. لو كان صفحات متصوّرة (سكانر)، محتاج برنامج تعرّف على النص (OCR) الأول.",
    toolarge: "ملف PDF ده أكبر من اللي نقدر نقراه هنا.",
    invalid: "ملف PDF ده ناقص أو تالف، ومقدرناش نقراه.",
  },
  html: {
    empty: "الصفحة دي مفيهاش نص ولا صور.",
    toolarge: "صفحة HTML دي أكبر من اللي نقدر نقراه هنا.",
    toocomplex: "صفحة HTML دي فيها عناصر كتير أو متداخلة لعمق كبير، ومقدرناش نقراها.",
    invalid: "مقدرناش نقرا صفحة HTML دي.",
  },
  tmo: {
    damaged: "ملف .tmo ده اتغيّر أو اتلف بعد ما اتعمل (جزء منه مش مطابق لبصمته)، فمش هنفتحه للتعديل.",
    invalid: "الملف ده مش ملف .tmo سليم.",
  },
};
const KIND_NAME = { word: "Word", pdf: "PDF", html: "HTML", tmo: "TMO" };

// The paper a document's first page was set on, in tu (1/100 pt).
const PAPER_SIZES = {
  a3: [84189, 119055], a4: [59528, 84189], a5: [41953, 59528],
  b5: [49890, 70866], letter: [61200, 79200], legal: [61200, 100800],
};
function paperFor([w, h]) {
  if (!w || !h) return null;
  const near = (a, b) => Math.abs(a - b) <= 60;
  for (const [name, [pw, ph]] of Object.entries(PAPER_SIZES)) {
    if (near(w, pw) && near(h, ph)) return name;
    if (near(w, ph) && near(h, pw)) return `${name}-landscape`;
  }
  return null;
}

// Asks for the password of a locked .tmo file; null when cancelled.
function askPassword(name, wrong) {
  const dialog = $("openDlg");
  $("openName").textContent = name;
  $("openStatus").textContent = wrong ? "كلمة السر مش صح. جرّب تاني." : "";
  $("openPw").value = "";
  return new Promise((resolve) => {
    const finish = (value) => {
      $("openForm").onsubmit = null;
      $("openCancel").onclick = null;
      dialog.onclose = null;
      if (dialog.open) dialog.close();
      resolve(value);
    };
    $("openForm").onsubmit = (e) => {
      e.preventDefault();
      finish($("openPw").value);
    };
    $("openCancel").onclick = () => finish(null);
    dialog.onclose = () => finish(null);
    dialog.showModal();
    $("openPw").focus();
  });
}

// Reads the file in a worker that is thrown away afterwards (see
// import-worker.js).
function readImport(kind, bytes, password) {
  return new Promise((resolve, reject) => {
    const worker = new Worker("import-worker.js", { type: "module" });
    const done = () => worker.terminate();
    worker.onmessage = ({ data }) => {
      done();
      if (data.ok) resolve(JSON.parse(data.json));
      else reject(new Error(data.error));
    };
    worker.onerror = (e) => {
      done();
      e.preventDefault();
      reject(new Error(e.message || "worker"));
    };
    worker.postMessage({ kind, bytes, password }, [bytes.buffer]);
  });
}

function importKind(file) {
  if (/\.tmo$/i.test(file.name)) return "tmo";
  if (/\.pdf$/i.test(file.name) || file.type === "application/pdf") return "pdf";
  if (/\.docx$/i.test(file.name)) return "word";
  if (/\.(html?|xhtml)$/i.test(file.name) || file.type === "text/html") return "html";
  return null;
}

async function loadImport(file, kind = importKind(file)) {
  if (!state.builder) {
    toast("استنى لحد ما المحرك يحمّل، وبعدين جرّب تاني");
    return;
  }
  if (!kind) {
    toast("الملف ده مش .tmo ولا Word ‎(.docx)‎ ولا PDF ولا صفحة HTML.");
    return;
  }
  const name = KIND_NAME[kind];
  const data = new Uint8Array(await file.arrayBuffer());
  const reading = setTimeout(() => toast(`بنقرا ملف ${name}…`, 60000), 400);
  let doc;
  let password;
  try {
    for (;;) {
      try {
        // The worker takes the bytes; keep them for another try with a password.
        doc = await readImport(kind, kind === "tmo" ? data.slice() : data, password);
        break;
      } catch (e) {
        if (kind !== "tmo" || (e.message !== "encrypted" && e.message !== "password")) throw e;
        clearTimeout(reading);
        hideToast();
        password = await askPassword(file.name, e.message === "password");
        if (password === null) return;
      }
    }
  } catch (e) {
    toast(IMPORT_ERRORS[kind][e.message] || `تعذّر فتح ملف ${name}: ${e.message || e}`, 7000);
    return;
  } finally {
    clearTimeout(reading);
  }
  const current = $("src").value.trim();
  if (current && current !== STARTER.trim()
      && !confirm(`النص اللي في المحرر هيتبدّل بمحتوى ملف ${name}. نكمّل؟`)) {
    hideToast();
    return;
  }
  state.images.clear();
  for (const img of doc.images) {
    const data = Uint8Array.from(atob(img.data), (c) => c.charCodeAt(0));
    state.images.set(img.name, { data, width: img.width });
  }
  feedImages();
  $("src").value = doc.markdown;
  // The title field stays empty when the first heading already says it.
  $("title").value = doc.title && doc.title !== firstHeading() ? doc.title : "";
  $("author").value = doc.author;
  $("dir").value = doc.dir;
  const paper = paperFor(doc.page);
  if (paper) $("paper").value = paper;
  $("src").scrollTop = 0;
  saveDraft();
  rebuild();
  saveImages();
  const pics = doc.images.length ? ` ومعاه ${n(doc.images.length)} صورة` : "";
  let note = "";
  if (doc.source === "tmo-file") {
    if (doc.signatures) {
      const count = doc.signatures === 1 ? "توقيع" : doc.signatures === 2 ? "توقيعين"
        : `${n(doc.signatures)} ${doc.signatures <= 10 ? "توقيعات" : "توقيع"}`;
      note += ` الملف كان عليه ${count}، والتوقيع مبيتنقلش: أي تعديل بيعمل مستند جديد، ويتوقّع من جديد.`;
    }
    if (doc.encrypted) {
      note += " الملف كان مقفول بكلمة سر، والنسخة اللي هتنزّلها هتبقى مفتوحة إلا لو نزّلتها من «مقفول بكلمة سر».";
    }
    if (!note) note = " عدّل اللي تحبه، وبعدين نزّل الملف.";
  } else if (doc.source === "tmo") {
    note = " الملف ده متصدّر من TMO وجواه الملف الأصلي، فرجع زي ما كان بالظبط.";
  } else {
    if (doc.missing) {
      note += doc.source === "html"
        ? ` فيه ${n(doc.missing)} صورة مش جوه الصفحة نفسها (رابطها على النت أو في فولدر جنبها)، فمكانها هيظهر وصفها.`
        : ` فيه ${n(doc.missing)} صورة بصيغة مش مدعومة، فمكانها هيظهر وصفها.`;
    }
    if (doc.unreadable.length) {
      note += ` الصفحات دي مقدرناش نقراها: ${doc.unreadable.map(n).join("، ")}.`;
    }
    note += doc.source === "pdf"
      ? " اتبنى من صفحات الـ PDF، فراجع العناوين والقوايم والجداول قبل ما تنزّل الملف."
      : " راجعه وعدّل اللي تحبه، وبعدين نزّل الملف.";
  }
  const opened = doc.source === "tmo-file" ? "اتفتح" : "اتنقل محتوى";
  toast(`${opened} «${file.name}»${pics}.${note}`, doc.source === "tmo" ? 5000 : 8000);
}

$("wordBtn").addEventListener("click", () => $("wordFile").click());
$("wordFile").addEventListener("change", (e) => {
  const file = e.target.files[0];
  e.target.value = "";
  if (file) loadImport(file);
});

// Dropping a .tmo, Word, PDF, HTML or Markdown file on the editor opens it.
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
  const pictures = [...e.dataTransfer.files].filter(isPicture);
  if (pictures.length) {
    addPictures(pictures);
  } else if (importKind(file)) {
    loadImport(file);
  } else if (/\.(md|markdown|txt)$/i.test(file.name)) {
    const text = await file.text();
    const current = $("src").value.trim();
    if (current && current !== STARTER.trim()
        && !confirm("النص اللي في المحرر هيتبدّل بمحتوى الملف. نكمّل؟")) return;
    $("src").value = text;
    saveDraft();
    rebuild();
  } else {
    toast("اسحب صورة، أو ملف Word ‎(.docx)‎، أو PDF، أو صفحة HTML، أو ملف Markdown ‎(.md)‎");
  }
});

// --------------------------------------------------------------- images

const PICTURE = /^image\/(png|jpeg|webp)$/;
const isPicture = (file) => PICTURE.test(file.type) || /\.(png|jpe?g|webp)$/i.test(file.name);

// Gives the builder every image (after it is created or replaced).
function feedImages() {
  if (!state.builder) return;
  for (const [name, img] of state.images) state.builder.setImage(name, img.data, img.width || 0);
}

// A name the Markdown can use as is: no spaces or brackets, not taken.
function pictureName(fileName) {
  const dot = fileName.lastIndexOf(".");
  const ext = dot > 0 ? fileName.slice(dot + 1).toLowerCase().replace("jpeg", "jpg") : "png";
  const stem = (dot > 0 ? fileName.slice(0, dot) : fileName)
    .replace(/[\s()<>\[\]\\]+/g, "-").replace(/^-+|-+$/g, "") || "صورة";
  let name = `${stem}.${ext}`;
  for (let i = 2; state.images.has(name); i++) name = `${stem}-${i}.${ext}`;
  return name;
}

async function addPictures(files) {
  if (!state.builder) return;
  const added = [];
  for (const file of files) {
    const data = new Uint8Array(await file.arrayBuffer());
    const name = pictureName(file.name || "صورة.png");
    if (!state.builder.setImage(name, data, 0)) {
      toast(`«${file.name}» مش صورة PNG أو JPEG أو WebP، أو أكبر من المسموح`, 5000);
      continue;
    }
    state.images.set(name, { data, width: 0 });
    added.push(name);
  }
  if (!added.length) return;
  // Each picture becomes its own line, with the description selected so it
  // can be typed over right away.
  // They go after the line the caret is on, never in the middle of it (or
  // over a selection, such as the description of the previous picture).
  const editor = $("src");
  const end = editor.value.indexOf("\n", editor.selectionEnd);
  const lineEnd = end < 0 ? editor.value.length : end;
  editor.setSelectionRange(lineEnd, lineEnd);
  const text = added.map((name) => `![وصف الصورة](${name})`).join("\n\n");
  block(text);
  const at = editor.value.lastIndexOf(`![وصف الصورة](${added[added.length - 1]})`);
  if (at >= 0) editor.setSelectionRange(at + 2, at + 2 + "وصف الصورة".length);
  saveImages();
  toast("اكتب وصف للصورة مكان «وصف الصورة»: ده اللي بيتقري لمكفوفي البصر وبيظهر لو الصورة مفتحتش", 6000);
}

$("imageFile").addEventListener("change", (e) => {
  const files = [...e.target.files];
  e.target.value = "";
  addPictures(files);
});

// Pasting a picture (a screenshot, say) adds it too.
$("src").addEventListener("paste", (e) => {
  const files = [...(e.clipboardData?.files || [])].filter(isPicture);
  if (!files.length) return;
  e.preventDefault();
  addPictures(files.map((f, i) => (f.name && f.name !== "image.png")
    ? f : new File([f], `صورة-ملصقة-${Date.now()}-${i}.png`, { type: f.type })));
});

// Images are kept with the draft in IndexedDB (they are too big for
// localStorage). Only the ones the text still uses are saved.
const DB = { name: "tmo-create", store: "images" };

function openDb() {
  return new Promise((resolve, reject) => {
    const req = indexedDB.open(DB.name, 1);
    req.onupgradeneeded = () => req.result.createObjectStore(DB.store);
    req.onsuccess = () => resolve(req.result);
    req.onerror = () => reject(req.error);
  });
}

async function saveImages() {
  try {
    const text = $("src").value;
    const db = await openDb();
    const tx = db.transaction(DB.store, "readwrite");
    const store = tx.objectStore(DB.store);
    store.clear();
    for (const [name, img] of state.images) {
      if (text.includes(`(${name})`) || text.includes(`(<${name}>)`)) store.put(img, name);
    }
    await new Promise((resolve, reject) => {
      tx.oncomplete = resolve;
      tx.onerror = () => reject(tx.error);
    });
    db.close();
  } catch {
    // Private mode or no IndexedDB: images last until the page is closed.
  }
}

document.addEventListener("visibilitychange", () => {
  if (document.visibilityState === "hidden") saveImages();
});

async function restoreImages() {
  try {
    const db = await openDb();
    const tx = db.transaction(DB.store, "readonly");
    const store = tx.objectStore(DB.store);
    const [keys, values] = await Promise.all([store.getAllKeys(), store.getAll()].map((r) =>
      new Promise((resolve, reject) => {
        r.onsuccess = () => resolve(r.result);
        r.onerror = () => reject(r.error);
      })));
    keys.forEach((k, i) => state.images.set(k, values[i]));
    db.close();
  } catch {
    // Nothing kept.
  }
  feedImages();
}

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
  image: () => $("imageFile").click(),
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

function hideToast() {
  clearTimeout(toast.timer);
  $("toast").hidden = true;
}

// Exposed for automated tests.
window.tmoCreate = { state, rebuild, loadImport, addPictures };

start();
