// Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
// SPDX-License-Identifier: Apache-2.0

// TMO create page: a page you type on, fixed pages out. The editor edits
// the document tree itself (the CONT chunk, see tree.js), so a file opened
// here keeps what the editor does not show. Typesetting, font subsetting,
// PDF export and encryption all run in WebAssembly (crates/tmo-wasm,
// feature `create`). Nothing leaves the browser; the draft is kept in this
// browser's storage.

import "./app.js";
import init, { TmoBuilder, TmoDocument, encryptTmo, markdownToTree, treeToMarkdown, markdownKeepsTree } from "./pkg-create/tmo_wasm.js";
import { preparePrint, printDocument, printReady, cleanupPrint } from "./print.js";
import { handOff, takeHandOff } from "./handoff.js";
import { treeToDom, domToTree, lockedNode, showPicture, cssColor } from "./tree.js";
import { makeHistory } from "./history.js";
import * as grid from "./tables.js";
import { isDesktop, saveFile, saveAgain } from "./desktop.js";
import * as library from "./library.js";
import { EN, L, LOCALE, translatePage, languageLink } from "./i18n.js";

const $ = (id) => document.getElementById(id);
translatePage();
document.querySelector(".credit").append(languageLink());

const nf = new Intl.NumberFormat(LOCALE);
const n = (v) => nf.format(v);
const DRAFT = "tmo-create-draft";

const STARTER_AR = `<div style="text-align:center">

# عنوان المستند

</div>

اكتب هنا بالعربي أو English، والصفحات اللي جنبك بتتحدّث وأنت بتكتب.

## إزاي أنسّق النص؟

- حدّد أي كلام، وغيّر خطه أو لونه أو حجمه أو سطّره من الأزرار اللي فوق.
- وسّط الفقرة أو اضبطها على الطرفين، وزوّد المسافة البادئة أو المسافات بين الفقرات.
- ضيف جدول أو صورة أو رابط أو فاصل صفحة من نفس الشريط.
- الهوامش ورأس الصفحة وتذييلها وأرقام الصفحات من زر «إعداد الصفحة».

| البند | القيمة |
|---|---|
| مثال | 100 |

> لما تخلص، دوس «تنزيل الملف». الملف فيه الخط والصفحات والنص الحقيقي، ويتفتح بنفس الشكل في أي مكان.
`;

const STARTER_EN = `<div style="text-align:center">

# Document title

</div>

Type here in English or العربية; the pages beside you update as you write.

## How do I format text?

- Select any words, then change their font, colour or size, or underline them, with the buttons above.
- Centre or justify a paragraph, and change its indent or the space between paragraphs.
- Add a table, a picture, a link or a page break from the same bar.
- Margins, header, footer and page numbers are under “Page setup”.

| Item | Value |
|---|---|
| Example | 100 |

> When you are done, press “Download”. The file holds the font, the pages and the real text, and opens looking the same everywhere.
`;

const STARTER = L(STARTER_AR, STARTER_EN);

const state = {
  builder: null,
  defaultFont: null,
  userFont: null,
  bytes: null, // the latest built file
  pages: 0,
  timer: 0,
  // Images the text can show: name → { data: Uint8Array, width }.
  images: new Map(),
  // The visual editor is the default; Markdown is a choice.
  visual: true,
  // Blob URLs of pictures shown in the visual editor.
  shown: new Map(),
  // The document: its content tree without the page setup, the pictures
  // its image blocks show (block n shows sources[n - 1]), and the setup.
  tree: null,
  sources: [],
  page: null,
  // Blocks the page shows locked (see tree.js).
  store: { locked: new Map() },
  // What a file opened for editing had besides its text: form answers and
  // notes ({ form, annotations, anchors }), and attached files.
  kept: null,
  attachments: [],
  // Fonts given to the builder by family: a promise each.
  fonts: new Map(),
};

// ---------------------------------------------------------------- start

async function start() {
  const legacy = restoreDraft();
  if (!state.docId) state.docId = library.newId();
  library.getFile(state.docId).then((handle) => {
    if (handle && !state.target) state.target = { handle, name: handle.name };
  }, () => {});
  try {
    state.visual = localStorage.getItem(EDITOR_KEY) !== "md";
  } catch {
    // Private mode: the default stays.
  }
  try {
    await init();
    state.defaultFont = await fetchFont();
    startWorker();
    state.builder = new Builder(state.defaultFont, undefined);
    await restoreImages();
    // A draft from before the editor kept the tree is Markdown.
    if (!state.tree) fromMarkdown(legacy ?? STARTER);
    feedBuilder();
  } catch (e) {
    setStatus(L(`تعذّر تحميل محرك الصفحات: ${e.message || e}`, `Could not load the page engine: ${e.message || e}`), true);
    return;
  }
  // Markdown cannot hold everything; such a document opens on the page.
  setEditor(state.visual || !markdownKeeps());
  rebuild();
  // "Edit" in the viewer left a file here to open.
  const params = new URLSearchParams(location.search);
  if (params.has("edit")) {
    history.replaceState(null, "", location.pathname);
    const file = await takeHandOff("edit").catch(() => null);
    if (file) loadImport(file, "tmo");
  }
}

async function fetchFont(file = "NotoNaskhArabic-Regular.ttf") {
  for (const url of [file, `../fonts/${file}`]) {
    const res = await fetch(url).catch(() => null);
    if (res && res.ok) return new Uint8Array(await res.arrayBuffer());
  }
  throw new Error(L("الخط غير موجود", "The font is missing"));
}

// ---------------------------------------------------------------- fonts
//
// Text can be set in any of these; each is fetched the first time a
// document uses it, and only the letters used go into the file.

const FONT_FILES = {
  "Amiri": "Amiri-Regular.ttf",
  "Noto Kufi Arabic": "NotoKufiArabic-Regular.ttf",
  "Noto Sans Arabic": "NotoSansArabic-Regular.ttf",
};
const DEFAULT_FAMILY = "Noto Naskh Arabic";

/** Gives the builder a font by family name; resolves when it can be used. */
function loadFont(family) {
  if (state.fonts.has(family)) return state.fonts.get(family);
  const loading = (async () => {
    const data = FONT_FILES[family] ? await fetchFont(FONT_FILES[family]) : null;
    if (!data) return false;
    state.fontData = state.fontData || new Map();
    state.fontData.set(family, data);
    state.builder.addFont(data);
    return true;
  })().catch(() => false);
  state.fonts.set(family, loading);
  return loading;
}

/** Families a tree sets text in. */
function familiesOf(tree) {
  const out = new Set();
  const walk = (v) => {
    if (Array.isArray(v)) v.forEach(walk);
    else if (v && typeof v === "object") {
      if (typeof v.font === "string") out.add(v.font);
      Object.values(v).forEach(walk);
    }
  };
  walk(tree);
  return [...out];
}

/** Starts fetching the fonts the document uses and does not have yet;
 *  the pages are set again once they are there. */
function fetchMissingFonts() {
  const missing = familiesOf([state.tree, state.page]).filter((f) => FONT_FILES[f] && !state.fonts.has(f));
  if (missing.length) Promise.all(missing.map(loadFont)).then(() => schedule(false));
}

// ---------------------------------------------------------------- the document

/** The tree and pictures from Markdown. */
function fromMarkdown(md) {
  const r = JSON.parse(markdownToTree(md));
  state.tree = { blocks: r.tree.blocks };
  state.sources = r.sources;
}

/** Reads what is written into the tree. */
function readEditor() {
  if (state.visual) {
    const { blocks, sources } = domToTree(wys, state.store);
    state.tree = { blocks };
    state.sources = sources;
  } else {
    fromMarkdown($("src").value);
  }
}

/** The whole content tree, page setup included. */
function contentTree() {
  return state.page ? { blocks: state.tree.blocks, page: state.page } : { blocks: state.tree.blocks };
}

/** Whether Markdown holds the document as it is. */
function markdownKeeps() {
  if (!state.tree) return true;
  try {
    return markdownKeepsTree(JSON.stringify(state.tree), JSON.stringify(state.sources));
  } catch {
    return false;
  }
}

// ---------------------------------------------------------------- build
//
// The pages are set in a worker (layout-worker.js), so the page you type on
// never waits for them, and only the pages near the screen are drawn. A
// save, print or export that needs the file before the worker has it sets
// it here at once. Without the worker (it failed to start, or broke), all
// of it happens here.

/** The builder: one here, and the same one in the worker, kept in step. */
class Builder {
  constructor(defaultFont, userFont) {
    this.here = new TmoBuilder(defaultFont, userFont);
    toWorker({ op: "reset", defaultFont, userFont: userFont ?? null });
  }
  addFont(data) {
    const family = this.here.addFont(data);
    toWorker({ op: "font", data });
    return family;
  }
  setImage(name, data, width) {
    const ok = this.here.setImage(name, data, width);
    if (ok) toWorker({ op: "image", name, data, width });
    return ok;
  }
  keep(kept) {
    this.here.keep(kept);
    toWorker({ op: "keep", kept });
  }
  keepAttachment(name, mime, description, data) {
    this.here.keepAttachment(name, mime, description, data);
    toWorker({ op: "attach", name, mime, description, data });
  }
  buildTree(...args) {
    return this.here.buildTree(...args);
  }
  free() {
    this.here.free();
  }
}

const layout = {
  worker: null,
  busy: false, // a build is in the worker
  again: false, // and another is wanted when it is done
  gen: 0, // the latest build asked for
  shownGen: -1, // the build whose pages are on screen
  sizes: [], // [width, height] of each page of the shown build
  svgs: [], // the SVG of each page drawn for the shown build
  drawn: [], // the SVG each sheet shows now
  here: null, // the shown build when it was set here, to draw its pages
  asked: new Set(), // pages asked of the worker for the shown build
};

function startWorker() {
  try {
    layout.worker = new Worker(new URL("./layout-worker.js", import.meta.url), { type: "module" });
  } catch {
    layout.worker = null;
    return;
  }
  layout.worker.onmessage = ({ data }) => fromWorker(data);
  layout.worker.onerror = () => dropWorker();
}

function toWorker(message) {
  if (layout.worker) layout.worker.postMessage(message);
}

// The worker failed: from now on the pages are set here.
function dropWorker() {
  if (!layout.worker) return;
  layout.worker.terminate();
  layout.worker = null;
  layout.busy = false;
  if (state.builder) rebuildHere();
}

// Something was written: the pages follow once the typing pauses.
function schedule(edited = true) {
  if (edited) {
    state.unsaved = true;
    state.dirty = true;
  }
  clearTimeout(state.timer);
  state.timer = setTimeout(rebuild, 300);
}

/** Reads what is written; false when it cannot be read. */
function readNow() {
  if (!state.dirty) return true;
  try {
    readEditor();
    state.dirty = false;
    return true;
  } catch (e) {
    // It stays unread: the next build tries again, and a save refuses.
    state.stale = true;
    setStatus(L(`في مشكلة في النص: ${e.message || e}`, `There is a problem in the text: ${e.message || e}`), true);
    return false;
  }
}

/** What the builder is given: the tree and the fields beside it. */
function buildArgs() {
  return [JSON.stringify(contentTree()), JSON.stringify(state.sources), $("paper").value, $("dir").value, $("title").value, $("author").value];
}

function rebuild() {
  clearTimeout(state.timer);
  state.timer = null;
  if (!state.builder || !state.tree) return;
  if (!readNow()) return;
  saveDraft();
  fetchMissingFonts();
  layout.gen++;
  if (!layout.worker) return rebuildHere();
  // One build at a time: on a slow phone, typing does not pile them up.
  if (layout.busy) {
    layout.again = true;
    return;
  }
  sendBuild();
}

function sendBuild() {
  layout.busy = true;
  layout.again = false;
  layout.sentPages = nearPages();
  toWorker({ op: "build", gen: layout.gen, args: buildArgs(), pages: layout.sentPages });
}

function fromWorker(m) {
  if (m.op === "broken") return dropWorker();
  if (m.op === "built") {
    layout.busy = false;
    // A build overtaken by more typing still shows, newer than what is on
    // screen; its file is not saved (see bytesNow).
    if (m.error) {
      if (m.gen === layout.gen) buildFailed(m.error);
    } else if (m.gen > layout.shownGen) {
      // The worker sends the pages it was asked for with the file.
      built(m.bytes, m.sizes.map((s) => Array.from(s)), m.gen, null, layout.sentPages);
    }
    if (layout.again || m.gen !== layout.gen) sendBuild();
  } else if (m.op === "pages" && m.gen === layout.shownGen) {
    for (const [i, svg] of Object.entries(m.svgs)) layout.svgs[i] = svg;
    paintVisible();
  }
}

// Sets the pages here, now: without the worker, and when a save needs the
// file before the worker has it.
function rebuildHere() {
  let bytes;
  try {
    bytes = state.builder.buildTree(...buildArgs());
  } catch (e) {
    buildFailed(e.message || e);
    return false;
  }
  const doc = new TmoDocument(bytes);
  const sizes = [];
  for (let i = 0; i < doc.pageCount(); i++) sizes.push(Array.from(doc.pageSize(i)));
  built(bytes, sizes, layout.gen, doc);
  return true;
}

function buildFailed(message) {
  // The last good pages stay on screen, but they are not what is written
  // now, so nothing is saved from them.
  state.stale = true;
  setStatus(L(`في مشكلة في النص: ${message}`, `There is a problem in the text: ${message}`), true);
}

/** A new file is set: its pages replace the ones on screen. `doc`, when
 *  given, draws them here; otherwise the worker does, and has already been
 *  asked for the pages `asked`. */
function built(bytes, sizes, gen, doc, asked = []) {
  state.stale = false;
  state.bytes = bytes;
  state.bytesGen = gen;
  state.pages = sizes.length;
  layout.shownGen = gen;
  layout.sizes = sizes;
  layout.svgs = [];
  layout.asked = new Set(asked);
  if (layout.here) layout.here.free();
  layout.here = doc || null;
  placeSheets();
  state.words = countWords(state.tree);
  showFacts();
}

// ---------------------------------------------------------------- word count

const WORD = /[\p{L}\p{N}][\p{L}\p{M}\p{N}'’_-]*/gu;
const wordsIn = (text) => (text.match(WORD) || []).length;

/** The words written: the text of every block, without equations,
 *  drawings or form fields. */
function countWords(tree) {
  let count = 0;
  const walk = (v) => {
    if (Array.isArray(v)) v.forEach(walk);
    else if (v && typeof v === "object") {
      if (v.type === "math" || v.type === "drawing" || v.type === "field") return;
      for (const [k, x] of Object.entries(v)) {
        if (k === "text" && typeof x === "string") count += wordsIn(x);
        else if (typeof x === "object") walk(x);
      }
    }
  };
  walk(tree);
  return count;
}

const wordsText = (c) => EN ? `${n(c)} word${c === 1 ? "" : "s"}` : c === 1 ? "كلمة واحدة" : c === 2 ? "كلمتان" : c >= 3 && c <= 10 ? `${n(c)} كلمات` : `${n(c)} كلمة`;

/** The status line: pages, words (those selected too, as in a word
 *  processor), and the file's size. */
function showFacts() {
  if (state.stale || !state.bytes) return;
  const pages = EN ? `${n(state.pages)} page${state.pages === 1 ? "" : "s"}` : state.pages === 1 ? "صفحة واحدة" : state.pages === 2 ? "صفحتان" : `${n(state.pages)} صفحات`;
  const sel = getSelection();
  const picked = state.visual && sel.rangeCount && !sel.isCollapsed && wys.contains(sel.anchorNode) ? wordsIn(sel.toString()) : 0;
  const words = picked ? L(`${n(picked)} من ${n(state.words)} كلمة`, `${n(picked)} of ${n(state.words)} words`) : wordsText(state.words);
  setStatus([pages, words, sizeText(state.bytes.length), L("الخط مدمج جوه الملف", "font embedded in the file")]);
}
let factsTimer = 0;
document.addEventListener("selectionchange", () => {
  clearTimeout(factsTimer);
  factsTimer = setTimeout(showFacts, 150);
});

/** The file as written now, set here if the worker has not set it yet;
 *  false when the text has a problem. */
function bytesNow() {
  if (!state.builder || !state.tree) return false;
  if (state.timer || state.dirty) rebuild();
  if (state.dirty) return false;
  if (state.bytes && state.bytesGen === layout.gen && !state.stale) return true;
  return rebuildHere();
}

// ---------------------------------------------------------------- pages on screen
//
// Every page has its sheet, sized like the page, but only the sheets on or
// near the screen hold their drawing: a long document is a few pages of
// drawing however long it is, and a sheet is drawn again only when what it
// shows changed.

const sheetsBox = $("sheets");
const nearSheets = new Set();
const sheetWatch = "IntersectionObserver" in window
  ? new IntersectionObserver((entries) => {
    for (const e of entries) {
      const i = +e.target.dataset.page;
      if (e.isIntersecting) nearSheets.add(i);
      else nearSheets.delete(i);
    }
    paintVisible();
  }, { root: document.querySelector(".preview"), rootMargin: "150% 0px" })
  : null;

/** The pages on or near the screen (all of them without the observer). */
function nearPages() {
  if (!sheetWatch) return [...Array(layout.sizes.length || 0).keys()];
  return [...nearSheets].sort((a, b) => a - b);
}

/** One sheet per page, each sized like its page. */
function placeSheets() {
  const count = layout.sizes.length;
  while (sheetsBox.children.length > count) {
    const last = sheetsBox.lastChild;
    clearSheet(sheetsBox.children.length - 1);
    sheetWatch?.unobserve(last);
    nearSheets.delete(+last.dataset.page);
    last.remove();
  }
  for (let i = 0; i < count; i++) {
    let sheet = sheetsBox.children[i];
    if (!sheet) {
      sheet = document.createElement("div");
      sheet.className = "sheet";
      sheet.dataset.page = i;
      sheet.setAttribute("aria-label", L(`صفحة ${n(i + 1)}`, `Page ${n(i + 1)}`));
      sheetsBox.append(sheet);
      sheetWatch?.observe(sheet);
    }
    const [w, h] = layout.sizes[i];
    const ratio = `${w} / ${h}`;
    if (sheet.style.aspectRatio !== ratio) sheet.style.aspectRatio = ratio;
  }
  paintVisible();
}

/** Draws the sheets near the screen, asking the worker for any page it has
 *  not drawn yet, and empties the ones far from it. */
function paintVisible() {
  const near = new Set(nearPages());
  const missing = [];
  for (const i of near) {
    let svg = layout.svgs[i];
    if (svg === undefined && layout.here) svg = layout.svgs[i] = layout.here.pageSvg(i);
    if (svg === undefined) {
      if (!layout.asked.has(i)) missing.push(i);
      continue;
    }
    if (layout.drawn[i] !== svg) paintSheet(i, svg);
  }
  if (missing.length && layout.worker) {
    missing.forEach((i) => layout.asked.add(i));
    toWorker({ op: "draw", gen: layout.shownGen, pages: missing });
  }
  for (let i = 0; i < layout.drawn.length; i++) {
    if (layout.drawn[i] && !near.has(i)) clearSheet(i);
  }
  // Pages far away are not kept: they are asked for again when scrolled to.
  for (const i of Object.keys(layout.svgs)) if (!near.has(+i)) delete layout.svgs[i];
}

function paintSheet(i, svgText) {
  const sheet = sheetsBox.children[i];
  if (!sheet) return;
  // A page of text is shown as a picture: the browser draws it once, and
  // typing beside it does not make it go over thousands of letters again.
  // A page with pictures stays a drawing, as pictures on it are dragged.
  if (!svgText.includes("<image")) {
    layout.drawn[i] = svgText;
    const img = document.createElement("img");
    img.alt = "";
    img.hidden = true;
    img.src = URL.createObjectURL(new Blob([svgText], { type: "image/svg+xml" }));
    sheet.append(img);
    // The page it replaces stays until it is ready, so nothing blinks.
    const show = () => {
      if (img.parentNode !== sheet) return;
      for (const old of [...sheet.children]) {
        if (old === img) break;
        if (old.tagName === "IMG") URL.revokeObjectURL(old.src);
        old.remove();
      }
      img.hidden = false;
    };
    img.decode().then(show, show);
    return;
  }
  clearSheet(i);
  layout.drawn[i] = svgText;
  // The SVG comes from our own renderer: paths, rects, validated colours,
  // and images as data: URIs with escaped alt text.
  sheet.innerHTML = svgText;
  const svg = sheet.firstElementChild;
  svg.removeAttribute("width");
  svg.removeAttribute("height");
  svg.setAttribute("aria-hidden", "true");
  for (const im of svg.querySelectorAll("image[data-block]")) {
    const b = state.tree && findBlock(im.dataset.block);
    if (b && b.wrap && b.wrap !== "inline") im.classList.add("movable");
  }
}

/** Empties a sheet, letting go of the picture it showed. */
function clearSheet(i) {
  const sheet = sheetsBox.children[i];
  if (sheet) for (const img of sheet.querySelectorAll(":scope > img")) URL.revokeObjectURL(img.src);
  if (sheet) sheet.textContent = "";
  layout.drawn[i] = undefined;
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
  if (bytes < 1024) return `${n(bytes)} ${L("بايت", "bytes")}`;
  if (bytes < 1024 * 1024) return `${n(Math.round(bytes / 102.4) / 10)} ${L("ك.ب", "KB")}`;
  return `${n(Math.round(bytes / 104857.6) / 10)} ${L("م.ب", "MB")}`;
}

// ---------------------------------------------------------------- draft

/** The document as it is kept: its text and the fields beside it. */
function draftData() {
  return {
    tree: state.tree,
    sources: state.sources,
    page: state.page,
    kept: state.kept,
    id: state.docId,
    title: $("title").value,
    author: $("author").value,
    paper: $("paper").value,
    dir: $("dir").value,
  };
}

function saveDraft() {
  // Text from a file that was locked with a password stays in this page
  // only: it is never written to the browser's storage, and the draft kept
  // from before is left as it was.
  if (state.private || !state.tree) return;
  try {
    localStorage.setItem(DRAFT, JSON.stringify(draftData()));
  } catch {
    // Private mode or full storage: the draft just is not kept.
  }
  clearTimeout(state.snapTimer);
  state.snapTimer = setTimeout(snapshot, 3000);
}

/** Puts the fields of a kept document back (the draft or one from the
 *  documents list). */
function applyDraft(d) {
  $("title").value = d.title || "";
  $("author").value = d.author || "";
  if ([...$("paper").options].some((o) => o.value === d.paper)) $("paper").value = d.paper;
  if (["auto", "rtl", "ltr"].includes(d.dir)) $("dir").value = d.dir;
  state.tree = { blocks: d.tree.blocks };
  state.sources = Array.isArray(d.sources) ? d.sources : [];
  state.page = d.page && typeof d.page === "object" ? d.page : null;
  state.kept = d.kept && typeof d.kept === "object" ? d.kept : null;
  if (typeof d.id === "string") state.docId = d.id;
}

/** Restores the draft; returns its Markdown when it is an older draft. */
function restoreDraft() {
  let d = null;
  try {
    d = JSON.parse(localStorage.getItem(DRAFT));
  } catch {
    d = null;
  }
  if (!d) return null;
  if (d.tree && Array.isArray(d.tree.blocks)) {
    applyDraft(d);
    return null;
  }
  $("title").value = d.title || "";
  $("author").value = d.author || "";
  if ([...$("paper").options].some((o) => o.value === d.paper)) $("paper").value = d.paper;
  if (["auto", "rtl", "ltr"].includes(d.dir)) $("dir").value = d.dir;
  return typeof d.src === "string" ? d.src : null;
}

// ------------------------------------------------------------ downloads

function baseName() {
  const fromTitle = ($("title").value || firstHeading() || L("مستند", "document")).replace(/[\\/:*?"<>|\u0000-\u001f]/g, "").trim();
  return fromTitle.slice(0, 60) || L("مستند", "document");
}

function firstHeading() {
  const h = state.tree && state.tree.blocks.find((b) => b.type === "heading");
  return h ? h.content.map((s) => s.text).join("").trim() : "";
}

// Saves a file; resolves to false when it was not saved (the desktop app's
// save dialog was cancelled, or writing failed).
async function download(data, name, type) {
  if (isDesktop) {
    try {
      return (await saveFile(data instanceof Uint8Array ? data : new Uint8Array(data), name)) != null;
    } catch (e) {
      toast(L(`تعذّر الحفظ: ${e}`, `Could not save: ${e}`), 5000);
      return false;
    }
  }
  const url = URL.createObjectURL(new Blob([data], { type }));
  const a = document.createElement("a");
  a.href = url;
  a.download = name;
  document.body.append(a);
  a.click();
  a.remove();
  setTimeout(() => URL.revokeObjectURL(url), 10000);
  return true;
}

// Every save, print and export uses what is written now: a build still
// waiting for the typing to pause runs first.
function needBytes() {
  if (!bytesNow() && state.stale) {
    toast(L("في مشكلة في النص (مكتوبة فوق الصفحات). صلّحها الأول، علشان الملف يطلع باللي مكتوب دلوقتي.", "There is a problem in the text (shown above the pages). Fix it first, so the file has what is written now."), 6000);
    return false;
  }
  if (state.bytes) return true;
  toast(L("لسه مفيش صفحات: اكتب حاجة الأول", "No pages yet: write something first"));
  return false;
}

// ----------------------------------------------------------------- save
//
// As in a word processor: the first save asks where, and later saves go
// into the same file without asking. That works in the app (a file picked
// in its save dialog) and in browsers that let a page write a file the user
// picked (Chrome and Edge on a computer). Elsewhere each save downloads a
// copy; the document itself is kept in the browser either way (library.js).

const canPick = isDesktop || typeof window.showSaveFilePicker === "function";

/** Writes the file into `state.target`; false when that cannot be done. */
async function saveInPlace(bytes) {
  const t = state.target;
  try {
    if (t.number) {
      await saveAgain(bytes, t.number);
      return true;
    }
    if (t.handle) {
      const ok = (await t.handle.queryPermission({ mode: "readwrite" })) === "granted"
        || (await t.handle.requestPermission({ mode: "readwrite" })) === "granted";
      if (!ok) return false;
      const w = await t.handle.createWritable();
      await w.write(bytes);
      await w.close();
      return true;
    }
  } catch {
    // Gone, moved or no longer allowed: ask where instead.
  }
  return false;
}

/** Asks where to save, and saves there; the file is the document's from
 *  now on. False when the user cancelled. */
async function saveAsk(bytes) {
  const name = `${baseName()}.tmo`;
  if (isDesktop) {
    try {
      const number = await saveFile(bytes, name);
      if (number == null) return false;
      state.target = { number, name };
      return true;
    } catch (e) {
      toast(L(`تعذّر الحفظ: ${e}`, `Could not save: ${e}`), 5000);
      return false;
    }
  }
  if (typeof window.showSaveFilePicker === "function") {
    let handle;
    try {
      handle = await window.showSaveFilePicker({ suggestedName: name, types: [{ description: "TMO", accept: { "application/x-tmo": [".tmo"] } }] });
    } catch (e) {
      if (e && e.name === "AbortError") return false;
      return download(bytes, name, "application/octet-stream");
    }
    state.target = { handle, name: handle.name };
    library.putFile(state.docId, state.private ? null : handle).catch(() => {});
    return saveInPlace(bytes);
  }
  return download(bytes, name, "application/octet-stream");
}

async function save(ask) {
  if (!needBytes()) return;
  const bytes = state.bytes;
  const done = (!ask && state.target && (await saveInPlace(bytes))) || (await saveAsk(bytes));
  if (!done) return;
  state.unsaved = false;
  snapshot();
  toast(state.target
    ? L(`اتحفظ في «${state.target.name}»`, `Saved in “${state.target.name}”`)
    : L("نُزّل الملف", "File downloaded"));
}

$("saveBtn").addEventListener("click", () => save(false));
$("saveAsBtn").addEventListener("click", () => save(true));
if (canPick) {
  $("saveBtn").textContent = L("حفظ", "Save");
  $("saveBtn").title = L("حفظ (Ctrl+S): أول مرة بتختار مكانه، وبعدها بيتحفظ في نفس الملف", "Save (Ctrl+S): the first time you choose where; after that it saves into the same file");
} else {
  $("saveAsBtn").hidden = true;
}

// ------------------------------------------------------------ documents
//
// Every document written here is kept in the browser (library.js), so
// starting a new one or opening a file never loses the one before: it is
// in the documents list. A locked file's text is never kept.

// The pictures and attached files last written for the open document, to
// write them again only when they change.
let keptMedia = null;

/** What the documents list calls the open document. */
function docTitle() {
  const first = state.tree.blocks.find((b) => Array.isArray(b.content) && b.content.some((x) => typeof x.text === "string" && x.text.trim()));
  const words = first ? first.content.map((x) => x.text || "").join("").trim() : "";
  return $("title").value.trim() || firstHeading() || words.slice(0, 60) || L("مستند من غير عنوان", "Untitled document");
}

/** Keeps the open document in the documents list (now). */
async function snapshot() {
  clearTimeout(state.snapTimer);
  state.snapTimer = null;
  if (state.private || !state.tree || isUntouched()) return;
  const used = usedImages();
  const images = [...state.images].filter(([name]) => used.has(name));
  const same = keptMedia && keptMedia.id === state.docId
    && keptMedia.images.length === images.length
    && keptMedia.images.every(([name, img], i) => name === images[i][0] && img === images[i][1])
    && keptMedia.attachments.length === state.attachments.length
    && keptMedia.attachments.every((a, i) => a === state.attachments[i]);
  const media = same ? undefined : { id: state.docId, images, attachments: [...state.attachments] };
  try {
    await library.putDoc({ ...draftData(), title: docTitle(), updated: Date.now() }, media);
    if (media) keptMedia = media;
  } catch {
    // Private mode or full storage: the list just does not get it.
  }
}

/** Before the editor gets another document: keeps the open one, or, when
 *  it cannot be kept (a locked file), asks. False to stay. */
async function leaveDoc() {
  if (state.private && state.unsaved) {
    return confirm(L("المستند ده جه من ملف مقفول بكلمة سر، ومش بيتحفظ في المتصفح. لو كمّلت من غير ما تحفظه، التعديلات هتضيع. نكمّل؟", "This document came from a locked file and is not kept in the browser. If you go on without saving it, your edits are lost. Continue?"));
  }
  if (state.timer) rebuild();
  await snapshot();
  await saveImages();
  return true;
}

/** Gives the editor a document of its own: a new id and no file yet. */
function freshDoc() {
  state.docId = library.newId();
  state.target = null;
  keptMedia = null;
}

/** Shows the document that is now in `state` (after the fields and tree
 *  were set). */
function showDoc() {
  setEditor(state.visual || !markdownKeeps());
  state.dirty = false;
  state.unsaved = false;
  rebuild();
  saveImages();
}

async function newDoc() {
  if (!(await leaveDoc())) return;
  newDocument();
  freshDoc();
  state.images.clear();
  feedImages();
  for (const id of ["title", "author"]) $(id).value = "";
  state.tree = { blocks: [{ type: "paragraph", content: [] }] };
  state.sources = [];
  showDoc();
  if (state.visual) wys.focus();
}

async function openDoc(id) {
  if (id === state.docId) return;
  if (!(await leaveDoc())) return;
  let d;
  try {
    d = await library.getDoc(id);
  } catch {
    d = null;
  }
  if (!d || !d.tree || !Array.isArray(d.tree.blocks)) {
    toast(L("تعذّر فتح المستند ده", "Could not open this document"));
    return;
  }
  newDocument();
  state.target = null;
  applyDraft(d);
  state.images.clear();
  for (const [name, img] of d.media.images) state.images.set(name, img);
  feedImages();
  state.attachments = d.media.attachments || [];
  keepExtras();
  keptMedia = { id, images: d.media.images, attachments: state.attachments.slice() };
  library.getFile(id).then((handle) => {
    if (handle && state.docId === id) state.target = { handle, name: handle.name };
  }, () => {});
  showDoc();
}

// The list, newest first, with the open document marked.
async function showDocs() {
  const list = $("docsList");
  list.textContent = "";
  let docs = [];
  try {
    await snapshot();
    docs = await library.listDocs();
  } catch {
    docs = [];
  }
  $("docsEmpty").hidden = docs.length > 0;
  const when = new Intl.DateTimeFormat(L("ar-EG", "en"), { dateStyle: "medium", timeStyle: "short" });
  for (const d of docs) {
    const li = document.createElement("li");
    const open = document.createElement("button");
    open.type = "button";
    open.className = "doc-open";
    const title = document.createElement("bdi");
    title.textContent = d.title || L("مستند من غير عنوان", "Untitled document");
    const time = document.createElement("small");
    time.textContent = d.id === state.docId ? L("مفتوح دلوقتي", "Open now") : when.format(d.updated);
    open.append(title, time);
    open.addEventListener("click", () => {
      $("docsDlg").close();
      openDoc(d.id);
    });
    const del = document.createElement("button");
    del.type = "button";
    del.className = "icon doc-del";
    del.title = L(`امسح «${title.textContent}»`, `Delete “${title.textContent}”`);
    del.setAttribute("aria-label", del.title);
    del.innerHTML = '<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M5 7h14M10 7V5h4v2M7 7l1 12h8l1-12"/></svg>';
    del.hidden = d.id === state.docId;
    del.addEventListener("click", async () => {
      if (!confirm(L(`المستند «${title.textContent}» هيتمسح من المتصفح. الملفات اللي حفظتها منه مش هتتمسح. نكمّل؟`, `“${title.textContent}” will be deleted from the browser. Files you saved from it are not deleted. Continue?`))) return;
      await library.deleteDoc(d.id).catch(() => {});
      li.remove();
      $("docsEmpty").hidden = list.children.length > 0;
    });
    if (d.id === state.docId) li.className = "current";
    li.append(open, del);
    list.append(li);
  }
}

$("docsBtn").addEventListener("click", async () => {
  await showDocs();
  $("docsDlg").showModal();
});
$("docsNew").addEventListener("click", () => {
  $("docsDlg").close();
  newDoc();
});
$("docsClose").addEventListener("click", () => $("docsDlg").close());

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
$("printBtn").addEventListener("click", async () => {
  if (!needBytes()) return;
  const doc = new TmoDocument(state.bytes);
  try {
    await printDocument(doc, { pdf: () => doc.toPdf(`${baseName()}.tmo`) });
  } finally {
    doc.free();
  }
});
window.addEventListener("beforeprint", () => {
  if (!printReady() && !preparePrintCopy()) cleanupPrint();
});

$("pdfBtn").addEventListener("click", () => {
  if (!needBytes()) return;
  const doc = new TmoDocument(state.bytes);
  try {
    const pdf = doc.toPdf(`${baseName()}.tmo`);
    download(pdf, `${baseName()}.pdf`, "application/pdf").then((ok) => ok && toast(L("نُزّل ملف PDF، وملف ‎.tmo‎ مرفق جواه", "PDF downloaded, with the .tmo file attached inside it")));
  } catch (e) {
    toast(L(`تعذّر إنشاء PDF: ${e.message || e}`, `Could not make the PDF: ${e.message || e}`));
  } finally {
    doc.free();
  }
});

// Hands the file to the viewer (see handoff.js).
$("viewBtn").addEventListener("click", async () => {
  if (!needBytes()) return;
  try {
    await handOff("view", `${baseName()}.tmo`, state.bytes);
  } catch {
    toast(L("المتصفح ده مش سامح نحفظ الملف مؤقتًا؛ نزّله وافتحه في العارض.", "This browser does not let us keep the file for a moment; download it and open it in the viewer."));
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
    status.textContent = L("كلمتين السر مش زي بعض.", "The two passwords are not the same.");
    status.classList.add("bad");
    return;
  }
  $("lockGo").disabled = true;
  status.textContent = L("جارٍ التشفير…", "Locking…");
  // Let the status paint: deriving the key takes about a second.
  await new Promise((r) => setTimeout(r, 30));
  try {
    const locked = encryptTmo(state.bytes, $("pw1").value);
    const saved = await download(locked, L(`${baseName()} (مقفول).tmo`, `${baseName()} (locked).tmo`), "application/octet-stream");
    dlg.close();
    if (saved) {
      state.unsaved = false;
      toast(L("نُزّلت النسخة المقفولة", "Locked copy downloaded"));
    }
  } catch (err) {
    status.textContent = L(`تعذّر التشفير: ${err.message || err}`, `Could not lock the file: ${err.message || err}`);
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
    const b = new Builder(state.defaultFont, data);
    state.builder.free();
    state.builder = b;
    feedBuilder();
    state.userFont = data;
    $("fontName").textContent = file.name.replace(/\.(ttf|otf)$/i, "");
    $("fontReset").hidden = false;
    toast(L("الخط ده هيتدمج في الملف؛ اتأكد إن رخصته بتسمح بكده", "This font will be embedded in the file; make sure its licence allows that"));
    rebuild();
  } catch (err) {
    toast(L(`الملف ده مش خط مدعوم: ${err.message || err}`, `This file is not a supported font: ${err.message || err}`));
  }
});
$("fontReset").addEventListener("click", () => {
  const b = new Builder(state.defaultFont, undefined);
  state.builder.free();
  state.builder = b;
  feedBuilder();
  state.userFont = null;
  $("fontName").textContent = "Noto Naskh";
  $("fontReset").hidden = true;
  rebuild();
});

// ----------------------------------------------- Word, PDF, HTML and .tmo

const IMPORT_ERRORS = {
  word: {
    legacy: L("ده ملف ‎.doc‎ قديم أو ملف Word عليه كلمة سر. افتحه في Word واحفظه بصيغة ‎.docx‎ من غير كلمة سر، وبعدين جرّب تاني.", "This is an old .doc file, or a Word file with a password. Open it in Word, save it as .docx without a password, then try again."),
    notzip: L("الملف ده مش ملف Word بصيغة ‎.docx‎.", "This is not a Word .docx file."),
    invalid: L("ملف Word ده ناقص أو تالف، ومقدرناش نقراه.", "This Word file is incomplete or damaged; we could not read it."),
  },
  pdf: {
    encrypted: L("ملف PDF ده محتاج كلمة سر علشان يتفتح. افتحه في برنامج PDF واحفظ نسخة من غير كلمة سر، وبعدين جرّب تاني.", "This PDF needs a password to open. Open it in a PDF program, save a copy without a password, then try again."),
    empty: L("ملف PDF ده مفيهوش نص نقدر نقراه ولا صور. لو كان صفحات متصوّرة (سكانر)، محتاج برنامج تعرّف على النص (OCR) الأول.", "This PDF has no text we can read and no pictures. If it is scanned pages, it needs text recognition (OCR) first."),
    toolarge: L("ملف PDF ده أكبر من اللي نقدر نقراه هنا.", "This PDF is larger than we can read here."),
    invalid: L("ملف PDF ده ناقص أو تالف، ومقدرناش نقراه.", "This PDF is incomplete or damaged; we could not read it."),
  },
  html: {
    empty: L("الصفحة دي مفيهاش نص ولا صور.", "This page has no text and no pictures."),
    toolarge: L("صفحة HTML دي أكبر من اللي نقدر نقراه هنا.", "This HTML page is larger than we can read here."),
    toocomplex: L("صفحة HTML دي فيها عناصر كتير أو متداخلة لعمق كبير، ومقدرناش نقراها.", "This HTML page has too many elements, or nests them too deeply, for us to read."),
    invalid: L("مقدرناش نقرا صفحة HTML دي.", "We could not read this HTML page."),
  },
  tmo: {
    damaged: L("ملف .tmo ده اتغيّر أو اتلف بعد ما اتعمل (جزء منه مش مطابق لبصمته)، فمش هنفتحه للتعديل.", "This .tmo file was changed or damaged after it was made (a part does not match its checksum), so it will not be opened for editing."),
    invalid: L("الملف ده مش ملف .tmo سليم.", "This is not a valid .tmo file."),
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
  $("openStatus").textContent = wrong ? L("كلمة السر مش صح. جرّب تاني.", "Wrong password. Try again.") : "";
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

const fromBase64 = (b64) => Uint8Array.from(atob(b64), (c) => c.charCodeAt(0));

/** Whether the editor still has only the starting text. */
function isUntouched() {
  if (!state.tree) return true;
  const blocks = state.tree.blocks;
  if (!blocks.length || (blocks.length === 1 && blocks[0].type === "paragraph" && !blocks[0].content.length)) return true;
  try {
    const strip = (v) => JSON.stringify(v, (k, x) => (k === "id" ? undefined : x));
    return [STARTER_AR, STARTER_EN].some((m) => strip(JSON.parse(markdownToTree(m)).tree.blocks) === strip(blocks));
  } catch {
    return false;
  }
}

/** Forgets everything of the document before: page setup, kept answers,
 *  notes and attached files, and that it was locked. */
function newDocument() {
  state.page = null;
  state.kept = null;
  state.attachments = [];
  state.private = false;
  state.store = { locked: new Map() };
  keepExtras();
}

async function loadImport(file, kind = importKind(file)) {
  if (!state.builder) {
    toast(L("استنى لحد ما المحرك يحمّل، وبعدين جرّب تاني", "Wait until the engine has loaded, then try again"));
    return;
  }
  if (!kind) {
    toast(L("الملف ده مش .tmo ولا Word ‎(.docx)‎ ولا PDF ولا صفحة HTML.", "This is not a .tmo, Word (.docx), PDF or HTML file."));
    return;
  }
  const name = KIND_NAME[kind];
  const data = new Uint8Array(await file.arrayBuffer());
  const reading = setTimeout(() => toast(L(`بنقرا ملف ${name}…`, `Reading the ${name} file…`), 60000), 400);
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
    toast(IMPORT_ERRORS[kind][e.message] || L(`تعذّر فتح ملف ${name}: ${e.message || e}`, `Could not open the ${name} file: ${e.message || e}`), 7000);
    return;
  } finally {
    clearTimeout(reading);
  }
  // The document in the editor stays in the documents list.
  if (!(await leaveDoc())) {
    hideToast();
    return;
  }
  freshDoc();
  // A locked file's text and pictures stay out of the browser's storage.
  state.private = doc.source === "tmo-file" && doc.encrypted;
  state.images.clear();
  for (const img of doc.images) state.images.set(img.name, { data: fromBase64(img.data), width: img.width });
  feedImages();
  const content = JSON.parse(doc.tree);
  state.tree = { blocks: content.blocks || [] };
  state.sources = doc.sources;
  state.page = content.page || null;
  // The answers, notes and attached files go into every save.
  state.kept = doc.kept ? JSON.parse(doc.kept) : null;
  state.attachments = (doc.attachments || []).map((a) => ({ name: a.name, mime: a.mime, description: a.description, data: fromBase64(a.data) }));
  keepExtras();
  // The title field stays empty when the first heading already says it.
  $("title").value = doc.title && doc.title !== firstHeading() ? doc.title : "";
  $("author").value = doc.author;
  $("dir").value = doc.dir;
  const paper = paperFor(doc.page);
  if (paper) {
    $("paper").value = paper;
    // The paper list says the size from now on.
    if (state.page) {
      delete state.page.width;
      delete state.page.height;
    }
  }
  setEditor(state.visual || !markdownKeeps());
  state.dirty = false;
  state.unsaved = false;
  rebuild();
  saveImages();
  const pics = doc.images.length ? L(` ومعاه ${n(doc.images.length)} صورة`, `, with ${n(doc.images.length)} picture${doc.images.length === 1 ? "" : "s"}`) : "";
  let note = "";
  if (doc.source === "tmo-file") {
    if (doc.signatures) {
      const count = doc.signatures === 1 ? "توقيع" : doc.signatures === 2 ? "توقيعين"
        : `${n(doc.signatures)} ${doc.signatures <= 10 ? "توقيعات" : "توقيع"}`;
      note += L(` الملف كان عليه ${count}، والتوقيع مبيتنقلش: أي تعديل بيعمل مستند جديد، ويتوقّع من جديد.`, ` The file had ${n(doc.signatures)} signature${doc.signatures === 1 ? "" : "s"}; signatures do not carry over: any edit makes a new document, to be signed again.`);
    }
    const notes = state.kept && state.kept.annotations ? state.kept.annotations.length : 0;
    if (notes) note += L(" التعليقات اللي على الملف بتفضل معاه، إلا اللي على فقرة تغيّر كلامها.", " The file’s notes stay with it, except those on words you delete.");
    if (doc.encrypted) {
      note += L(" الملف كان مقفول بكلمة سر، فنصه مش هيتحفظ في المتصفح كمسودة: لو قفلت الصفحة من غير ما تنزّله، التعديلات هتضيع. والنسخة اللي هتنزّلها هتبقى مفتوحة إلا لو نزّلتها من «مقفول بكلمة سر».", " The file was locked, so its text is not kept in the browser as a draft: if you close the page without downloading, your edits are lost. The copy you download is unlocked unless you use “Locked copy”.");
    }
    if (!note) note = L(" عدّل اللي تحبه، وبعدين نزّل الملف.", " Edit what you like, then download the file.");
  } else if (doc.source === "tmo") {
    note = doc.answers
      ? L(` الملف ده متصدّر من TMO وجواه الملف الأصلي، فرجع زي ما كان، ومعاه ${doc.answers === 1 ? "إجابة اتكتبت" : doc.answers === 2 ? "إجابتين اتكتبوا" : `${n(doc.answers)} ${doc.answers <= 10 ? "إجابات" : "إجابة"} اتكتبوا`} في الـ PDF بعد التصدير.`, ` This file was exported from TMO and carries the original inside, so it came back as it was, with ${n(doc.answers)} answer${doc.answers === 1 ? "" : "s"} filled into the PDF since then.`)
      : L(" الملف ده متصدّر من TMO وجواه الملف الأصلي، فرجع زي ما كان بالظبط.", " This file was exported from TMO and carries the original inside, so it came back exactly as it was.");
  } else {
    if (doc.missing) {
      note += doc.source === "html"
        ? L(` فيه ${n(doc.missing)} صورة مش جوه الصفحة نفسها (رابطها على النت أو في فولدر جنبها)، فمكانها هيظهر وصفها.`, ` ${n(doc.missing)} picture${doc.missing === 1 ? " is" : "s are"} not inside the page itself (linked on the web or in a folder beside it), so a description shows in ${doc.missing === 1 ? "its" : "their"} place.`)
        : L(` فيه ${n(doc.missing)} صورة بصيغة مش مدعومة، فمكانها هيظهر وصفها.`, ` ${n(doc.missing)} picture${doc.missing === 1 ? " is" : "s are"} in an unsupported format, so a description shows in ${doc.missing === 1 ? "its" : "their"} place.`);
    }
    if (doc.unreadable.length) {
      note += L(` الصفحات دي مقدرناش نقراها: ${doc.unreadable.map(n).join("، ")}.`, ` We could not read these pages: ${doc.unreadable.map(n).join(", ")}.`);
    }
    note += doc.source === "pdf"
      ? L(" اتبنى من صفحات الـ PDF، فراجع العناوين والقوايم والجداول قبل ما تنزّل الملف.", " It was rebuilt from the PDF’s pages, so check the headings, lists and tables before you download.")
      : L(" راجعه وعدّل اللي تحبه، وبعدين نزّل الملف.", " Check it, edit what you like, then download the file.");
  }
  const opened = doc.source === "tmo-file" ? L("اتفتح", "Opened") : L("اتنقل محتوى", "Brought in");
  toast(L(`${opened} «${file.name}»${pics}.${note}`, `${opened} “${file.name}”${pics}.${note}`), doc.source === "tmo" ? 5000 : 8000);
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
    if (!(await leaveDoc())) return;
    newDocument();
    freshDoc();
    fromMarkdown(text);
    setEditor(state.visual);
    state.unsaved = true;
    rebuild();
  } else {
    toast(L("اسحب صورة، أو ملف Word ‎(.docx)‎، أو PDF، أو صفحة HTML، أو ملف Markdown ‎(.md)‎", "Drop a picture, or a Word (.docx), PDF, HTML or Markdown (.md) file"));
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

// Gives a new builder everything the old one had: pictures, fonts, and
// what the opened file had besides its text.
function feedBuilder() {
  feedImages();
  for (const data of (state.fontData || new Map()).values()) state.builder.addFont(data);
  keepExtras();
}

function keepExtras() {
  if (!state.builder) return;
  state.builder.keep(JSON.stringify(state.kept || {}));
  for (const a of state.attachments) state.builder.keepAttachment(a.name, a.mime, a.description || "", a.data);
}

// A name the Markdown can use as is: no spaces or brackets, not taken.
function pictureName(fileName) {
  const dot = fileName.lastIndexOf(".");
  const ext = dot > 0 ? fileName.slice(dot + 1).toLowerCase().replace("jpeg", "jpg") : "png";
  const stem = (dot > 0 ? fileName.slice(0, dot) : fileName)
    .replace(/[\s()<>\[\]\\]+/g, "-").replace(/^-+|-+$/g, "") || L("صورة", "picture");
  let name = `${stem}.${ext}`;
  for (let i = 2; state.images.has(name); i++) name = `${stem}-${i}.${ext}`;
  return name;
}

async function addPictures(files) {
  if (!state.builder) return;
  const added = [];
  for (const file of files) {
    const data = new Uint8Array(await file.arrayBuffer());
    const name = pictureName(file.name || L("صورة.png", "picture.png"));
    if (!state.builder.setImage(name, data, 0)) {
      toast(L(`«${file.name}» مش صورة PNG أو JPEG أو WebP، أو أكبر من المسموح`, `“${file.name}” is not a PNG, JPEG or WebP picture, or it is too large`), 5000);
      continue;
    }
    state.images.set(name, { data, width: 0 });
    added.push(name);
  }
  if (!added.length) return;
  if (state.visual) {
    insertPictures(added);
    saveImages();
    toast(L("اضغط على الصورة علشان تكتب وصفها (ده اللي بيتقري لمكفوفي البصر)، وتغيّر حجمها أو تلفّها أو تحطها أمام النص أو خلفه.", "Click the picture to describe it (this is what screen readers read out), resize or turn it, or put it in front of or behind the text."), 7000);
    return;
  }
  // Each picture becomes its own line, with the description selected so it
  // can be typed over right away.
  // They go after the line the caret is on, never in the middle of it (or
  // over a selection, such as the description of the previous picture).
  const editor = $("src");
  const end = editor.value.indexOf("\n", editor.selectionEnd);
  const lineEnd = end < 0 ? editor.value.length : end;
  editor.setSelectionRange(lineEnd, lineEnd);
  const describe = L("وصف الصورة", "picture description");
  const text = added.map((name) => `![${describe}](${name})`).join("\n\n");
  block(text);
  const at = editor.value.lastIndexOf(`![${describe}](${added[added.length - 1]})`);
  if (at >= 0) editor.setSelectionRange(at + 2, at + 2 + describe.length);
  saveImages();
  toast(L("اكتب وصف للصورة مكان «وصف الصورة»: ده اللي بيتقري لمكفوفي البصر وبيظهر لو الصورة مفتحتش", "Replace “picture description” with what the picture shows: screen readers read it out, and it shows if the picture cannot"), 6000);
}

$("imageFile").addEventListener("change", (e) => {
  const files = [...e.target.files];
  e.target.value = "";
  addPictures(files);
});

// Pasting a picture (a screenshot, say) adds it too.
for (const target of [$("src"), $("wys")]) target.addEventListener("paste", (e) => {
  const files = [...(e.clipboardData?.files || [])].filter(isPicture);
  if (!files.length) return;
  e.preventDefault();
  addPictures(files.map((f, i) => (f.name && f.name !== "image.png")
    ? f : new File([f], L(`صورة-ملصقة-${Date.now()}-${i}.png`, `pasted-picture-${Date.now()}-${i}.png`), { type: f.type })));
});

// Images and attached files are kept with the draft in IndexedDB (they
// are too big for localStorage). Only the pictures the text still uses are
// saved.
const ATTACHMENT = "\u0001attachment:";
const DB = { name: "tmo-create", store: "images" };

function openDb() {
  return new Promise((resolve, reject) => {
    const req = indexedDB.open(DB.name, 1);
    req.onupgradeneeded = () => req.result.createObjectStore(DB.store);
    req.onsuccess = () => resolve(req.result);
    req.onerror = () => reject(req.error);
  });
}

/** The names of the pictures the text uses. */
function usedImages() {
  const used = new Set(state.sources);
  if (state.visual) wys.querySelectorAll("img[data-src]").forEach((i) => used.add(i.dataset.src));
  else {
    const text = $("src").value;
    for (const name of state.images.keys()) if (text.includes(`(${name})`) || text.includes(`(<${name}>)`)) used.add(name);
  }
  return used;
}

async function saveImages() {
  if (state.private) return;
  try {
    const used = usedImages();
    const db = await openDb();
    const tx = db.transaction(DB.store, "readwrite");
    const store = tx.objectStore(DB.store);
    store.clear();
    for (const [name, img] of state.images) if (used.has(name)) store.put(img, name);
    state.attachments.forEach((a, i) => store.put(a, `${ATTACHMENT}${i}`));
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
  if (document.visibilityState !== "hidden") return;
  if (state.timer) rebuild();
  saveImages();
  snapshot();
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
    const files = [];
    keys.forEach((k, i) => {
      if (String(k).startsWith(ATTACHMENT)) files[+k.slice(ATTACHMENT.length)] = values[i];
      else state.images.set(k, values[i]);
    });
    // Attached files belong to the draft's document only.
    if (state.kept || files.length) state.attachments = files.filter(Boolean);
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
  bold: () => wrap("**", "**", L("نص عريض", "bold text")),
  ul: () => prefixLines("- "),
  ol: () => prefixLines((i) => `${i + 1}. `),
  quote: () => prefixLines("> "),
  code: () => block(L("```\nكود هنا\n```", "```\ncode here\n```")),
  table: () => block(L("| العمود الأول | العمود الثاني |\n|---|---|\n| خانة | خانة |", "| First column | Second column |\n|---|---|\n| Cell | Cell |")),
  link: () => wrap("[", "](https://)", L("نص الرابط", "link text")),
  image: () => $("imageFile").click(),
};

// ------------------------------------------------------------ visual editor

const EDITOR_KEY = "tmo-studio-editor";
const wys = $("wys");
// Undo and redo of everything done on the page (history.js).
const undoLog = makeHistory(wys, afterRestore);
let caret = null; // the last place the caret was in the visual editor

document.addEventListener("selectionchange", () => {
  const sel = getSelection();
  if (sel.rangeCount && wys.contains(sel.anchorNode)) caret = sel.getRangeAt(0).cloneRange();
});

const PICTURE_TYPES = { png: "image/png", jpg: "image/jpeg", jpeg: "image/jpeg", webp: "image/webp" };

// A URL to show the picture called `name`, or null when there is none.
function pictureUrl(name) {
  const img = state.images.get(name);
  if (!img) return null;
  const seen = state.shown.get(name);
  if (seen && seen.data === img.data) return seen.url;
  if (seen) URL.revokeObjectURL(seen.url);
  const type = PICTURE_TYPES[name.split(".").pop().toLowerCase()] || "image/png";
  const url = URL.createObjectURL(new Blob([img.data], { type }));
  state.shown.set(name, { data: img.data, url });
  return url;
}

const NO_PICTURE = "data:image/svg+xml;utf8," + encodeURIComponent('<svg xmlns="http://www.w3.org/2000/svg" width="120" height="60"><rect width="120" height="60" fill="#e8edf2"/></svg>');

// The editor's direction: the one chosen, or with "Automatic" the
// direction of the document's first letter (the interface's when empty),
// the same rule the pages are laid out by.
function setEditorDir() {
  const d = $("dir").value;
  const first = d === "auto" && wys.textContent.match(/[A-Za-z֐-ࣿ]/);
  const rtl = d === "auto" ? (first ? !/[A-Za-z]/.test(first[0]) : !EN) : d === "rtl";
  wys.dir = rtl ? "rtl" : "ltr";
  wys.lang = rtl ? "ar" : "en";
}

// Shows the document on the page.
function renderVisual() {
  const picture = (i) => {
    const name = state.sources[i - 1];
    return name ? { url: pictureUrl(name) || NO_PICTURE, name } : null;
  };
  treeToDom(state.tree, wys, picture, state.store);
  setEditorDir();
  caret = null;
  tidyNotes(true);
  undoLog.reset();
}

// Shows the document as Markdown.
function renderMarkdown() {
  $("src").value = treeToMarkdown(JSON.stringify(state.tree), JSON.stringify(state.sources));
}

function setEditor(visual) {
  // What was typed so far goes into the tree before the other view shows it.
  if (state.dirty && state.tree) {
    readEditor();
    state.dirty = false;
  }
  state.visual = visual;
  if (state.tree) {
    if (visual) renderVisual();
    else renderMarkdown();
  }
  wys.hidden = !visual;
  // The Markdown help is for Markdown.
  document.querySelector(".fmt .help").hidden = visual;
  $("src").hidden = visual;
  $("editVisual").setAttribute("aria-pressed", String(visual));
  $("editMd").setAttribute("aria-pressed", String(!visual));
  try {
    localStorage.setItem(EDITOR_KEY, visual ? "visual" : "md");
  } catch {
    // Private mode: the choice lasts for this page only.
  }
}
$("editVisual").addEventListener("click", () => {
  if (!state.visual) {
    setEditor(true);
    wys.focus();
  }
});
$("editMd").addEventListener("click", () => {
  if (state.visual) {
    if (state.dirty) {
      readEditor();
      state.dirty = false;
    }
    if (!markdownKeeps() && !confirm(L("صيغة Markdown مش بتشيل كل حاجة في المستند ده (زي الخطوط والمسافات والخانات المدموجة والأجزاء الثابتة والتعليقات). تقدر تشوفه بيها، بس لو كتبت فيها الحاجات دي هتضيع.\n\nنكمّل؟", "Markdown cannot hold everything in this document (such as fonts, spacing, merged cells, fixed parts and notes). You can look at it that way, but if you type in Markdown, those things will be lost.\n\nContinue?"))) return;
    setEditor(false);
    $("src").focus();
  }
});
$("dir").addEventListener("change", () => {
  setEditorDir();
});

// A locked block says what it is.
wys.addEventListener("dblclick", async (e) => {
  const ref = e.target.closest?.("sup.note-ref");
  const box = ref ? wys.querySelector(`:scope > [data-locked="${CSS.escape(noteOf(ref) || "")}"]`) : e.target.closest?.("[data-locked]");
  if (!box) return;
  e.preventDefault();
  if (await editBlock(box)) return;
  toast(L("الجزء ده بيفضل زي ما هو في الملف. تقدر تمسحه، أو تكتب قبله وبعده.", "This part stays as it is in the file. You can delete it, or write before and after it."), 4000);
});

// Pasting text keeps the words and drops the look it came with.
wys.addEventListener("paste", (e) => {
  if ([...(e.clipboardData?.files || [])].some(isPicture)) return;
  const text = e.clipboardData?.getData("text/plain");
  if (text == null) return;
  e.preventDefault();
  document.execCommand("insertText", false, text);
});

function refocus() {
  // A selection that is still in the page stays; the last one is only for
  // when focus went elsewhere (a menu, a dialog) and took it away.
  const now = getSelection();
  const inside = now.rangeCount && wys.contains(now.anchorNode);
  wys.focus();
  if (!inside && caret) {
    const sel = getSelection();
    sel.removeAllRanges();
    sel.addRange(caret);
  }
}

function insertPictures(names) {
  refocus();
  undoLog.record();
  for (const name of names) {
    const url = pictureUrl(name);
    const img = document.createElement("img");
    img.alt = L("وصف الصورة", "picture description");
    img.dataset.src = name;
    img.src = url;
    const p = document.createElement("p");
    p.append(img);
    // After the block the caret is in, never inside a list or a table.
    let at = caret ? caret.startContainer : null;
    while (at && at.parentNode !== wys) at = at.parentNode;
    if (at) at.after(p);
    else wys.append(p);
    caret = null;
  }
  wys.dispatchEvent(new Event("input"));
}

function setBlock(tag) {
  refocus();
  const current = document.queryCommandValue("formatBlock").toLowerCase().replace(/[<>]/g, "");
  document.execCommand("formatBlock", false, current === tag ? "p" : tag);
  wys.dispatchEvent(new Event("input"));
}

function command(name, value) {
  refocus();
  undoLog.record();
  document.execCommand(name, false, value);
  wys.dispatchEvent(new Event("input"));
}

const VISUAL_FORMATS = {
  h1: () => setBlock("h1"),
  h2: () => setBlock("h2"),
  bold: () => command("bold"),
  ul: () => command("insertUnorderedList"),
  ol: () => command("insertOrderedList"),
  quote: () => setBlock("blockquote"),
  code: () => setBlock("pre"),
  table: () =>
    command(
      "insertHTML",
      L("<table><thead><tr><th>العمود الأول</th><th>العمود الثاني</th></tr></thead><tbody><tr><td>خانة</td><td>خانة</td></tr></tbody></table><p><br></p>", "<table><thead><tr><th>First column</th><th>Second column</th></tr></thead><tbody><tr><td>Cell</td><td>Cell</td></tr></tbody></table><p><br></p>"),
    ),
  link: () => {
    refocus();
    const sel = getSelection();
    const url = prompt(L("عنوان الرابط (https://…)", "Link address (https://…)"), "https://");
    if (!url) return;
    if (!/^(https?:\/\/|mailto:|#)/i.test(url.trim())) {
      toast(L("الرابط لازم يبدأ بـ https:// أو http:// أو mailto:", "A link must start with https://, http:// or mailto:"), 4000);
      return;
    }
    if (sel.isCollapsed) command("insertHTML", `<a href="${url.trim().replace(/"/g, "%22")}">${url.trim().replace(/</g, "&lt;")}</a>`);
    else command("createLink", url.trim());
  },
  image: () => $("imageFile").click(),
};
try {
  document.execCommand("defaultParagraphSeparator", false, "p");
} catch {
  // Older browsers keep their own separator; the serializer copes with both.
}

// ------------------------------------------------------------ ribbon
//
// The buttons do the same things in both ways of writing: in the visual
// editor they style what is selected; in Markdown mode they write the small
// tags for you. Nobody types a tag.

const PALETTE = ["#000000", "#444444", "#888888", "#C62828", "#EF6C00", "#F9A825", "#2E7D32", "#00838F", "#1565C0", "#6A1B9A", "#AD1457", "#023A46"];
const SHADES = ["#FFF59D", "#C8E6C9", "#BBDEFB", "#F8BBD0", "#FFE0B2", "#E0E0E0"];
const ribbon = document.querySelector(".fmt");
const pop = $("pop");
let lastColor = "#C62828";
let lastShade = "#FFF59D";
let pendingSize = 0;

// Pressing a button must not take the selection away from the text.
ribbon.addEventListener("mousedown", (e) => {
  if (e.target.closest("button")) e.preventDefault();
});

// Text typed straight into an empty page has no paragraph around it: give it one.
function wrapLooseRuns() {
  const sel = getSelection();
  const keep = sel.rangeCount ? [sel.anchorNode, sel.anchorOffset, sel.focusNode, sel.focusOffset] : null;
  let run = [];
  const close = () => {
    if (run.length) {
      const p = document.createElement("p");
      run[0].before(p);
      p.append(...run);
    }
    run = [];
  };
  for (const n of [...wys.childNodes]) {
    const inline = n.nodeType === 3 || (n.nodeType === 1 && !/^(P|DIV|H[1-6]|UL|OL|BLOCKQUOTE|PRE|TABLE|HR)$/.test(n.tagName));
    if (inline && !(n.nodeType === 3 && !n.nodeValue.trim() && !run.length)) run.push(n);
    else close();
  }
  close();
  if (keep && keep[0]) sel.setBaseAndExtent(...keep);
}

// A list the browser put inside a paragraph moves out, taking the paragraph's look.
function fixNesting() {
  const bad = [...wys.querySelectorAll("p > ul, p > ol, p > table, p > blockquote")];
  if (!bad.length) return;
  const sel = getSelection();
  const keep = sel.rangeCount ? [sel.anchorNode, sel.anchorOffset, sel.focusNode, sel.focusOffset] : null;
  for (const child of bad) {
    const p = child.parentNode;
    if (!p || p.parentNode !== wys) continue;
    if (!child.getAttribute("style") && p.getAttribute("style")) child.setAttribute("style", p.getAttribute("style"));
    p.replaceWith(...p.childNodes);
  }
  if (keep && keep[0]) sel.setBaseAndExtent(...keep);
}

// An emptied page keeps one paragraph to type in.
function keepOneParagraph() {
  // Block by block, so a long document stops at its first words.
  for (const b of wys.childNodes) if (b.textContent.trim() || (b.nodeType === 1 && (b.matches("img,table,hr,.raw,li") || b.querySelector("img,table,hr,.raw,li")))) return;
  wys.innerHTML = "<p><br></p>";
  const r = document.createRange();
  r.setStart(wys.firstChild, 0);
  r.collapse(true);
  const sel = getSelection();
  sel.removeAllRanges();
  sel.addRange(r);
}

// The top-level blocks the selection touches.
function selectedBlocks() {
  refocus();
  wrapLooseRuns();
  const sel = getSelection();
  if (!sel.rangeCount) return [];
  const r = sel.getRangeAt(0);
  const hit = [...wys.children].filter((c) => !c.classList.contains("raw") && r.intersectsNode(c));
  if (hit.length) return hit;
  let at = r.startContainer;
  while (at && at.parentNode !== wys) at = at.parentNode;
  return at && at.nodeType === 1 ? [at] : [];
}

function styleBlocks(prop, value) {
  undoLog.record();
  const list = selectedBlocks();
  for (const b of list) {
    b.style[prop] = value;
    if (!b.getAttribute("style")) b.removeAttribute("style");
  }
  wys.dispatchEvent(new Event("input"));
  updateRibbon();
}

// The Markdown paragraph around the caret: wrapped in a <div style> that is
// written, changed or removed.
function mdBlockStyle(prop, value) {
  const v = src.value;
  let from = v.lastIndexOf("\n\n", src.selectionStart - 1);
  from = from < 0 ? 0 : from + 2;
  let to = v.indexOf("\n\n", src.selectionEnd);
  if (to < 0) to = v.length;
  const text = v.slice(from, to);
  const chunkBefore = () => {
    if (from < 2) return null;
    const start = v.lastIndexOf("\n\n", from - 3);
    return { start: start < 0 ? 0 : start + 2, text: v.slice(start < 0 ? 0 : start + 2, from - 2) };
  };
  const chunkAfter = () => {
    const start = to + 2;
    if (start > v.length) return null;
    const end = v.indexOf("\n\n", start);
    return { end: end < 0 ? v.length : end, text: v.slice(start, end < 0 ? v.length : end) };
  };
  const before = chunkBefore();
  const after = chunkAfter();
  const open = before && /^<div style="([^"]*)">$/.exec(before.text);
  let replacement;
  let range;
  if (open && after && after.text.trim() === "</div>") {
    const decl = Object.fromEntries(open[1].split(";").filter(Boolean).map((d) => d.split(/:(.*)/s).slice(0, 2).map((x) => x.trim())));
    if (value) decl[prop] = value;
    else delete decl[prop];
    const css = Object.entries(decl).map(([k, x]) => `${k}:${x}`).join(";");
    replacement = css ? `<div style="${css}">\n\n${text}\n\n</div>` : text;
    range = [before.start, after.end];
  } else if (value) {
    replacement = `<div style="${prop}:${value}">\n\n${text}\n\n</div>`;
    range = [from, to];
  } else return;
  src.focus();
  src.setRangeText(replacement, range[0], range[1], "end");
  // The caret stays in the paragraph, so the next button press finds it.
  const inner = range[0] + replacement.indexOf(text);
  src.setSelectionRange(inner, inner + text.length);
  schedule();
}

const ALIGN_VALUES = { alignStart: "start", alignCenter: "center", alignEnd: "end", alignJustify: "justify" };

function applyColor(kind, value) {
  refocus();
  document.execCommand("styleWithCSS", false, true);
  document.execCommand(kind === "color" ? "foreColor" : "hiliteColor", false, value);
  document.execCommand("styleWithCSS", false, false);
  wys.dispatchEvent(new Event("input"));
}

function applySize(pt) {
  refocus();
  if (!pt) return;
  // The browser fires "input" inside execCommand, so the size is known first.
  const caretOnly = getSelection().isCollapsed;
  pendingSize = pt;
  document.execCommand("fontSize", false, "7");
  fixSizes(pt);
  if (!caretOnly) pendingSize = 0;
  wys.dispatchEvent(new Event("input"));
}

// Turns the <font size=7> the browser makes into a span with a real size.
function fixSizes(pt) {
  for (const f of wys.querySelectorAll("font[size]")) {
    const span = document.createElement("span");
    span.style.fontSize = `${pt || pendingSize || 12}pt`;
    span.append(...f.childNodes);
    span.querySelectorAll("[style]").forEach((x) => (x.style.fontSize = ""));
    f.replaceWith(span);
  }
}

// Font family: of the selected text, or of the paragraph the caret is in.
function applyFont(family) {
  refocus();
  if (getSelection().isCollapsed) styleBlocks("fontFamily", `"${family}"`);
  else {
    document.execCommand("styleWithCSS", false, true);
    document.execCommand("fontName", false, family);
    document.execCommand("styleWithCSS", false, false);
    wys.dispatchEvent(new Event("input"));
  }
  if (FONT_FILES[family]) loadFont(family).then(() => schedule(false));
}

// The paragraph's indent, in steps of half an inch.
function indent(step) {
  undoLog.record();
  for (const b of selectedBlocks()) {
    const now = parseFloat(b.style.marginInlineStart) || 0;
    const next = Math.max(0, Math.min(360, Math.round((now + step) / 36) * 36));
    b.style.marginInlineStart = next ? `${next}pt` : "";
    if (!b.getAttribute("style")) b.removeAttribute("style");
  }
  wys.dispatchEvent(new Event("input"));
}

// A page break after the paragraph the caret is in.
function insertPageBreak() {
  refocus();
  undoLog.record();
  const box = lockedNode({ type: "page_break", id: `pb${Date.now().toString(36)}` }, state.store);
  let at = getSelection().rangeCount ? getSelection().getRangeAt(0).startContainer : null;
  while (at && at.parentNode !== wys) at = at.parentNode;
  if (at) at.after(box);
  else wys.append(box);
  if (!box.nextSibling) {
    const p = document.createElement("p");
    p.append(document.createElement("br"));
    box.after(p);
  }
  const r = document.createRange();
  r.setStart(box.nextSibling, 0);
  r.collapse(true);
  getSelection().removeAllRanges();
  getSelection().addRange(r);
  wys.dispatchEvent(new Event("input"));
}

function insertTable(rows, cols) {
  const cell = (tag) => `<${tag}>${tag === "th" ? L("العنوان", "Heading") : L("خانة", "Cell")}</${tag}>`;
  const row = (tag) => `<tr>${Array.from({ length: cols }, () => cell(tag)).join("")}</tr>`;
  command("insertHTML", `<table><thead>${row("th")}</thead><tbody>${Array.from({ length: rows - 1 }, () => row("td")).join("")}</tbody></table><p><br></p>`);
}

function mdTable(rows, cols) {
  const line = (t) => `| ${Array.from({ length: cols }, () => t).join(" | ")} |`;
  block([line(L("العنوان", "Heading")), `|${"---|".repeat(cols)}`, ...Array.from({ length: rows - 1 }, () => line(L("خانة", "Cell")))].join("\n"));
}

function wrapSpan(css, placeholder) {
  wrap(`<span style="${css}">`, "</span>", placeholder);
}

Object.assign(VISUAL_FORMATS, {
  italic: () => command("italic"),
  underline: () => command("underline"),
  strike: () => command("strikeThrough"),
  sup: () => command("superscript"),
  sub: () => command("subscript"),
  hr: () => command("insertHorizontalRule"),
  undo: () => undoLog.undo(),
  redo: () => undoLog.redo(),
  clear: () => {
    command("removeFormat");
    for (const b of selectedBlocks()) b.removeAttribute("style");
    wys.dispatchEvent(new Event("input"));
  },
  color: (value) => {
    lastColor = value;
    $("colorSwatch").style.setProperty("--sw", value);
    applyColor("color", value);
  },
  highlight: (value) => {
    if (value !== "transparent") lastShade = value;
    $("highlightSwatch").style.setProperty("--sw", value === "transparent" ? "#FFF59D" : value);
    applyColor("highlight", value);
  },
  size: (pt) => applySize(pt),
  line: (v) => styleBlocks("lineHeight", v === "1" ? "" : v),
  blockType: (tag) => {
    refocus();
    wrapLooseRuns();
    document.execCommand("formatBlock", false, tag);
    wys.dispatchEvent(new Event("input"));
    updateRibbon();
  },
  table: (rows, cols) => insertTable(rows, cols),
  font: (family) => applyFont(family),
  indentMore: () => indent(36),
  indentLess: () => indent(-36),
  pageBreak: () => insertPageBreak(),
});
for (const [name, v] of Object.entries(ALIGN_VALUES)) VISUAL_FORMATS[name] = () => styleBlocks("textAlign", v === "start" ? "" : v);

Object.assign(FORMATS, {
  italic: () => wrap("*", "*", L("نص مائل", "italic text")),
  underline: () => wrap("<u>", "</u>", L("نص مسطّر", "underlined text")),
  strike: () => wrap("~~", "~~", L("نص مشطوب", "struck-out text")),
  sup: () => wrap("<sup>", "</sup>", "2"),
  sub: () => wrap("<sub>", "</sub>", "2"),
  hr: () => block("---"),
  undo: () => {
    src.focus();
    document.execCommand("undo");
  },
  redo: () => {
    src.focus();
    document.execCommand("redo");
  },
  clear: () => {
    // The tags around the selection, if it is just a tagged piece of text.
    const sel = src.value.slice(src.selectionStart, src.selectionEnd);
    const plain = sel.replace(/<\/?(span|u|mark|sup|sub)(\s[^<>]*)?>/gi, "").replace(/(\*\*|~~|\*)/g, "");
    if (sel) replaceSelection(plain);
  },
  color: (value) => {
    lastColor = value;
    $("colorSwatch").style.setProperty("--sw", value);
    wrapSpan(`color:${value}`, L("نص ملوّن", "coloured text"));
  },
  highlight: (value) => {
    if (value !== "transparent") lastShade = value;
    $("highlightSwatch").style.setProperty("--sw", value === "transparent" ? "#FFF59D" : value);
    if (value !== "transparent") wrapSpan(`background-color:${value}`, L("نص مميّز", "highlighted text"));
  },
  size: (pt) => pt && wrapSpan(`font-size:${pt}pt`, L("نص", "text")),
  line: (v) => mdBlockStyle("line-height", v === "1" ? "" : v),
  blockType: (tag) => {
    const marks = { p: "", h1: "# ", h2: "## ", h3: "### ", blockquote: "> " };
    if (tag === "pre") FORMATS.code();
    else prefixLines(marks[tag] ?? "");
  },
  table: (rows, cols) => mdTable(rows, cols),
  font: (family) => {
    wrapSpan(`font-family:${family}`, L("نص", "text"));
    if (FONT_FILES[family]) loadFont(family).then(() => schedule(false));
  },
});
// What only the page can do.
for (const name of ["indentMore", "indentLess", "pageBreak", "spacing"]) {
  FORMATS[name] = () => toast(L("الزرار ده بيشتغل في الكتابة المرئية: دوس «مرئي»", "This button works in visual writing: press “Visual”"), 4000);
}
for (const [name, v] of Object.entries(ALIGN_VALUES)) FORMATS[name] = () => mdBlockStyle("text-align", v === "start" ? "" : v);

// -- popovers: colours and the table size

function openPop(button, fill) {
  pop.textContent = "";
  fill(pop);
  pop.hidden = false;
  const r = button.getBoundingClientRect();
  const w = pop.offsetWidth;
  pop.style.top = `${r.bottom + 6}px`;
  pop.style.left = `${Math.max(8, Math.min(innerWidth - w - 8, r.left + r.width / 2 - w / 2))}px`;
}
const closePop = () => (pop.hidden = true);
document.addEventListener("mousedown", (e) => {
  if (!pop.hidden && !e.target.closest("#pop, [data-fmt='color'], [data-fmt='highlight'], [data-fmt='table'], [data-fmt='spacing']")) closePop();
});
window.addEventListener("keydown", (e) => e.key === "Escape" && closePop());

function colorPop(kind, button) {
  const shades = kind === "highlight";
  openPop(button, (box) => {
    const grid = document.createElement("div");
    grid.className = "colors";
    for (const c of shades ? SHADES : PALETTE) {
      const b = document.createElement("button");
      b.type = "button";
      b.style.setProperty("--c", c);
      b.title = c;
      b.setAttribute("aria-label", c);
      b.addEventListener("click", () => {
        closePop();
        (state.visual ? VISUAL_FORMATS : FORMATS)[kind](c);
      });
      grid.append(b);
    }
    const row = document.createElement("div");
    row.className = "row";
    const pick = document.createElement("input");
    pick.type = "color";
    pick.value = shades ? lastShade : lastColor;
    pick.setAttribute("aria-label", L("لون آخر", "Another colour"));
    pick.addEventListener("change", () => {
      closePop();
      (state.visual ? VISUAL_FORMATS : FORMATS)[kind](pick.value.toUpperCase());
    });
    row.append(pick, Object.assign(document.createElement("span"), { textContent: L("لون آخر", "Another colour") }));
    if (shades) {
      const none = Object.assign(document.createElement("button"), { type: "button", textContent: L("بدون تمييز", "No highlight") });
      none.addEventListener("click", () => {
        closePop();
        (state.visual ? VISUAL_FORMATS : FORMATS).highlight("transparent");
      });
      row.append(none);
    }
    box.append(grid, row);
  });
}

// Space before and after the paragraph, and the first line's indent, in pt.
function spacingPop(button) {
  const blocks = selectedBlocks();
  const first = blocks[0];
  openPop(button, (box) => {
    const form = document.createElement("form");
    form.className = "spacing";
    const field = (label, prop) => {
      const l = document.createElement("label");
      const input = Object.assign(document.createElement("input"), { type: "number", min: prop === "textIndent" ? -72 : 0, max: 144, step: 1, inputMode: "numeric" });
      input.value = first ? Math.round(parseFloat(first.style[prop]) || 0) : 0;
      input.dataset.prop = prop;
      l.append(label, input, Object.assign(document.createElement("span"), { textContent: L("نقطة", "pt") }));
      form.append(l);
    };
    field(L("قبل الفقرة", "Before the paragraph"), "marginTop");
    field(L("بعد الفقرة", "After the paragraph"), "marginBottom");
    field(L("بداية السطر الأول", "First-line indent"), "textIndent");
    const go = Object.assign(document.createElement("button"), { type: "submit", className: "primary small", textContent: L("تطبيق", "Apply") });
    form.append(go);
    form.addEventListener("submit", (e) => {
      e.preventDefault();
      for (const b of blocks) {
        for (const input of form.querySelectorAll("input")) {
          const v = Math.max(+input.min, Math.min(+input.max, Math.round(+input.value || 0)));
          b.style[input.dataset.prop] = v ? `${v}pt` : "";
        }
        if (!b.getAttribute("style")) b.removeAttribute("style");
      }
      closePop();
      wys.dispatchEvent(new Event("input"));
      refocus();
    });
    box.append(form);
  });
}

function tablePop(button) {
  openPop(button, (box) => {
    const grid = document.createElement("div");
    grid.className = "grid";
    const label = Object.assign(document.createElement("div"), { className: "size-label", textContent: L("اختر حجم الجدول", "Choose the table size") });
    const cells = [];
    for (let r = 1; r <= 6; r++)
      for (let c = 1; c <= 8; c++) {
        const i = document.createElement("i");
        i.dataset.r = r;
        i.dataset.c = c;
        cells.push(i);
        grid.append(i);
      }
    const mark = (r, c) => {
      cells.forEach((i) => i.classList.toggle("on", +i.dataset.r <= r && +i.dataset.c <= c));
      label.textContent = r ? L(`${c} أعمدة × ${r} صفوف`, `${c} columns × ${r} rows`) : L("اختر حجم الجدول", "Choose the table size");
    };
    grid.addEventListener("mouseover", (e) => e.target.dataset.r && mark(+e.target.dataset.r, +e.target.dataset.c));
    grid.addEventListener("click", (e) => {
      if (!e.target.dataset.r) return;
      closePop();
      (state.visual ? VISUAL_FORMATS : FORMATS).table(+e.target.dataset.r, +e.target.dataset.c);
    });
    box.append(grid, label);
  });
}

// -- wiring

ribbon.querySelectorAll("button[data-fmt]").forEach((b) =>
  b.addEventListener("click", () => {
    const name = b.dataset.fmt;
    if (name === "color" || name === "highlight") return pop.hidden || pop.dataset.for !== name ? ((pop.dataset.for = name), colorPop(name, b)) : closePop();
    if (name === "table") return pop.hidden || pop.dataset.for !== name ? ((pop.dataset.for = name), tablePop(b)) : closePop();
    if (name === "spacing" && state.visual) return pop.hidden || pop.dataset.for !== name ? ((pop.dataset.for = name), spacingPop(b)) : closePop();
    if (name === "pageSetup") return openSetup();
    if (name === "insert") return openMenu(b, insertMenu);
    if (name === "find") return findBar.hidden ? openFind() : closeFind();
    closePop();
    const run = (state.visual ? VISUAL_FORMATS : FORMATS)[name];
    if (run) run();
    updateRibbon();
  }));
ribbon.querySelectorAll("select[data-cmd-select]").forEach((sel) =>
  sel.addEventListener("change", () => {
    const run = (state.visual ? VISUAL_FORMATS : FORMATS)[sel.dataset.cmdSelect];
    const value = sel.dataset.cmdSelect === "size" ? +sel.value : sel.value;
    if (!value && value !== 0) return;
    if (run) run(value);
    if (state.visual) refocus();
    else src.focus();
  }));

// What is selected shows on the ribbon, as in a word processor.
function updateRibbon() {
  if (!state.visual) {
    ribbon.querySelectorAll("button[aria-pressed]:not(#editVisual):not(#editMd)").forEach((b) => b.setAttribute("aria-pressed", "false"));
    return;
  }
  const sel = getSelection();
  if (!sel.rangeCount || !wys.contains(sel.anchorNode)) return;
  const state1 = (cmd) => {
    try {
      return document.queryCommandState(cmd);
    } catch {
      return false;
    }
  };
  const pressed = { bold: "bold", italic: "italic", underline: "underline", strike: "strikeThrough", sup: "superscript", sub: "subscript", ul: "insertUnorderedList", ol: "insertOrderedList" };
  for (const [name, cmd] of Object.entries(pressed)) ribbon.querySelector(`[data-fmt="${name}"]`).setAttribute("aria-pressed", String(state1(cmd)));
  const node = sel.anchorNode.nodeType === 1 ? sel.anchorNode : sel.anchorNode.parentElement;
  let top = node;
  while (top && top.parentNode !== wys) top = top.parentNode;
  if (top && top.nodeType === 1) {
    const cs = getComputedStyle(top);
    let a = cs.textAlign;
    if (a === "left" || a === "right") a = (cs.direction === "rtl") === (a === "right") ? "start" : "end";
    if (a === "-webkit-center") a = "center";
    for (const [name, v] of Object.entries(ALIGN_VALUES)) ribbon.querySelector(`[data-fmt="${name}"]`).setAttribute("aria-pressed", String(a === v));
    const tag = top.tagName.toLowerCase();
    $("blockType").value = ["p", "h1", "h2", "h3", "blockquote", "pre"].includes(tag) ? tag : "p";
    $("lineSpacing").value = top.style.lineHeight && [...$("lineSpacing").options].some((o) => o.value === top.style.lineHeight) ? top.style.lineHeight : "";
  }
  if (node) {
    const fam = getComputedStyle(node).fontFamily.split(",")[0].trim().replace(/^["']|["']$/g, "");
    $("fontFamily").value = [...$("fontFamily").options].some((o) => o.value === fam) ? fam : DEFAULT_FAMILY;
    const pt = Math.round(parseFloat(getComputedStyle(node).fontSize) * 0.75);
    $("fontSize").value = [...$("fontSize").options].some((o) => o.value === String(pt)) ? String(pt) : "";
  }
}
document.addEventListener("selectionchange", updateRibbon);

// Keyboard: the shortcuts a word processor has.
wys.addEventListener("keydown", (e) => {
  if (!(e.ctrlKey || e.metaKey) || e.altKey) return;
  const k = e.key.toLowerCase();

  const map = { e: "alignCenter", j: "alignJustify" };
  if (map[k]) {
    e.preventDefault();
    VISUAL_FORMATS[map[k]]();
  }
});
wys.addEventListener("input", () => {
  if (wys.querySelector("font[size]")) fixSizes(pendingSize);
  fixNesting();
  keepOneParagraph();
  undoLog.soon();
});
// Undo from the browser's own menu goes through the same history.
wys.addEventListener("beforeinput", (e) => {
  if (e.inputType === "historyUndo" || e.inputType === "historyRedo") {
    e.preventDefault();
    if (e.inputType === "historyUndo") undoLog.undo();
    else undoLog.redo();
  }
});

// ---------------------------------------------------------------- input

for (const id of ["src", "title", "author"]) $(id).addEventListener("input", () => schedule());
$("wys").addEventListener("input", () => schedule());
$("paper").addEventListener("change", () => {
  // The paper list decides the size.
  if (state.page) {
    delete state.page.width;
    delete state.page.height;
  }
  state.unsaved = true;
  rebuild();
});
$("dir").addEventListener("change", () => {
  state.unsaved = true;
  rebuild();
});

window.addEventListener("keydown", (e) => {
  const mod = e.ctrlKey || e.metaKey;
  if (mod && e.key === "s") {
    e.preventDefault();
    $("saveBtn").click();
  } else if (mod && e.key === "b" && document.activeElement === src && !state.visual) {
    e.preventDefault();
    FORMATS.bold();
  }
});

function setMode(mode) {
  $("studio").dataset.mode = mode;
  $("modeWrite").setAttribute("aria-selected", String(mode === "write"));
  $("modePreview").setAttribute("aria-selected", String(mode === "preview"));
}
// On a phone the file's settings and exports are behind one button.
function setMenu(open) {
  document.body.classList.toggle("menu-open", open);
  $("moreBtn").setAttribute("aria-expanded", String(open));
}
$("moreBtn").addEventListener("click", () => setMenu(!document.body.classList.contains("menu-open")));
for (const id of ["modeWrite", "modePreview", "wys", "src"]) $(id).addEventListener("focus", () => setMenu(false));
$("modeWrite").addEventListener("click", () => setMenu(false));
$("modePreview").addEventListener("click", () => setMenu(false));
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

// Text from a locked file lives only in this page: say so before it is lost.
window.addEventListener("beforeunload", (e) => {
  if (state.private && state.unsaved) e.preventDefault();
});

// ------------------------------------------------------------ pictures
//
// Clicking a picture on the page picks it: handles to resize and turn it,
// and a panel for its size, turn, place (with the text, in front of it or
// behind it), description and caption. A picture in front of or behind the
// text is moved by dragging it on the pages next to the editor.

let picked = null;
const frame = document.createElement("div");
frame.className = "pic-frame";
frame.hidden = true;
frame.innerHTML = '<i data-h="nw"></i><i data-h="ne"></i><i data-h="sw"></i><i data-h="se"></i><b data-h="turn"></b>';
  frame.querySelector("b").title = L("لف الصورة", "Turn the picture");
document.body.append(frame);

// Lengths in the editor: a CSS pixel is 3/4 pt, 75 tu.
const TU_PER_PX = 75;

/** The document's body width and margins on the first page, in tu, and
 *  whether its lines start on the right. */
function bodyBox() {
  const paper = $("paper").value;
  const sizes = { a3: [84189, 119055], a4: [59528, 84189], a5: [41953, 59528], b5: [49890, 70866], letter: [61200, 79200], legal: [61200, 100800] };
  let [w, h] = sizes[paper.replace("-landscape", "")] || sizes.a4;
  if (paper.endsWith("-landscape")) [w, h] = [h, w];
  const base = /^(a5|b5)/.test(paper) ? 4252 : 5669;
  const m = (state.page && state.page.margins) || { top: base, bottom: base, start: base, end: base };
  const dir = $("dir").value;
  const firstText = (state.tree.blocks.find((b) => b.content && b.content.length) || { content: [] }).content.map((x) => x.text).join("");
  const rtl = dir === "rtl" || (dir === "auto" && /[\u0590-\u08FF]/.test(firstText.match(/[A-Za-z\u0590-\u08FF]/)?.[0] || "ا"));
  return { width: w - m.start - m.end, left: rtl ? m.end : m.start, top: m.top, rtl };
}

function pick(img) {
  if (picked && picked !== img) picked.classList.remove("picked");
  picked = img;
  if (!img) {
    frame.hidden = true;
    showBar();
    return;
  }
  img.classList.add("picked");
  placeFrame();
  frame.hidden = false;
  showBar();
}

function placeFrame() {
  if (!picked || !wys.contains(picked)) return pick(null);
  const r = picked.getBoundingClientRect();
  Object.assign(frame.style, { left: `${r.left}px`, top: `${r.top}px`, width: `${r.width}px`, height: `${r.height}px` });
  const out = r.bottom < wys.getBoundingClientRect().top || r.top > wys.getBoundingClientRect().bottom;
  frame.style.visibility = out ? "hidden" : "";
}
wys.addEventListener("scroll", placeFrame);
wys.addEventListener("input", () => picked && requestAnimationFrame(placeFrame));
window.addEventListener("resize", placeFrame);

/** Changes a picture's settings and shows them. */
function setPicture(img, change) {
  undoLog.record();
  Object.entries(change).forEach(([k, v]) => {
    if (v === null || v === undefined || v === "") delete img.dataset[k];
    else img.dataset[k] = typeof v === "string" ? v : JSON.stringify(v);
  });
  showPicture(img);
  placeFrame();
  wys.dispatchEvent(new Event("input"));
}

wys.addEventListener("click", (e) => {
  const img = e.target.closest?.("img");
  if (img && wys.contains(img)) {
    pick(img);
    picturePanel(img);
  } else if (picked) {
    pick(null);
    if (pop.dataset.for === "picture") closePop();
  }
});

// Handles: a corner resizes, keeping the shape; the round one turns.
frame.addEventListener("pointerdown", (e) => {
  const h = e.target.dataset.h;
  if (!h || !picked) return;
  e.preventDefault();
  const img = picked;
  const r = img.getBoundingClientRect();
  const cx = r.left + r.width / 2;
  const cy = r.top + r.height / 2;
  const startW = img.offsetWidth;
  const startX = e.clientX;
  const startRot = parseInt(img.dataset.rotate, 10) || 0;
  const startAngle = Math.atan2(e.clientY - cy, e.clientX - cx);
  undoLog.record();
  frame.setPointerCapture(e.pointerId);
  const move = (ev) => {
    if (h === "turn") {
      let a = startRot + ((Math.atan2(ev.clientY - cy, ev.clientX - cx) - startAngle) * 180) / Math.PI;
      a = Math.round(a / 5) * 5;
      if (!ev.shiftKey) a = Math.abs(a % 90) < 6 ? Math.round(a / 90) * 90 : a;
      img.dataset.rotate = ((a % 360) + 360) % 360;
    } else {
      const grow = (h.endsWith("e") ? 1 : -1) * (ev.clientX - startX);
      const w = Math.max(24, startW + grow);
      img.dataset.width = Math.round(w * TU_PER_PX);
    }
    showPicture(img);
    placeFrame();
  };
  const up = () => {
    frame.removeEventListener("pointermove", move);
    frame.removeEventListener("pointerup", up);
    frame.removeEventListener("pointercancel", up);
    wys.dispatchEvent(new Event("input"));
    if (pop.dataset.for === "picture") picturePanel(img);
  };
  frame.addEventListener("pointermove", move);
  frame.addEventListener("pointerup", up);
  frame.addEventListener("pointercancel", up);
});

/** The panel of a picked picture. */
function picturePanel(img) {
  pop.dataset.for = "picture";
  pop.textContent = "";
  const box = document.createElement("div");
  box.className = "pic-panel";
  const row = (label, ...kids) => {
    const r = document.createElement("div");
    r.className = "prow";
    r.append(Object.assign(document.createElement("span"), { textContent: label }), ...kids);
    box.append(r);
    return r;
  };
  const btn = (text, title, on, pressed) => {
    const b = Object.assign(document.createElement("button"), { type: "button", textContent: text, title });
    if (pressed !== undefined) b.setAttribute("aria-pressed", String(pressed));
    b.addEventListener("click", () => {
      on();
      picturePanel(img);
    });
    return b;
  };
  const wrap = img.dataset.wrap || "";
  row(L("المكان", "Place"),
    btn(L("مع النص", "In line"), L("الصورة في سطرها، والكلام فوقها وتحتها", "The picture sits in its line, with text above and below"), () => setPicture(img, { wrap: null, position: null }), !wrap),
    btn(L("أمام النص", "In front of text"), L("فوق الكلام، وتقدر تسحبها لأي مكان في الصفحة", "Over the text; you can drag it anywhere on the page"), () => setPicture(img, { wrap: "front" }), wrap === "front"),
    btn(L("خلف النص", "Behind text"), L("تحت الكلام زي العلامة المائية، وتقدر تسحبها لأي مكان", "Under the text, like a watermark; you can drag it anywhere"), () => setPicture(img, { wrap: "behind" }), wrap === "behind"));
  // Width in cm, and quick sizes as parts of the line.
  const body = bodyBox();
  const cm = Object.assign(document.createElement("input"), { type: "number", min: 0.5, max: 60, step: 0.1, inputMode: "decimal" });
  const now = parseInt(img.dataset.width, 10) || img.offsetWidth * TU_PER_PX;
  cm.value = Math.round((now / 7200) * 2.54 * 10) / 10;
  cm.setAttribute("aria-label", L("العرض بالسنتيمتر", "Width in centimetres"));
  cm.addEventListener("change", () => setPicture(img, { width: String(Math.round((+cm.value / 2.54) * 7200)) }));
  const part = (f, label) => btn(label, L(`${label} من عرض السطر`, `${label} of the line width`), () => setPicture(img, { width: String(Math.round(body.width * f)) }));
  row(L("العرض", "Width"), cm, Object.assign(document.createElement("span"), { textContent: L("سم", "cm") }), part(0.25, L("ربع", "Quarter")), part(0.5, L("نص", "Half")), part(1, L("كامل", "Full")));
  const turn = (d) => () => setPicture(img, { rotate: String(((((parseInt(img.dataset.rotate, 10) || 0) + d) % 360) + 360) % 360 || "") });
  const deg = Object.assign(document.createElement("input"), { type: "number", min: 0, max: 359, step: 1, value: parseInt(img.dataset.rotate, 10) || 0 });
  deg.setAttribute("aria-label", L("زاوية اللف بالدرجات", "Turn angle in degrees"));
  deg.addEventListener("change", () => setPicture(img, { rotate: String(((Math.round(+deg.value) % 360) + 360) % 360 || "") }));
  row(L("اللف", "Turn"), btn("↺", L("لف ربع لفة عكس عقارب الساعة", "Quarter turn anticlockwise"), turn(-90)), btn("↻", L("لف ربع لفة مع عقارب الساعة", "Quarter turn clockwise"), turn(90)), deg, Object.assign(document.createElement("span"), { textContent: L("درجة", "degrees") }));
  const alt = Object.assign(document.createElement("input"), { type: "text", value: img.getAttribute("alt") || "", placeholder: L("اكتب إيه اللي في الصورة", "Say what the picture shows"), dir: "auto" });
  alt.addEventListener("input", () => {
    img.setAttribute("alt", alt.value);
    wys.dispatchEvent(new Event("input"));
  });
  row(L("الوصف", "Description"), alt);
  let capText = "";
  try {
    capText = JSON.parse(img.dataset.caption || "[]").map((x) => x.text).join("");
  } catch {
    capText = "";
  }
  const cap = Object.assign(document.createElement("input"), { type: "text", value: capText, placeholder: L("كلام يظهر تحت الصورة (اختياري)", "Text under the picture (optional)"), dir: "auto" });
  cap.addEventListener("input", () => {
    if (cap.value.trim()) img.dataset.caption = JSON.stringify([{ text: cap.value }]);
    else delete img.dataset.caption;
    wys.dispatchEvent(new Event("input"));
  });
  row(L("التعليق", "Caption"), cap);
  const acts = document.createElement("div");
  acts.className = "prow acts";
  if (img.dataset.position) acts.append(btn(L("رجّعها لمكانها في النص", "Back to its place in the text"), L("تبقى عند الفقرة اللي هي فيها", "It stays with its paragraph"), () => setPicture(img, { position: null })));
  acts.append(btn(L("مسح الصورة", "Delete picture"), L("تتشال من المستند", "Removes it from the document"), () => {
    const p = img.closest("p.pic") || img;
    pick(null);
    closePop();
    p.remove();
    wys.dispatchEvent(new Event("input"));
  }));
  box.append(acts);
  if (wrap) box.append(Object.assign(document.createElement("p"), { className: "hint", textContent: L("اسحب الصورة على الصفحة اللي جنبك علشان تحطها في أي مكان.", "Drag the picture on the page preview to put it anywhere.") }));
  pop.append(box);
  pop.hidden = false;
  const r = img.getBoundingClientRect();
  const w = pop.offsetWidth;
  const ph = pop.offsetHeight;
  const below = r.bottom + 8;
  pop.style.top = `${Math.max(8, below + ph < innerHeight ? below : Math.min(innerHeight - ph - 8, r.top + 8))}px`;
  pop.style.left = `${Math.max(8, Math.min(innerWidth - w - 8, r.left + r.width / 2 - w / 2))}px`;
}

/** A block of the tree by id, wherever it is. */
function findBlock(id, blocks = state.tree.blocks) {
  for (const b of blocks) {
    if (b.id === id) return b;
    for (const inner of [b.blocks, ...(b.items || []), ...((b.rows || []).flat().map((c) => (Array.isArray(c) ? c : c.blocks)))]) {
      const f = inner && findBlock(id, inner);
      if (f) return f;
    }
  }
  return null;
}

// Pictures in front of or behind the text move by dragging them on the
// pages.
$("sheets").addEventListener("pointerdown", (e) => {
  const el = e.target.closest?.("image[data-block]");
  if (!el || !state.visual) return;
  const id = el.dataset.block;
  const img = wys.querySelector(`img[data-id="${CSS.escape(id)}"]`);
  const b = findBlock(id);
  if (!img || !b) return;
  if (!b.wrap || b.wrap === "inline") {
    pick(img);
    img.scrollIntoView({ block: "nearest" });
    picturePanel(img);
    toast(L("علشان تحرّك الصورة بحرية، خليها «أمام النص» أو «خلف النص».", "To move a picture freely, set it “In front of text” or “Behind text”."), 4500);
    return;
  }
  e.preventDefault();
  const svg = el.ownerSVGElement;
  const toSvg = (ev) => {
    const p = svg.createSVGPoint();
    p.x = ev.clientX;
    p.y = ev.clientY;
    return p.matrixTransform(svg.getScreenCTM().inverse());
  };
  const start = toSvg(e);
  const turnAttr = el.getAttribute("transform") || "";
  let d = { x: 0, y: 0 };
  el.setPointerCapture(e.pointerId);
  el.classList.add("dragging");
  const move = (ev) => {
    const p = toSvg(ev);
    d = { x: p.x - start.x, y: p.y - start.y };
    el.setAttribute("transform", `translate(${d.x} ${d.y}) ${turnAttr}`);
  };
  const up = () => {
    el.removeEventListener("pointermove", move);
    el.removeEventListener("pointerup", up);
    el.removeEventListener("pointercancel", up);
    el.classList.remove("dragging");
    if (Math.abs(d.x) < 1 && Math.abs(d.y) < 1) {
      pick(img);
      picturePanel(img);
      return;
    }
    // The turned box's corner, in tu, from the body's corner.
    const x = +el.getAttribute("x") * 100;
    const y = +el.getAttribute("y") * 100;
    const w = +el.getAttribute("width") * 100;
    const h = +el.getAttribute("height") * 100;
    const a = ((b.rotate || 0) * Math.PI) / 180;
    const bw = Math.abs(w * Math.cos(a)) + Math.abs(h * Math.sin(a));
    const bh = Math.abs(w * Math.sin(a)) + Math.abs(h * Math.cos(a));
    const box = bodyBox();
    const px = x + w / 2 - bw / 2 + d.x * 100 - box.left;
    const py = y + h / 2 - bh / 2 + d.y * 100 - box.top;
    setPicture(img, { position: [Math.round(px), Math.round(py)] });
    rebuild();
  };
  el.addEventListener("pointermove", move);
  el.addEventListener("pointerup", up);
  el.addEventListener("pointercancel", up);
});

// ------------------------------------------------------------ tables
//
// With the caret in a table, a bar over it adds and removes rows and
// columns, merges and splits cells, shades them, sets their vertical
// alignment, the header row, the borders and even column widths. Dragging
// across cells selects them; dragging a column's edge sizes it; Tab goes to
// the next cell, and adds a row at the end.

const tbar = document.createElement("div");
tbar.className = "tbl-bar";
tbar.hidden = true;
tbar.setAttribute("role", "toolbar");
tbar.setAttribute("aria-label", L("أدوات الجدول", "Table tools"));
document.body.append(tbar);
const tmenu = document.createElement("div");
tmenu.className = "tbl-menu";
tmenu.hidden = true;
document.body.append(tmenu);

let cellSel = null; // { table, a, b }: cells selected by dragging, a to b
let lastCell = null; // the cell the caret was last in
let dragFrom = null;
let sizing = null;

// Firefox has its own table handles; the bar does their work.
try {
  document.execCommand("enableObjectResizing", false, "false");
  document.execCommand("enableInlineTableEditing", false, "false");
} catch {
  // Other browsers have none.
}

function cellAtCaret() {
  const sel = getSelection();
  if (!sel.rangeCount || !wys.contains(sel.anchorNode)) return null;
  const n = sel.anchorNode.nodeType === 1 ? sel.anchorNode : sel.anchorNode.parentElement;
  const td = n && n.closest("td, th");
  return td && wys.contains(td) ? td : null;
}

/** The table and cells the bar works on: the selected cells, or the cell
 *  with the caret. */
function current() {
  if (cellSel && wys.contains(cellSel.a) && wys.contains(cellSel.b)) {
    const g = grid.gridOf(cellSel.table);
    const a = grid.cellOf(g, cellSel.a);
    const b = grid.cellOf(g, cellSel.b);
    if (a && b) {
      const box = grid.expand(g, a.r, a.c, b.r + b.rs - 1, b.c + b.cs - 1);
      return { table: cellSel.table, g, box, cell: a, many: grid.cellsIn(g, box).length > 1 };
    }
  }
  const td = cellAtCaret() || (lastCell && wys.contains(lastCell) ? lastCell : null);
  if (!td) return null;
  const table = td.closest("table");
  const g = grid.gridOf(table);
  const cell = grid.cellOf(g, td);
  if (!cell) return null;
  return { table, g, cell, box: { r0: cell.r, r1: cell.r + cell.rs - 1, c0: cell.c, c1: cell.c + cell.cs - 1 }, many: false };
}

function markSel() {
  wys.querySelectorAll(".cell-sel").forEach((n) => n.classList.remove("cell-sel"));
  const t = cellSel && current();
  if (t) for (const x of grid.cellsIn(t.g, t.box)) x.el.classList.add("cell-sel");
}

function dropSel() {
  if (!cellSel) return;
  cellSel = null;
  markSel();
}

/** Puts the caret at the end of a cell's text. */
function caretInto(el) {
  if (!el) return;
  wys.focus({ preventScroll: true });
  const r = document.createRange();
  r.selectNodeContents(el);
  r.collapse(false);
  getSelection().removeAllRanges();
  getSelection().addRange(r);
  lastCell = el;
}

/** Runs a change to the current table, as one step to undo. */
function tableDo(fn) {
  const t = current();
  if (!t) return;
  undoLog.record();
  const focus = fn(t);
  if (wys.contains(t.table)) grid.render(t.g);
  if (focus !== false) caretInto(focus && focus.nodeType === 1 ? focus : grid.at(t.g, Math.min(t.box.r0, t.g.rows - 1), Math.min(t.box.c0, t.g.cols - 1))?.el);
  markSel();
  wys.dispatchEvent(new Event("input"));
  showBar();
}

function removeTable(table) {
  const p = document.createElement("p");
  p.append(document.createElement("br"));
  table.replaceWith(p);
  dropSel();
  lastCell = null;
  const r = document.createRange();
  r.setStart(p, 0);
  getSelection().removeAllRanges();
  getSelection().addRange(r);
  return false;
}

const TABLE_ACTIONS = {
  rowAbove: (t) => {
    grid.insertRow(t.g, t.box.r0);
    dropSel();
    return grid.at(t.g, t.box.r0, t.box.c0)?.el;
  },
  rowBelow: (t) => {
    grid.insertRow(t.g, t.box.r1 + 1);
    dropSel();
    return grid.at(t.g, t.box.r1 + 1, t.box.c0)?.el;
  },
  colStart: (t) => {
    grid.insertCol(t.g, t.box.c0);
    dropSel();
    return grid.at(t.g, t.box.r0, t.box.c0)?.el;
  },
  colEnd: (t) => {
    grid.insertCol(t.g, t.box.c1 + 1);
    dropSel();
    return grid.at(t.g, t.box.r0, t.box.c1 + 1)?.el;
  },
  delRows: (t) => {
    grid.deleteRows(t.g, t.box.r0, t.box.r1);
    dropSel();
    if (!t.g.rows || !t.g.cols) return removeTable(t.table);
    return grid.at(t.g, Math.min(t.box.r0, t.g.rows - 1), Math.min(t.box.c0, t.g.cols - 1))?.el;
  },
  delCols: (t) => {
    grid.deleteCols(t.g, t.box.c0, t.box.c1);
    dropSel();
    if (!t.g.rows || !t.g.cols) return removeTable(t.table);
    return grid.at(t.g, Math.min(t.box.r0, t.g.rows - 1), Math.min(t.box.c0, t.g.cols - 1))?.el;
  },
  delTable: (t) => removeTable(t.table),
  clearCells: (t) => {
    for (const x of grid.cellsIn(t.g, t.box)) x.el.innerHTML = "<br>";
  },
  merge: (t) => {
    const m = grid.merge(t.g, t.box);
    dropSel();
    return m ? m.el : undefined;
  },
  split: (t) => {
    grid.split(t.g, t.cell);
    dropSel();
    return t.cell.el;
  },
  header: (t) => {
    t.g.header = t.g.header ? 0 : t.g.rows > 1 ? 1 : 0;
  },
  even: (t) => grid.setMeta(t.table, { widths: null }),
};

const shadeOf = (t) => {
  const xs = grid.cellsIn(t.g, t.box);
  const c = cssColor(xs[0].el.style.backgroundColor);
  return xs.every((x) => cssColor(x.el.style.backgroundColor) === c) ? c : null;
};

function shade(color) {
  tableDo((t) => {
    for (const x of grid.cellsIn(t.g, t.box)) x.el.style.backgroundColor = color || "";
    for (const x of grid.cellsIn(t.g, t.box)) if (!x.el.getAttribute("style")) x.el.removeAttribute("style");
    return false;
  });
}

function valign(v) {
  tableDo((t) => {
    for (const x of grid.cellsIn(t.g, t.box)) x.el.style.verticalAlign = v === "top" ? "" : v;
    for (const x of grid.cellsIn(t.g, t.box)) if (!x.el.getAttribute("style")) x.el.removeAttribute("style");
    return false;
  });
}

const BORDERS = {
  normal: null,
  thick: { width: 150, color: "#57606A" },
  none: { width: 0, color: "#D0D7DE" },
};
const borderName = (b) => (!b ? "normal" : b.width === 0 ? "none" : "thick");

const ICON = {
  rowAbove: "M4 14h16v6H4zM12 3v8M8 7h8",
  rowBelow: "M4 4h16v6H4zM12 13v8M8 17h8",
  colRight: "M4 4h6v16H4zM14 12h7M17.5 8.5v7",
  colLeft: "M14 4h6v16h-6zM3 12h7M6.5 8.5v7",
  merge: "M3 5h18v14H3zM12 5v4M12 15v4M8 12h8M14 10l2 2-2 2M10 10l-2 2 2 2",
  split: "M3 5h18v14H3zM12 5v14M6 12h3M15 12h3",
  shade: "M5 19h14M7 15l5-11 5 11M9 11h6",
  del: "M5 7h14M10 11v6M14 11v6M7 7l1 13h8l1-13M9 7V4h6v3",
  header: "M3 5h18v14H3zM3 10h18",
  even: "M3 5h18v14H3zM9 5v14M15 5v14",
  border: "M3 5h18v14H3z",
};
const svg = (d) => `<svg viewBox="0 0 24 24" aria-hidden="true"><path d="${d}"/></svg>`;

function barButton(label, title, icon, on, opts = {}) {
  const b = document.createElement("button");
  b.type = "button";
  b.title = title;
  b.innerHTML = `${svg(icon)}<span>${label}</span>`;
  if (opts.pressed !== undefined) b.setAttribute("aria-pressed", String(opts.pressed));
  if (opts.disabled) b.disabled = true;
  if (opts.menu) b.setAttribute("aria-haspopup", "true");
  b.addEventListener("click", (e) => on(e, b));
  return b;
}

function openMenu(button, fill) {
  if (!tmenu.hidden && tmenu.dataset.for === button.dataset.key) return closeMenu();
  tmenu.textContent = "";
  tmenu.dataset.for = button.dataset.key;
  fill(tmenu);
  tmenu.hidden = false;
  const r = button.getBoundingClientRect();
  const w = tmenu.offsetWidth;
  tmenu.style.top = `${r.bottom + 4}px`;
  tmenu.style.left = `${Math.max(8, Math.min(innerWidth - w - 8, r.right - w))}px`;
}
const closeMenu = () => {
  tmenu.hidden = true;
  delete tmenu.dataset.for;
};

function showBar() {
  if (!state.visual || picked) {
    tbar.hidden = true;
    closeMenu();
    return;
  }
  const t = current();
  if (!t) {
    tbar.hidden = true;
    closeMenu();
    return;
  }
  const rtl = getComputedStyle(t.table).direction === "rtl";
  const rows = t.box.r1 - t.box.r0 + 1;
  const cols = t.box.c1 - t.box.c0 + 1;
  const sig = JSON.stringify([t.box, t.many, t.g.header, t.g.rows, t.g.cols, rtl, t.cell.rs, t.cell.cs, borderName(grid.borderOf(t.table))]);
  if (tbar.dataset.sig !== sig || tbar.hidden) {
    tbar.dataset.sig = sig;
    tbar.textContent = "";
    const group = (...kids) => {
      const g = document.createElement("div");
      g.className = "tgrp";
      g.append(...kids);
      tbar.append(g);
    };
    const act = (name) => () => tableDo(TABLE_ACTIONS[name]);
    group(
      barButton(L("صف فوق", "Row above"), L("إضافة صف فوق الصف ده", "Add a row above this one"), ICON.rowAbove, act("rowAbove")),
      barButton(L("صف تحت", "Row below"), L("إضافة صف تحت الصف ده (أو Tab في آخر خانة)", "Add a row below this one (or Tab in the last cell)"), ICON.rowBelow, act("rowBelow")),
      barButton(rtl ? L("عمود يمين", "Column right") : L("عمود شمال", "Column left"), L(`إضافة عمود على ${rtl ? "يمين" : "شمال"} العمود ده`, `Add a column to the ${rtl ? "right" : "left"} of this one`), rtl ? ICON.colRight : ICON.colLeft, act("colStart")),
      barButton(rtl ? L("عمود شمال", "Column left") : L("عمود يمين", "Column right"), L(`إضافة عمود على ${rtl ? "شمال" : "يمين"} العمود ده`, `Add a column to the ${rtl ? "left" : "right"} of this one`), rtl ? ICON.colLeft : ICON.colRight, act("colEnd")),
    );
    group(
      barButton(L("دمج", "Merge"), t.many ? L("دمج الخانات المحددة في خانة واحدة", "Merge the selected cells into one") : L("حدّد كذا خانة بالسحب عليها علشان تدمجها", "Drag across several cells to select them, then merge"), ICON.merge, act("merge"), { disabled: !t.many }),
      barButton(L("فصل", "Split"), L("رجّع الخانة المدموجة خانات منفصلة", "Split the merged cell back into separate cells"), ICON.split, act("split"), { disabled: t.many || (t.cell.rs === 1 && t.cell.cs === 1) }),
    );
    const shadeBtn = barButton(L("تظليل", "Shading"), L("لون خلفية الخانات", "Cell background colour"), ICON.shade, (e, b) => openMenu(b, shadeMenu), { menu: true });
    shadeBtn.dataset.key = "shade";
    const alignBtn = barButton(L("المحاذاة", "Align"), L("مكان الكلام في الخانة: فوق، في النص، تحت", "Where text sits in the cell: top, middle, bottom"), "M4 4h16M4 20h16M8 9h8M8 15h8", (e, b) => openMenu(b, alignMenu), { menu: true });
    alignBtn.dataset.key = "align";
    group(shadeBtn, alignBtn);
    const borderBtn = barButton(L("الحدود", "Borders"), L("شكل خطوط الجدول", "The table’s lines"), ICON.border, (e, b) => openMenu(b, borderMenu), { menu: true });
    borderBtn.dataset.key = "border";
    group(
      barButton(L("صف عناوين", "Header row"), L("أول صف عناوين بخط عريض، ويتكرر فوق الجدول في كل صفحة", "The first row is bold headings, repeated at the top of the table on every page"), ICON.header, act("header"), { pressed: t.g.header > 0 }),
      barButton(L("أعمدة متساوية", "Even columns"), L("كل الأعمدة بنفس العرض (وتقدر تسحب حافة أي عمود)", "All columns the same width (you can also drag any column’s edge)"), ICON.even, act("even")),
      borderBtn,
    );
    const delBtn = barButton(L("مسح", "Delete"), L("مسح صفوف أو أعمدة أو الجدول", "Delete rows, columns or the table"), ICON.del, (e, b) => openMenu(b, (m) => {
      const item = (text, name) => {
        const i = Object.assign(document.createElement("button"), { type: "button", textContent: text });
        i.addEventListener("click", () => {
          closeMenu();
          tableDo(TABLE_ACTIONS[name]);
        });
        m.append(i);
      };
      item(rows > 1 ? L(`مسح الصفوف (${rows})`, `Delete rows (${rows})`) : L("مسح الصف", "Delete row"), "delRows");
      item(cols > 1 ? L(`مسح الأعمدة (${cols})`, `Delete columns (${cols})`) : L("مسح العمود", "Delete column"), "delCols");
      item(t.many ? L("تفريغ الخانات المحددة", "Empty the selected cells") : L("تفريغ الخانة", "Empty the cell"), "clearCells");
      item(L("مسح الجدول كله", "Delete the whole table"), "delTable");
    }), { menu: true });
    delBtn.dataset.key = "delete";
    delBtn.classList.add("danger");
    group(delBtn);
  }
  tbar.hidden = false;
  placeBar(t.table);
}

function shadeMenu(m) {
  const t = current();
  const now = t ? shadeOf(t) : null;
  const row = document.createElement("div");
  row.className = "swatches";
  const colors = ["", "#F2F4F7", "#E3F2FD", "#E8F5E9", "#FFF8E1", "#FCE4EC", "#EDE7F6", "#FFE0B2", "#D0D7DE", "#0E3B43"];
  for (const c of colors) {
    const b = Object.assign(document.createElement("button"), { type: "button", title: c ? c : L("من غير تظليل", "No shading") });
    b.className = c ? "sw" : "sw none";
    if (c) b.style.background = c;
    b.setAttribute("aria-pressed", String((now || "") === c));
    b.addEventListener("click", () => {
      closeMenu();
      shade(c);
    });
    row.append(b);
  }
  const pick = Object.assign(document.createElement("input"), { type: "color", value: now || "#E3F2FD", title: L("لون تاني", "Another colour") });
  pick.addEventListener("change", () => {
    closeMenu();
    shade(pick.value);
  });
  row.append(pick);
  m.append(row);
}

function alignMenu(m) {
  const t = current();
  const now = t ? t.cell.el.style.verticalAlign || "top" : "top";
  for (const [v, text] of [["top", L("فوق", "Top")], ["middle", L("في النص", "Middle")], ["bottom", L("تحت", "Bottom")]]) {
    const i = Object.assign(document.createElement("button"), { type: "button", textContent: text });
    i.setAttribute("aria-pressed", String(now === v));
    i.addEventListener("click", () => {
      closeMenu();
      valign(v);
    });
    m.append(i);
  }
}

function borderMenu(m) {
  const t = current();
  const now = t ? borderName(grid.borderOf(t.table)) : "normal";
  for (const [v, text] of [["normal", L("خطوط عادية", "Normal lines")], ["thick", L("خطوط سميكة", "Thick lines")], ["none", L("من غير خطوط", "No lines")]]) {
    const i = Object.assign(document.createElement("button"), { type: "button", textContent: text });
    i.setAttribute("aria-pressed", String(now === v));
    i.addEventListener("click", () => {
      closeMenu();
      tableDo((x) => {
        grid.setMeta(x.table, { border: BORDERS[v] });
        return false;
      });
    });
    m.append(i);
  }
}

function placeBar(table) {
  const r = table.getBoundingClientRect();
  const box = wys.getBoundingClientRect();
  if (r.bottom < box.top + 20 || r.top > box.bottom - 20) {
    tbar.style.visibility = "hidden";
    return;
  }
  tbar.style.visibility = "";
  const h = tbar.offsetHeight;
  const w = tbar.offsetWidth;
  const top = Math.max(box.top + 4, r.top - h - 6);
  const rtl = getComputedStyle(table).direction === "rtl";
  const left = rtl ? r.right - w : r.left;
  tbar.style.top = `${Math.min(top, r.bottom - 10)}px`;
  tbar.style.left = `${Math.max(8, Math.min(innerWidth - w - 8, left))}px`;
}

// The bar never takes the caret from the page.
for (const el of [tbar, tmenu]) el.addEventListener("mousedown", (e) => {
  if (e.target.tagName !== "INPUT") e.preventDefault();
});
document.addEventListener("mousedown", (e) => {
  if (!tmenu.hidden && !e.target.closest(".tbl-menu, .tbl-bar, [data-fmt='insert']")) closeMenu();
});
document.addEventListener("selectionchange", () => {
  const td = cellAtCaret();
  if (td) lastCell = td;
  else if (!cellSel && document.activeElement === wys) lastCell = null;
  showBar();
});
wys.addEventListener("scroll", () => !tbar.hidden && current() && placeBar(current().table));
wys.addEventListener("input", () => requestAnimationFrame(() => !tbar.hidden && showBar()));
window.addEventListener("resize", () => !tbar.hidden && showBar());

// -- selecting cells by dragging (or Shift+click), and sizing columns

/** The column edge under the pointer: the index of the column before it. */
function edgeAt(td, x) {
  const table = td.closest("table");
  const g = grid.gridOf(table);
  const cell = grid.cellOf(g, td);
  if (!cell) return null;
  const r = td.getBoundingClientRect();
  const rtl = getComputedStyle(table).direction === "rtl";
  const end = rtl ? r.left : r.right;
  const start = rtl ? r.right : r.left;
  if (Math.abs(x - end) <= 4 && cell.c + cell.cs < g.cols) return { table, g, k: cell.c + cell.cs - 1, rtl };
  if (Math.abs(x - start) <= 4 && cell.c > 0) return { table, g, k: cell.c - 1, rtl };
  return null;
}

wys.addEventListener("pointerdown", (e) => {
  if (e.button !== 0 || !state.visual) return;
  const td = e.target.closest?.("td, th");
  if (td && wys.contains(td)) {
    const edge = edgeAt(td, e.clientX);
    if (edge) {
      e.preventDefault();
      undoLog.record();
      const cols = edge.g.cols;
      const w = grid.widthsOf(edge.table, cols) || Array(cols).fill(100);
      const sum = w.reduce((a, b) => a + b, 0);
      const fr = w.map((x) => x / sum);
      sizing = { ...edge, fr, x: e.clientX, width: edge.table.getBoundingClientRect().width, id: e.pointerId };
      wys.setPointerCapture(e.pointerId);
      return;
    }
  }
  if (cellSel && !e.shiftKey) dropSel();
  if (!td || !wys.contains(td)) return;
  if (e.shiftKey && lastCell && lastCell !== td && lastCell.closest("table") === td.closest("table")) {
    e.preventDefault();
    cellSel = { table: td.closest("table"), a: lastCell, b: td };
    markSel();
    showBar();
    return;
  }
  dragFrom = td;
});

wys.addEventListener("pointermove", (e) => {
  if (sizing) {
    const d = ((sizing.rtl ? -1 : 1) * (e.clientX - sizing.x)) / sizing.width;
    const { k, fr } = sizing;
    const min = 0.04;
    const shift = Math.max(min - fr[k], Math.min(fr[k + 1] - min, d));
    const next = fr.slice();
    next[k] += shift;
    next[k + 1] -= shift;
    sizing.next = next;
    grid.putWidths(sizing.table, next.map((x) => Math.round(x * 1000)));
    return;
  }
  if (dragFrom && e.buttons & 1) {
    const td = document.elementFromPoint(e.clientX, e.clientY)?.closest("td, th");
    if (td && td !== dragFrom && td.closest("table") === dragFrom.closest("table")) {
      const same = cellSel && cellSel.a === dragFrom && cellSel.b === td;
      if (!same) {
        cellSel = { table: td.closest("table"), a: dragFrom, b: td };
        wys.classList.add("cell-selecting");
        markSel();
        showBar();
      }
      getSelection().removeAllRanges();
    } else if (td === dragFrom && cellSel) {
      dropSel();
      wys.classList.remove("cell-selecting");
    }
    return;
  }
  // Show the sizing pointer on column edges.
  const td = e.target.closest?.("td, th");
  wys.classList.toggle("col-edge", !!(td && wys.contains(td) && edgeAt(td, e.clientX)));
});

const endDrag = () => {
  dragFrom = null;
  wys.classList.remove("cell-selecting");
  if (sizing) {
    const s = sizing;
    sizing = null;
    if (s.next) {
      grid.setMeta(s.table, { widths: s.next.map((x) => Math.max(1, Math.round(x * 1000))) });
      wys.dispatchEvent(new Event("input"));
    }
  }
};
wys.addEventListener("pointerup", endDrag);
wys.addEventListener("pointercancel", endDrag);

// Keys in tables: Tab to the next cell (a new row after the last), and
// Delete to empty the selected cells.
wys.addEventListener("keydown", (e) => {
  if (cellSel && (e.key === "Delete" || e.key === "Backspace")) {
    e.preventDefault();
    tableDo(TABLE_ACTIONS.clearCells);
    return;
  }
  if (cellSel && e.key.length === 1 && !e.ctrlKey && !e.metaKey) {
    const first = current();
    dropSel();
    if (first) caretInto(first.cell.el);
    return;
  }
  if (e.key !== "Tab" || e.ctrlKey || e.altKey || e.metaKey) return;
  const td = cellAtCaret();
  if (!td) return;
  e.preventDefault();
  const g = grid.gridOf(td.closest("table"));
  const order = g.cells.slice().sort((a, b) => a.r - b.r || a.c - b.c);
  const i = order.findIndex((x) => x.el === td);
  const next = order[i + (e.shiftKey ? -1 : 1)];
  if (next) return caretInto(next.el);
  if (!e.shiftKey) tableDo((t) => {
    grid.insertRow(t.g, t.g.rows);
    return grid.at(t.g, t.g.rows - 1, 0).el;
  });
});

/** After undo or redo has put an older page back. */
function afterRestore() {
  wys.querySelectorAll(".cell-sel, img.picked").forEach((n) => n.classList.remove("cell-sel", "picked"));
  cellSel = null;
  lastCell = null;
  pick(null);
  closePop();
  wys.dispatchEvent(new Event("input"));
  updateRibbon();
  showBar();
}

// ------------------------------------------------------------ inserting
//
// The ribbon's «إدراج» menu adds a footnote, a table of contents, an
// equation or a form field through a short dialog, and double-clicking one
// (or a footnote number) opens the same dialog to change it. Footnotes are
// numbered in the order they are referred to; deleting the number deletes
// the note, and deleting the note deletes its number.

const EDITABLE = new Set(["footnote", "toc", "math", "field"]);
const newId = (p) => `${p}${Date.now().toString(36)}${Math.random().toString(36).slice(2, 6)}`;
const AR_DIGITS = "٠١٢٣٤٥٦٧٨٩";
const digits = (n, arabic) => (arabic ? String(n).replace(/\d/g, (d) => AR_DIGITS[d]) : String(n));

function noteOf(ref) {
  try {
    return (JSON.parse(ref.dataset.span).marks || []).find((m) => m && m.note)?.note || null;
  } catch {
    return null;
  }
}

/** Footnote boxes and numbers stay in step: a number without its note or a
 *  note without a number goes, and numbers run 1, 2, 3 in order. */
let notesSeen = new Set(); // notes that had a number on the page last time

function tidyNotes(initial = false) {
  const locked = state.store.locked || new Map();
  const boxes = new Map();
  for (const box of wys.querySelectorAll(":scope > [data-locked]")) {
    const b = locked.get(box.dataset.locked);
    if (b && b.type === "footnote") boxes.set(b.id, box);
  }
  const refs = [...wys.querySelectorAll("sup.note-ref")];
  if (!initial) for (const ref of refs) if (!boxes.has(noteOf(ref))) ref.remove();
  const live = refs.filter((r) => r.isConnected);
  const order = new Map();
  for (const r of live) if (!order.has(noteOf(r))) order.set(noteOf(r), order.size + 1);
  // A note whose number was deleted goes too (one referred to only from
  // a page header never had a number here, and stays).
  if (!initial) for (const [id, box] of boxes) if (!order.has(id) && notesSeen.has(id)) box.remove();
  notesSeen = new Set(order.keys());
  if (!live.every((r) => /^[0-9\u0660-\u0669]+$/.test(r.textContent))) return;
  const arabic = live.some((r) => /[\u0660-\u0669]/.test(r.textContent));
  if (!initial) for (const r of live) {
    const num = digits(order.get(noteOf(r)), arabic);
    if (r.textContent === num) continue;
    r.textContent = num;
    const sp = JSON.parse(r.dataset.span);
    sp.text = num;
    r.dataset.span = JSON.stringify(sp);
  }
  for (const [id, box] of boxes) {
    const label = box.querySelector(".raw-label");
    if (label && box.isConnected && order.has(id)) label.textContent = `${L("حاشية", "Footnote")} ${live.find((r) => noteOf(r) === id).textContent}`;
  }
}
wys.addEventListener("input", () => tidyNotes());

/** A short dialog for one block. `fill(form)` adds its inputs and returns a
 *  function that reads them into a block, or null while something is
 *  missing. Resolves with the block, or null when cancelled. */
function blockDialog(title, fill, okText = L("إدراج", "Insert")) {
  return new Promise((resolve) => {
    const dlg = document.createElement("dialog");
    dlg.className = "lock setup blk";
    const form = document.createElement("form");
    form.method = "dialog";
    const h = Object.assign(document.createElement("h2"), { textContent: title });
    form.append(h);
    const body = document.createElement("div");
    body.className = "blk-body";
    form.append(body);
    const read = fill(body);
    const err = Object.assign(document.createElement("p"), { className: "lock-status bad" });
    const acts = document.createElement("div");
    acts.className = "dlg-actions";
    const ok = Object.assign(document.createElement("button"), { type: "submit", className: "primary small", textContent: okText });
    const no = Object.assign(document.createElement("button"), { type: "button", className: "text", textContent: L("إلغاء", "Cancel") });
    acts.append(ok, no);
    form.append(err, acts);
    dlg.append(form);
    document.body.append(dlg);
    let result = null;
    form.addEventListener("submit", (e) => {
      const out = read();
      if (typeof out === "string") {
        e.preventDefault();
        err.textContent = out;
        return;
      }
      result = out;
    });
    no.addEventListener("click", () => dlg.close());
    dlg.addEventListener("close", () => {
      dlg.remove();
      resolve(result);
    });
    dlg.showModal();
    body.querySelector("textarea, input:not([type=checkbox]), select")?.focus();
  });
}

const field = (labelText, input, cls = "row") => {
  const l = document.createElement("label");
  l.className = cls;
  l.append(labelText, input);
  return l;
};
const el = (tag, props = {}) => Object.assign(document.createElement(tag), props);

function footnoteDialog(old) {
  const text = old ? old.blocks.map((b) => (b.content || []).map((s) => s.text).join("")).join("\n") : "";
  return blockDialog(old ? L("تعديل الحاشية", "Edit footnote") : L("حاشية", "Footnote"), (body) => {
    body.append(el("p", { textContent: L("الكلام ده بيظهر تحت الصفحة بخط أصغر، والرقم بيظهر مكان المؤشر في النص.", "This text shows at the bottom of the page in smaller type, and its number shows where the cursor is.") }));
    const ta = el("textarea", { rows: 4, value: text, dir: "auto", placeholder: L("اكتب الحاشية هنا", "Write the footnote here") });
    body.append(ta);
    return () => {
      const lines = ta.value.split("\n").map((x) => x.trim()).filter(Boolean);
      if (!lines.length) return L("اكتب كلام الحاشية الأول.", "Write the footnote’s text first.");
      const keep = old ? old.blocks : [];
      const blocks = lines.map((t, i) => {
        const was = keep[i] && keep[i].type === "paragraph" ? keep[i] : null;
        return { type: "paragraph", id: was ? was.id : newId("fp"), content: [{ text: t }], ...(was && was.style ? { style: was.style } : {}) };
      });
      return { ...(old || {}), type: "footnote", id: old ? old.id : newId("fn"), blocks };
    };
  }, old ? L("حفظ", "Save") : L("إدراج", "Insert"));
}

function tocDialog(old) {
  return blockDialog(old ? L("تعديل فهرس المحتويات", "Edit table of contents") : L("فهرس المحتويات", "Table of contents"), (body) => {
    body.append(el("p", { textContent: L("الفهرس بيتعمل لوحده من العناوين اللي في المستند، بأرقام صفحاتها، وكل سطر فيه بيوديك لعنوانه.", "The table of contents is made from the document’s headings, with their page numbers, and each line takes you to its heading.") }));
    const sel = el("select");
    for (const [v, t] of [[1, L("العناوين الرئيسية بس", "Main headings only")], [2, L("لحد العناوين الفرعية", "Down to subheadings")], [3, L("لحد المستوى التالت", "Down to the third level")], [6, L("كل العناوين", "All headings")]]) sel.append(el("option", { value: v, textContent: t }));
    sel.value = String(old ? (old.levels >= 6 ? 6 : Math.min(old.levels, 3)) : 3);
    body.append(field(L("يشمل", "Includes"), sel));
    return () => ({ ...(old || {}), type: "toc", id: old ? old.id : newId("toc"), levels: +sel.value });
  }, old ? L("حفظ", "Save") : L("إدراج", "Insert"));
}

const MATH_KEYS = ["²", "³", "ⁿ", "√", "∛", "½", "π", "∞", "±", "×", "÷", "≠", "≈", "≤", "≥", "∑", "∫", "∂", "Δ", "α", "β", "θ", "λ", "μ", "σ", "→", "⇒", "∈", "∩", "∪", "°"];

function mathDialog(old) {
  return blockDialog(old ? L("تعديل المعادلة", "Edit equation") : L("معادلة", "Equation"), (body) => {
    body.append(el("p", { textContent: L("اكتب المعادلة سطر واحد، واستخدم الرموز اللي تحت. مثال: x² + y² = r²", "Write the equation on one line, using the symbols below. For example: x² + y² = r²") }));
    const input = el("input", { type: "text", value: old ? old.text : "", dir: "ltr", className: "math-in", placeholder: "a² + b² = c²" });
    const keys = el("div", { className: "math-keys" });
    for (const k of MATH_KEYS) {
      const b = el("button", { type: "button", textContent: k, title: k });
      b.addEventListener("click", () => {
        const s = input.selectionStart ?? input.value.length;
        const e = input.selectionEnd ?? s;
        input.setRangeText(k, s, e, "end");
        input.focus();
      });
      keys.append(b);
    }
    const alt = el("input", { type: "text", value: old && old.alt ? old.alt : "", dir: "auto", placeholder: L("مثلاً: إكس تربيع زائد واي تربيع", "For example: x squared plus y squared") });
    body.append(input, keys, field(L("بتتقري إزاي (اختياري)", "How it is read aloud (optional)"), alt));
    return () => {
      if (!input.value.trim()) return L("اكتب المعادلة الأول.", "Write the equation first.");
      const b = { ...(old || {}), type: "math", id: old ? old.id : newId("eq"), text: input.value.trim() };
      if (alt.value.trim()) b.alt = alt.value.trim();
      else delete b.alt;
      return b;
    };
  }, old ? L("حفظ", "Save") : L("إدراج", "Insert"));
}

/** The names of the form fields on the page, but `except`. */
function fieldNames(except) {
  const names = new Set();
  for (const n of wys.querySelectorAll("[data-locked]")) {
    const b = state.store.locked?.get(n.dataset.locked);
    if (b && b.type === "field" && b.id !== except) names.add(b.name);
  }
  return names;
}

function fieldDialog(old) {
  return blockDialog(old ? L("تعديل حقل الاستمارة", "Edit form field") : L("حقل استمارة", "Form field"), (body) => {
    body.append(el("p", { textContent: L("اللي بيفتح الملف يقدر يملا الحقل ده، والإجابة بتتحفظ في الملف وبتطلع في PDF.", "Whoever opens the file can fill in this field; the answer is saved in the file and shows in the PDF.") }));
    const kind = el("select");
    for (const [v, t] of [["text", L("سطر كلام", "One line of text")], ["multiline", L("كذا سطر", "Several lines")], ["choice", L("اختيار من قائمة", "Choice from a list")], ["checkbox", L("مربع صح", "Checkbox")]]) kind.append(el("option", { value: v, textContent: t }));
    kind.value = old ? old.kind : "text";
    const label = el("input", { type: "text", value: old ? old.label : "", dir: "auto", placeholder: L("مثلاً: الاسم بالكامل", "For example: Full name") });
    const opts = el("textarea", { rows: 4, value: old && old.options ? old.options.join("\n") : "", dir: "auto", placeholder: L("كل اختيار في سطر", "One choice per line") });
    const optRow = field(L("الاختيارات", "Choices"), opts);
    const max = el("input", { type: "number", min: 1, max: 10000, step: 1, value: old && old.max_length ? old.max_length : "", placeholder: L("من غير حد", "No limit") });
    const maxRow = field(L("أقصى عدد حروف", "Most characters"), max);
    const req = el("input", { type: "checkbox", checked: !!(old && old.required) });
    const reqRow = field(req, el("span", { textContent: L("لازم يتملا", "Required") }), "check");
    body.append(field(L("نوعه", "Kind"), kind), field(L("السؤال", "Question"), label), optRow, maxRow, reqRow);
    const show = () => {
      optRow.hidden = kind.value !== "choice";
      maxRow.hidden = !(kind.value === "text" || kind.value === "multiline");
    };
    kind.addEventListener("change", show);
    show();
    return () => {
      const q = label.value.trim();
      if (!q) return L("اكتب السؤال اللي الحقل بيسأله.", "Write the question the field asks.");
      const b = { ...(old || {}), type: "field", id: old ? old.id : newId("f"), kind: kind.value, label: q };
      delete b.options;
      delete b.max_length;
      if (kind.value === "choice") {
        const list = [...new Set(opts.value.split("\n").map((x) => x.trim()).filter(Boolean))];
        if (list.length < 2) return L("اكتب اختيارين على الأقل، كل واحد في سطر.", "Write at least two choices, one per line.");
        b.options = list;
      }
      if (b.kind !== "choice" && old && old.kind === "choice") delete b.options;
      if ((kind.value === "text" || kind.value === "multiline") && +max.value > 0) b.max_length = Math.round(+max.value);
      if (req.checked) b.required = true;
      else delete b.required;
      if (!old) {
        // The answer is stored under the name: unique, from the question.
        const taken = fieldNames();
        const base = q.replace(/[\s:؟?!.،,]+/g, " ").trim().slice(0, 40) || L("حقل", "field");
        let name = base;
        for (let i = 2; taken.has(name); i++) name = `${base} ${i}`;
        b.name = name;
      }
      return b;
    };
  }, old ? L("حفظ", "Save") : L("إدراج", "Insert"));
}

const DIALOGS = { footnote: footnoteDialog, toc: tocDialog, math: mathDialog, field: fieldDialog };

/** Where a new box goes: after the block the caret is in (in the same
 *  table cell or list item), or in place of an empty paragraph. */
function placeBox(box, { topLevel = false } = {}) {
  const r = caret && wys.contains(caret.startContainer) ? caret : null;
  let at = r ? r.startContainer : null;
  if (at && at.nodeType === 3) at = at.parentNode;
  const holder = !topLevel && at && at.closest ? at.closest("td, th, li") : null;
  const parent = holder && wys.contains(holder) ? holder : wys;
  while (at && at.parentNode !== parent) at = at.parentNode;
  if (parent !== wys && (!at || at.nodeType !== 1 || !isBlockNode(at))) {
    // Plain text straight in a cell: put the box after it.
    parent.append(box);
  } else if (at && at.nodeType === 1 && at.tagName === "P" && !at.textContent.trim() && !at.querySelector("img, [data-locked]")) {
    at.replaceWith(box);
  } else if (at) at.after(box);
  else wys.append(box);
  if (parent === wys && !box.nextSibling) {
    const p = document.createElement("p");
    p.append(document.createElement("br"));
    box.after(p);
  }
  const after = box.nextSibling;
  if (after) {
    const rr = document.createRange();
    rr.setStart(after.nodeType === 1 ? after : after.parentNode, 0);
    getSelection().removeAllRanges();
    getSelection().addRange(rr);
  }
}
const isBlockNode = (n) => /^(P|DIV|H[1-6]|UL|OL|BLOCKQUOTE|PRE|TABLE|HR)$/.test(n.tagName) || !!n.dataset.locked;

async function insertBlock(kind) {
  if (!state.visual) {
    toast(L("الإدراج متاح في المحرر المرئي. دوس «مرئي» فوق.", "Inserting works in the visual editor. Press “Visual” above."), 4000);
    return;
  }
  const saved = caret ? caret.cloneRange() : null;
  const b = await DIALOGS[kind](null);
  caret = saved;
  if (!b) return refocus();
  refocus();
  undoLog.record();
  if (kind === "footnote") {
    // The number at the caret, the note at the end of the document.
    const sel = getSelection();
    let range = sel.rangeCount && wys.contains(sel.anchorNode) ? sel.getRangeAt(0) : null;
    if (range && range.startContainer.parentElement?.closest("[data-locked], .note-ref")) range = null;
    if (!range) {
      toast(L("حط المؤشر في الكلام اللي عايز الحاشية عنده الأول.", "First put the cursor in the text where the footnote goes."), 4000);
      return;
    }
    const sup = document.createElement("sup");
    sup.className = "note-ref";
    sup.contentEditable = "false";
    sup.title = L("رقم حاشية: دبل كليك علشان تعدّلها", "Footnote number: double-click to edit it");
    const arabic = wys.dir !== "ltr";
    sup.textContent = digits(1, arabic);
    sup.dataset.span = JSON.stringify({ text: sup.textContent, marks: [{ note: b.id }] });
    range.collapse(false);
    range.insertNode(sup);
    const after = document.createRange();
    after.setStartAfter(sup);
    sel.removeAllRanges();
    sel.addRange(after);
    wys.append(lockedNode(b, state.store));
  } else {
    placeBox(lockedNode(b, state.store), { topLevel: kind === "toc" });
  }
  wys.dispatchEvent(new Event("input"));
}

async function editBlock(box) {
  const b = state.store.locked?.get(box.dataset.locked);
  if (!b || !EDITABLE.has(b.type)) return false;
  const next = await DIALOGS[b.type](JSON.parse(JSON.stringify(b)));
  if (!next) return true;
  undoLog.record();
  // Same id: the page keeps pointing at it.
  const fresh = lockedNode(next, state.store);
  box.replaceWith(fresh);
  wys.dispatchEvent(new Event("input"));
  return true;
}

function insertMenu(m) {
  const item = (text, hint, kind) => {
    const i = el("button", { type: "button" });
    i.append(el("b", { textContent: text }), el("small", { textContent: hint }));
    i.addEventListener("click", () => {
      closeMenu();
      insertBlock(kind);
    });
    m.append(i);
  };
  item(L("حاشية", "Footnote"), L("رقم صغير في النص، وكلامه تحت الصفحة", "A small number in the text, its words at the bottom of the page"), "footnote");
  item(L("فهرس المحتويات", "Table of contents"), L("العناوين بأرقام صفحاتها، بيتعمل لوحده", "Headings with their page numbers, made for you"), "toc");
  item(L("معادلة", "Equation"), "x² + y² = r²", "math");
  item(L("حقل استمارة", "Form field"), L("خانة يملاها اللي بيفتح الملف", "A box the reader fills in"), "field");
}

// ------------------------------------------------------------ find and replace
//
// Ctrl+F (or the magnifier) opens a bar over the page: every place the
// words are is shaded, Enter goes from one to the next, and they can be
// replaced one at a time or all at once. By default the search ignores
// diacritics and the ways alif, taa marbuta and yaa are written.

const findBar = $("findBar");
const findText = $("findText");
const replaceText = $("replaceText");
let found = []; // ranges, in page order
let foundAt = -1;
const canShade = typeof CSS !== "undefined" && CSS.highlights && typeof Highlight === "function";

const MARKS = /[ؐ-ًؚ-ٰٟۖ-ۭـ]/;
const SAME = { "أ": "ا", "إ": "ا", "آ": "ا", "ٱ": "ا", "ة": "ه", "ى": "ي", "ؤ": "و", "ئ": "ي" };

/** Text folded for searching, and where each folded character came from. */
function fold(text, loose) {
  let out = "";
  const from = [];
  for (let i = 0; i < text.length; i++) {
    let c = text[i];
    if (loose && MARKS.test(c)) continue;
    c = c.toLowerCase();
    if (loose && SAME[c]) c = SAME[c];
    for (const x of c) {
      out += x;
      from.push(i);
    }
  }
  from.push(text.length);
  return { out, from };
}

const SEARCH_BLOCK = "p, h1, h2, h3, h4, h5, h6, li, td, th, pre, blockquote, div, figcaption";

/** The text of the page, block by block: `{ text, parts: [{ node, at }] }`. */
function textRuns() {
  const runs = new Map();
  const walk = document.createTreeWalker(wys, NodeFilter.SHOW_TEXT, {
    acceptNode: (n) => (n.parentElement.closest("[data-locked], .note-ref, .page-num") ? NodeFilter.FILTER_REJECT : NodeFilter.FILTER_ACCEPT),
  });
  for (let n = walk.nextNode(); n; n = walk.nextNode()) {
    const owner = n.parentElement.closest(SEARCH_BLOCK) || wys;
    let run = runs.get(owner);
    if (!run) runs.set(owner, (run = { text: "", parts: [] }));
    run.parts.push({ node: n, at: run.text.length });
    run.text += n.data;
  }
  return [...runs.values()];
}

function pointAt(run, i, end) {
  let k = run.parts.length - 1;
  while (k > 0 && (end ? run.parts[k].at >= i : run.parts[k].at > i)) k--;
  const p = run.parts[k];
  return [p.node, Math.min(p.node.length, i - p.at)];
}

function search() {
  found = [];
  const loose = $("findLoose").checked;
  const whole = $("findWhole").checked;
  const needle = fold(findText.value, loose).out;
  if (needle.trim()) {
    const letter = /[\p{L}\p{N}\p{M}]/u;
    for (const run of textRuns()) {
      const { out, from } = fold(run.text, loose);
      for (let i = out.indexOf(needle); i >= 0; i = out.indexOf(needle, i + 1)) {
        const j = i + needle.length;
        if (whole && ((i > 0 && letter.test(out[i - 1])) || (j < out.length && letter.test(out[j])))) continue;
        const r = document.createRange();
        r.setStart(...pointAt(run, from[i], false));
        r.setEnd(...pointAt(run, from[j - 1] + 1, true));
        found.push(r);
        i = j - 1;
      }
    }
  }
  return found.length;
}

function showFound(scroll = true) {
  if (canShade) {
    CSS.highlights.set("tmo-find", new Highlight(...found));
    if (found[foundAt]) CSS.highlights.set("tmo-find-now", new Highlight(found[foundAt]));
    else CSS.highlights.delete("tmo-find-now");
  }
  const n = found.length;
  $("findCount").textContent = !findText.value.trim() ? "" : n ? L(`${(foundAt + 1).toLocaleString("ar-EG")} من ${n.toLocaleString("ar-EG")}`, `${foundAt + 1} of ${n}`) : L("مفيش", "None");
  $("findCount").classList.toggle("none", !!findText.value.trim() && !n);
  for (const id of ["findPrev", "findNext", "replaceOne", "replaceAll"]) $(id).disabled = !n;
  const r = found[foundAt];
  if (!r || !scroll) return;
  const box = r.getBoundingClientRect();
  const view = wys.getBoundingClientRect();
  if (box.top < view.top + 30 || box.bottom > view.bottom - 30) wys.scrollTop += box.top - view.top - view.height / 3;
  if (!canShade) {
    getSelection().removeAllRanges();
    getSelection().addRange(r.cloneRange());
  }
}

/** Searches again, keeping the place: the first match at or after the
 *  current one (or the caret). */
function refind(scroll = true) {
  const was = found[foundAt] ? found[foundAt].cloneRange() : caret ? caret.cloneRange() : null;
  search();
  foundAt = found.length ? 0 : -1;
  if (was && found.length) {
    const k = found.findIndex((r) => r.compareBoundaryPoints(Range.START_TO_START, was) >= 0);
    foundAt = k < 0 ? 0 : k;
  }
  showFound(scroll);
}

function step(d) {
  if (!found.length) return;
  foundAt = (foundAt + d + found.length) % found.length;
  showFound();
}

function openFind() {
  if (!state.visual) {
    toast(L("البحث هنا للمحرر المرئي. في Markdown استخدم Ctrl+F بتاع المتصفح.", "Find works in the visual editor. In Markdown, use the browser’s Ctrl+F."), 4500);
    return;
  }
  const sel = getSelection();
  const picked = sel.rangeCount && wys.contains(sel.anchorNode) ? sel.toString().trim() : "";
  findBar.hidden = false;
  if (picked && picked.length < 80 && !picked.includes("\n")) findText.value = picked;
  findText.focus();
  findText.select();
  refind();
}

function closeFind() {
  findBar.hidden = true;
  found = [];
  foundAt = -1;
  if (canShade) {
    CSS.highlights.delete("tmo-find");
    CSS.highlights.delete("tmo-find-now");
  }
}

function putText(r, text) {
  r.deleteContents();
  if (text) r.insertNode(document.createTextNode(text));
}

function replaceOne() {
  const r = found[foundAt];
  if (!r) return;
  undoLog.record();
  const at = foundAt;
  putText(r, replaceText.value);
  wys.normalize();
  wys.dispatchEvent(new Event("input"));
  search();
  // The next one after the replaced place.
  foundAt = found.length ? Math.min(at, found.length - 1) : -1;
  showFound();
}

function replaceAll() {
  if (!found.length) return;
  undoLog.record();
  const n = found.length;
  for (const r of found.slice().reverse()) putText(r, replaceText.value);
  wys.normalize();
  wys.dispatchEvent(new Event("input"));
  refind(false);
  toast(L(`اتغيّر ${n.toLocaleString("ar-EG")} ${n === 1 ? "مكان" : n <= 10 ? "أماكن" : "مكان"}.`, `Replaced ${n} ${n === 1 ? "place" : "places"}.`), 3000);
}

findBar.addEventListener("submit", (e) => e.preventDefault());
findText.addEventListener("input", () => refind());
for (const id of ["findLoose", "findWhole"]) $(id).addEventListener("change", () => refind());
$("findNext").addEventListener("click", () => step(1));
$("findPrev").addEventListener("click", () => step(-1));
$("replaceOne").addEventListener("click", replaceOne);
$("replaceAll").addEventListener("click", replaceAll);
$("findClose").addEventListener("click", closeFind);
findBar.addEventListener("keydown", (e) => {
  if (e.key === "Escape") {
    e.preventDefault();
    closeFind();
    wys.focus();
  } else if (e.key === "Enter" && e.target === findText) {
    e.preventDefault();
    step(e.shiftKey ? -1 : 1);
  } else if (e.key === "Enter" && e.target === replaceText) {
    e.preventDefault();
    replaceOne();
  }
});
let refindTimer = 0;
wys.addEventListener("input", () => {
  if (findBar.hidden) return;
  clearTimeout(refindTimer);
  refindTimer = setTimeout(() => refind(false), 250);
});
window.addEventListener("keydown", (e) => {
  if (e.key === "Escape" && !findBar.hidden && !document.querySelector("dialog[open]")) {
    closeFind();
    wys.focus();
    return;
  }
  if (!(e.ctrlKey || e.metaKey) || e.altKey || !state.visual) return;
  const k = e.key.toLowerCase();
  if (k === "f" || k === "h") {
    e.preventDefault();
    openFind();
  } else if ((k === "z" || k === "y") && !e.target.closest?.("input, textarea, select, dialog")) {
    // Undo is the page's, wherever the focus is outside a text box.
    e.preventDefault();
    if (k === "y" || e.shiftKey) undoLog.redo();
    else undoLog.undo();
  }
});

// ------------------------------------------------------------ page setup
//
// Margins, columns, a line of text at the top and foot of every page, and
// page numbers: the document's page setup (content.page).

const CM = 7200 / 2.54; // tu in a centimetre
const NOTE_STYLE = { align: "center", size: 900, color: "#57606A" };

const plain = (spans) => (spans || []).map((s) => s.text).join("");
const hasMark = (s, m) => (s.marks || []).includes(m);

/** The parts of the page setup the dialog shows. */
function readSetup() {
  const p = state.page || {};
  const paper = $("paper").value.replace("-landscape", "");
  const base = paper === "a5" || paper === "b5" ? 4252 : 5669;
  const m = p.margins || { top: base, bottom: base, start: base, end: base };
  const footer = p.footer || [];
  const spans = footer.length === 1 && footer[0].content ? footer[0].content : null;
  let numbers = p.numbers === false ? "none" : "plain";
  let footerText = footer.map((b) => plain(b.content)).join(" ").trim();
  if (spans) {
    const at = spans.findIndex((s) => hasMark(s, "page"));
    if (at >= 0) {
      numbers = spans.some((s) => hasMark(s, "pages")) ? "of" : "plain";
      const before = numbers === "of" && at > 0 ? at - 1 : at;
      footerText = plain(spans.slice(0, before)).trim();
    } else if (footer.length) numbers = "none";
  }
  return {
    margins: m,
    columns: String(p.columns || 1),
    header: (p.header || []).map((b) => plain(b.content)).join(" ").trim(),
    footer: footerText,
    numbers,
    first: p.first_number ?? 1,
    base,
  };
}

function openSetup() {
  closePop();
  if (state.timer) rebuild();
  const was = readSetup();
  const rtl = $("dir").value !== "ltr";
  const cm = (tu) => Math.round((tu / CM) * 10) / 10;
  $("mTop").value = cm(was.margins.top);
  $("mBottom").value = cm(was.margins.bottom);
  $("mRight").value = cm(rtl ? was.margins.start : was.margins.end);
  $("mLeft").value = cm(rtl ? was.margins.end : was.margins.start);
  $("sColumns").value = was.columns;
  $("sHeader").value = was.header;
  $("sFooter").value = was.footer;
  $("sNumbers").value = was.numbers;
  $("sFirst").value = was.first;
  const dlg = $("setupDlg");
  $("setupCancel").onclick = () => dlg.close();
  $("setupForm").onsubmit = (e) => {
    e.preventDefault();
    applySetup(was, rtl);
    dlg.close();
  };
  dlg.showModal();
}

function applySetup(was, rtl) {
  const p = { ...(state.page || {}) };
  const tu = (id) => Math.round(Math.max(0, Math.min(10, +$(id).value || 0)) * CM);
  const right = tu("mRight");
  const left = tu("mLeft");
  const m = { top: tu("mTop"), bottom: tu("mBottom"), start: rtl ? right : left, end: rtl ? left : right };
  const near = (a, b) => Math.abs(a - b) < CM / 20;
  const same = (a, b) => near(a.top, b.top) && near(a.bottom, b.bottom) && near(a.start, b.start) && near(a.end, b.end);
  if (!same(m, was.margins)) p.margins = m;
  const cols = +$("sColumns").value;
  if (cols > 1) p.columns = cols;
  else delete p.columns;
  const header = $("sHeader").value.trim();
  if (header !== was.header) {
    if (header) p.header = [{ type: "paragraph", id: "pg-header", content: [{ text: header }], style: NOTE_STYLE }];
    else delete p.header;
  }
  const footer = $("sFooter").value.trim();
  const numbers = $("sNumbers").value;
  if (footer !== was.footer || numbers !== was.numbers) {
    const spans = footer ? [{ text: footer }] : [];
    if (numbers !== "none" && (footer || numbers === "of")) {
      if (footer) spans.push({ text: "   " });
      if (numbers === "of") spans.push({ text: L("صفحة ", "Page ") }, { text: "1", marks: ["page"] }, { text: L(" من ", " of ") }, { text: "1", marks: ["pages"] });
      else spans.push({ text: "1", marks: ["page"] });
    }
    if (spans.length) p.footer = [{ type: "paragraph", id: "pg-footer", content: spans, style: NOTE_STYLE }];
    else delete p.footer;
    if (numbers === "none") p.numbers = false;
    else delete p.numbers;
  }
  const first = Math.max(0, Math.round(+$("sFirst").value || 0));
  if (first !== 1) p.first_number = first;
  else delete p.first_number;
  state.page = Object.keys(p).length ? p : null;
  state.unsaved = true;
  rebuild();
  toast(L("اتطبّق إعداد الصفحة", "Page setup applied"));
}

// Exposed for automated tests.
window.tmoCreate = { state, rebuild, loadImport, addPictures, selectedBlocks, applySetup, openSetup };

start();
