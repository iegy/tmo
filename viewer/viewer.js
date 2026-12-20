// Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
// SPDX-License-Identifier: Apache-2.0

// TMO web viewer. All parsing, checking and drawing happens in WebAssembly
// (crates/tmo-wasm); this file only builds the page and handles input.
// Nothing is sent over the network except fetching the viewer itself and,
// on request, the bundled sample.

import "./app.js";
import init, { TmoDocument, isEncrypted } from "./pkg/tmo_wasm.js";
import { textSpans, preparePrint, printDocument, printReady, cleanupPrint } from "./print.js";
import { renderBlocks, headings } from "./content.js";
import { isDesktop, saveFile, openLink, watchOpened } from "./desktop.js";
import { handOff, takeHandOff } from "./handoff.js";
import { L, LOCALE, translatePage, languageLink } from "./i18n.js";

const $ = (id) => document.getElementById(id);
translatePage();
document.querySelector(".credit").append(languageLink());

const nf = new Intl.NumberFormat(LOCALE);
const n = (v) => nf.format(v);
const PT_TO_PX = 96 / 72;
const ZOOMS = [0.5, 0.67, 0.8, 0.9, 1, 1.1, 1.25, 1.5, 1.75, 2, 2.5, 3];

const state = {
  doc: null,
  info: null,
  pages: [],      // { el, w, h, layer, lines, spans, drawn }
  zoom: 1,
  fit: true,
  hits: [],
  hit: -1,
  observer: null,
  mode: "pages",  // "pages" or "read"
  readSize: 19,   // reading mode text size, px
  imageUrls: [],
  readHits: [],   // reading mode search: Range objects
  fields: [],     // form fields of the open document
  answers: {},    // what the reader filled in, by field name
};

const READ_SIZES = [14, 15, 16, 17, 18, 19, 20, 22, 24, 27, 30, 34];
const MODE_KEY = "tmo-viewer-mode";

const ready = init();
// In the desktop app, the files the system opens with it.
ready.then(() => watchOpened((bytes, name) => openBytes(bytes, name)));

// ---------------------------------------------------------------- opening

async function openBytes(bytes, name) {
  await ready;
  if (isEncrypted(bytes)) {
    showUnlock(bytes, name);
    return;
  }
  let doc;
  try {
    doc = new TmoDocument(bytes);
  } catch (e) {
    showError(L(`تعذّر فتح «${name}»: ${messageOf(e)}`, `Could not open “${name}”: ${messageOf(e)}`));
    return;
  }
  adopt(doc, name, bytes);
}

function adopt(doc, name, bytes, password = null) {
  if (state.doc) state.doc.free();
  if (state.lockedForm) state.lockedForm.free();
  state.lockedForm = null;
  cleanupPrint();
  state.doc = doc;
  state.bytes = bytes;
  // A locked form's answers are saved locked again, with the same password:
  // it stays in this page's memory while the document is open, no longer.
  state.password = password;
  state.info = JSON.parse(doc.info());
  state.name = name;
  $("error").hidden = true;
  hideUnlock();
  buildDocument(name);
}

function messageOf(e) {
  const m = String(e && e.message ? e.message : e);
  if (/magic|not a TMO/i.test(m)) return L("هذا ليس ملف TMO.", "This is not a TMO file.");
  if (/crc|checksum/i.test(m)) return L("الملف تالف أو تم تعديله: أحد الأجزاء لا يطابق رمز التحقق الخاص به.", "The file is damaged or was altered: a part of it does not match its checksum.");
  if (/wrong password/i.test(m)) return L("كلمة السر غير صحيحة، أو تم تعديل الملف المشفّر.", "Wrong password, or the locked file was altered.");
  return L(`الملف غير صالح (${m}).`, `The file is not valid (${m}).`);
}

function showError(text) {
  hideUnlock();
  if (state.doc) {
    // Keep the open document on screen.
    restoreDocument();
    toast(text, 6000);
    return;
  }
  const el = $("error");
  el.textContent = text;
  el.hidden = false;
  $("welcome").hidden = false;
}

// Shows the welcome area alone, hiding any open document's chrome.
function showWelcome() {
  $("welcome").hidden = false;
  for (const id of ["pages", "tools", "seal", "side"]) $(id).hidden = true;
}

function restoreDocument() {
  $("welcome").hidden = true;
  for (const id of ["pages", "tools", "seal"]) $(id).hidden = false;
  toggleSide(window.innerWidth > 760);
}

// ------------------------------------------------------------ password

let locked = null; // { bytes, name } waiting for a password

function showUnlock(bytes, name) {
  locked = { bytes, name };
  $("error").hidden = true;
  $("intro").hidden = true;
  $("unlock").hidden = false;
  $("unlockName").textContent = `«${name}»`;
  setUnlockStatus("");
  showWelcome();
  $("password").value = "";
  $("password").focus();
}

function hideUnlock() {
  locked = null;
  $("unlock").hidden = true;
  $("intro").hidden = false;
  $("password").value = "";
}

function setUnlockStatus(text, bad = false) {
  const el = $("unlockStatus");
  el.textContent = text;
  el.classList.toggle("bad", bad);
}

$("unlock").addEventListener("submit", async (e) => {
  e.preventDefault();
  if (!locked) return;
  const password = $("password").value;
  if (!password) return;
  $("unlockBtn").disabled = true;
  setUnlockStatus(L("جارٍ فك التشفير…", "Unlocking…"));
  // Let the status paint: deriving the key takes about a second.
  await new Promise((r) => setTimeout(r, 30));
  try {
    const doc = TmoDocument.withPassword(locked.bytes, password);
    adopt(doc, locked.name, locked.bytes, password);
  } catch (err) {
    setUnlockStatus(messageOf(err), true);
    $("password").select();
  } finally {
    $("unlockBtn").disabled = false;
  }
});

$("unlockCancel").addEventListener("click", () => {
  hideUnlock();
  if (state.doc) restoreDocument();
});

// ----------------------------------------------------------- signatures

const SIG_STATES = {
  valid: L("توقيع صالح", "Valid signature"),
  modified_after_signing: L("صالح، لكن الملف عُدّل بعد التوقيع", "Valid, but the file changed after signing"),
  invalid: L("توقيع غير صالح", "Invalid signature"),
};
const CHANGE_NAMES = { added: L("أُضيف", "added"), changed: L("تغيّر", "changed"), removed: L("حُذف", "removed") };

// The overall trust level: "bad" > "warn" > "signed" > "plain".
function trustLevel(sigs) {
  if (sigs.some((s) => !s.removed && s.status.kind === "invalid")) return "bad";
  if (sigs.some((s) => s.removed || s.status.kind !== "valid")) return "warn";
  return sigs.length ? "signed" : "plain";
}

function sigClass(s) {
  if (s.status.kind === "invalid") return "bad";
  if (s.removed || s.status.kind !== "valid") return "warn";
  return "";
}

const SEAL_ICONS = {
  ok: "M13.5 20.5l4.5 4.5 8.5-9",
  warn: "M20 12v10M20 27.5v.5",
  bad: "M14.5 14.5l11 11M25.5 14.5l-11 11",
};

async function openFile(file) {
  if (!file) return;
  const buf = new Uint8Array(await file.arrayBuffer());
  openBytes(buf, file.name);
}

async function openUrl(url, name) {
  try {
    const res = await fetch(url);
    if (!res.ok) throw new Error(res.status);
    await openBytes(new Uint8Array(await res.arrayBuffer()), name);
    return true;
  } catch {
    return false;
  }
}

async function openSample(file = "report-ar.tmo") {
  for (const url of [file, `../examples/${file}`]) {
    if (await openUrl(url, file)) return;
  }
  showError(L("ملف المثال غير موجود بجانب العارض.", "The sample file is not next to the viewer."));
}

// ------------------------------------------------------------- building

function buildDocument(name) {
  const { doc, info } = state;
  const count = doc.pageCount();
  document.title = `${info.title || name} — ${L("عارض TMO", "TMO Viewer")}`;
  // The document's language marks its pages and title, not the interface.
  $("pages").lang = info.lang || "";
  $("docTitle").lang = info.lang || "";
  $("docTitle").textContent = info.title || name;
  $("welcome").hidden = true;
  $("pages").hidden = false;
  $("tools").hidden = false;
  $("side").hidden = window.innerWidth <= 760;
  $("toggleSide").setAttribute("aria-expanded", String(!$("side").hidden));
  $("pageTotal").textContent = n(count);

  const seal = $("seal");
  seal.hidden = false;
  const level = trustLevel(info.signatures);
  const valid = info.signatures.filter((s) => s.status.kind === "valid" && !s.removed);
  const names = [...new Set(valid.map((s) => s.signer).filter(Boolean))];
  const [title, detail] = {
    plain: [L("ملف سليم", "File intact"), L(`${n(info.chunks.length)} أجزاء متحقق منها`, `${n(info.chunks.length)} parts checked`)],
    signed: [L("موقّع وسليم", "Signed and intact"), names.length ? names.join(L("، ", ", ")) : L(`${n(valid.length)} توقيع`, `${n(valid.length)} signature${valid.length === 1 ? "" : "s"}`)],
    warn: [L("عُدّل بعد التوقيع", "Changed after signing"), L("التوقيع يخص نسخة سابقة", "The signature covers an earlier version")],
    bad: [L("توقيع غير صالح", "Invalid signature"), L("لا تثق في محتوى هذا الملف", "Do not trust this file’s content")],
  }[level];
  seal.querySelector("strong").textContent = title;
  $("sealDetail").textContent = (info.encrypted ? L("مشفّر · ", "Locked · ") : "") + detail;
  seal.classList.toggle("warn", level === "warn");
  seal.classList.toggle("bad", level === "bad");
  seal.querySelector(".tick").setAttribute("d", SEAL_ICONS[level === "warn" ? "warn" : level === "bad" ? "bad" : "ok"]);
  seal.setAttribute("aria-label", `${title}: ${$("sealDetail").textContent}`);
  seal.classList.remove("stamp");
  void seal.offsetWidth;
  seal.classList.add("stamp");

  const pagesEl = $("pages");
  pagesEl.textContent = "";
  if (state.observer) state.observer.disconnect();
  state.pages = [];
  state.hits = [];
  state.hit = -1;
  $("searchHits").textContent = "";

  buildForm();
  buildReading();

  for (let i = 0; i < count; i++) {
    const [w, h] = doc.pageSize(i);
    const el = document.createElement("div");
    el.className = "page";
    el.dataset.index = i;
    el.setAttribute("aria-label", L(`صفحة ${n(i + 1)}`, `Page ${n(i + 1)}`));
    const layer = document.createElement("div");
    layer.className = "layer";
    layer.style.width = `${w}px`;
    layer.style.height = `${h}px`;
    const label = document.createElement("div");
    label.className = "label";
    label.textContent = `${n(i + 1)} / ${n(count)}`;
    el.append(layer, label);
    pagesEl.append(el);
    const lines = JSON.parse(doc.textLayer(i));
    state.pages.push({ el, w, h, layer, lines, spans: [], drawn: false });
  }

  layoutPages();
  state.pages.forEach(buildTextLayer);

  state.observer = new IntersectionObserver(onVisible, {
    root: $("desk"),
    rootMargin: "800px 0px",
  });
  state.pages.forEach((p) => state.observer.observe(p.el));

  buildOutline();
  buildInfo();
  buildExtras();
  // A document without fixed pages is read as text; otherwise the last
  // choice wins, and small screens start with the text.
  $("readMode").hidden = count === 0;
  let saved = null;
  try {
    saved = localStorage.getItem(MODE_KEY);
  } catch {
    saved = null;
  }
  const narrow = window.matchMedia("(max-width: 600px)").matches;
  setMode(count === 0 ? "read" : saved || (narrow ? "read" : "pages"));
  fitBar();
  $("desk").scrollTop = 0;
  $("desk").focus({ preventScroll: true });
}

// The toolbar takes the roomiest of its forms that fits (see viewer.css).
const BAR_STEPS = ["icons", "tight", "tighter", "tightest"];
function fitBar() {
  const bar = document.querySelector(".bar");
  const tools = $("tools");
  if (tools.hidden) return;
  bar.classList.remove(...BAR_STEPS);
  const seal = $("seal");
  const crowded = () => {
    if (tools.scrollWidth > tools.clientWidth + 1) return true;
    if (seal.hidden) return false;
    // In right-to-left order the seal sits after (to the left of) the tools.
    const kids = [...tools.children].filter((k) => k.offsetParent);
    const left = Math.min(...kids.map((k) => k.getBoundingClientRect().left));
    return seal.getBoundingClientRect().right > left;
  };
  for (const step of BAR_STEPS) {
    if (!crowded()) return;
    bar.classList.add(step);
  }
}
window.addEventListener("resize", fitBar);
new ResizeObserver(() => fitBar()).observe($("searchHits"));

function onVisible(entries) {
  for (const e of entries) {
    if (!e.isIntersecting) continue;
    const p = state.pages[+e.target.dataset.index];
    if (p.drawn) continue;
    p.drawn = true;
    const holder = document.createElement("div");
    // The SVG comes from our own renderer: paths, rects and validated colours.
    holder.innerHTML = state.doc.pageSvg(+e.target.dataset.index);
    const svg = holder.firstElementChild;
    svg.classList.add("drawing");
    svg.removeAttribute("width");
    svg.removeAttribute("height");
    svg.setAttribute("aria-hidden", "true");
    // Links become real links above the text layer, so they can be clicked.
    for (const a of svg.querySelectorAll("a.tmo-link")) {
      const r = a.querySelector("rect");
      const href = a.getAttribute("data-href") || "";
      a.remove();
      if (!r) continue;
      const link = document.createElement("a");
      link.className = "page-link";
      link.href = href.startsWith("#") ? "#" : href;
      link.title = href.startsWith("#") ? L("انتقل داخل المستند", "Go to this place in the document") : href;
      for (const [k, attr] of [["left", "x"], ["top", "y"], ["width", "width"], ["height", "height"]]) {
        link.style[k] = `${parseFloat(r.getAttribute(attr)) || 0}px`;
      }
      link.addEventListener("click", (e) => followLink(e, href));
      p.layer.append(link);
    }
    p.el.prepend(svg);
    addControls(p, +e.target.dataset.index);
  }
}

// ---------------------------------------------------------------- forms

function buildForm() {
  state.fields = [];
  state.answers = {};
  try {
    state.fields = JSON.parse(state.doc.fields());
  } catch {}
  for (const f of state.fields) if (f.value != null) state.answers[f.name] = f.value;
  $("saveForm").hidden = state.fields.length === 0;
}

/** Real controls over the boxes the page leaves for fields. Nothing here
 *  runs the document's code: the answers are plain values. */
function addControls(p, index) {
  for (const f of state.fields) {
    for (const b of f.boxes) {
      if (b.page !== index) continue;
      let el;
      if (f.kind === "checkbox") {
        el = document.createElement("input");
        el.type = "checkbox";
        el.checked = state.answers[f.name] === true;
        el.addEventListener("change", () => (state.answers[f.name] = el.checked));
      } else if (f.kind === "choice") {
        el = document.createElement("select");
        el.append(new Option("", ""));
        for (const o of f.options) el.append(new Option(o, o));
        el.value = state.answers[f.name] || "";
        el.addEventListener("change", () => (state.answers[f.name] = el.value));
      } else {
        el = document.createElement(f.kind === "multiline" ? "textarea" : "input");
        if (f.kind === "text") el.type = "text";
        if (f.max_length) el.maxLength = f.max_length;
        el.value = state.answers[f.name] || "";
        el.addEventListener("input", () => (state.answers[f.name] = el.value));
      }
      el.className = "field-ctl";
      el.dataset.field = f.name;
      el.setAttribute("aria-label", f.label);
      if (f.required) el.required = true;
      if (state.info && state.info.rtl) el.dir = "rtl";
      el.style.left = `${b.x}px`;
      el.style.top = `${b.y}px`;
      el.style.width = `${b.w}px`;
      el.style.height = `${b.h}px`;
      el.style.fontSize = `${Math.max(8, Math.min(b.h * 0.55, 14))}px`;
      p.layer.append(el);
    }
  }
}

/** Shows the same answers in every control of the document, whichever mode
 *  made them. */
function syncFields() {
  for (const el of document.querySelectorAll("[data-field]")) {
    const v = state.answers[el.dataset.field];
    if (el.type === "checkbox") el.checked = v === true;
    else el.value = v || "";
  }
}

/** The open document with what the reader filled in. A locked one is
 *  filled in and locked again with its password, by the create module
 *  (the viewer's own module cannot lock). */
async function filledBytes() {
  const answers = JSON.stringify(state.answers);
  if (!state.info.encrypted) return state.doc.fill(answers);
  return (await lockedForm()).fill(answers);
}

/** The open locked document, opened by the create module. */
async function lockedForm() {
  if (!state.lockedForm) {
    const m = await loadCreateModule();
    state.lockedForm = m.TmoDocument.withPassword(state.bytes, state.password);
  }
  return state.lockedForm;
}

function missingRequired() {
  return state.fields.filter((f) => {
    if (!f.required) return false;
    const v = state.answers[f.name];
    return f.kind === "checkbox" ? v !== true : !v;
  });
}

// Saves a file; resolves to false when it was not saved (the desktop app's
// save dialog was cancelled, or writing failed).
async function download(bytes, type, name) {
  if (isDesktop) {
    try {
      return (await saveFile(bytes, name)) !== false;
    } catch (e) {
      toast(L(`تعذّر الحفظ: ${e}`, `Could not save: ${e}`), 5000);
      return false;
    }
  }
  const url = URL.createObjectURL(new Blob([bytes], { type }));
  const a = document.createElement("a");
  a.href = url;
  a.download = name;
  document.body.append(a);
  a.click();
  a.remove();
  setTimeout(() => URL.revokeObjectURL(url), 10000);
  return true;
}

$("saveForm").addEventListener("click", async () => {
  const missing = missingRequired();
  if (missing.length) {
    toast(L(`حقول مطلوبة لم تُملأ: ${missing.map((f) => f.label).join("، ")}`, `Required fields not filled in: ${missing.map((f) => f.label).join(", ")}`), 5000);
    return;
  }
  const locked = state.info.encrypted;
  // Locking again derives the key from the password: about a second.
  if (locked) toast(L("جارٍ قفل النسخة المعبّأة بكلمة السر…", "Locking the filled-in copy with the password…"), 10000);
  try {
    const name = (state.name || "document.tmo").replace(/\.tmo$/i, "") + L("-معبأ.tmo", "-filled.tmo");
    const bytes = await filledBytes();
    if (await download(bytes, "application/octet-stream", name)) {
      const signed = locked && state.info.signatures && state.info.signatures.length;
      toast(locked
        ? signed
          ? L("حُفظت نسخة معبّأة، مقفولة بنفس كلمة السر. الأصل لم يتغير، وتوقيعاته تبقى عليه وحده، لأن القفل من جديد يصنع ملفًا جديدًا", "Saved a filled-in copy, locked with the same password. The original is unchanged; its signatures stay on it only, since locking again makes a new file")
          : L("حُفظت نسخة معبّأة، مقفولة بنفس كلمة السر. الأصل لم يتغير", "Saved a filled-in copy, locked with the same password. The original is unchanged")
        : L("حُفظت نسخة معبّأة. الأصل لم يتغير، والتوقيعات القديمة ما زالت صالحة", "Saved a filled-in copy. The original is unchanged, and its signatures still hold"), locked ? 6000 : 2200);
    }
  } catch (e) {
    toast(L(`تعذّر الحفظ: ${messageOf(e)}`, `Could not save: ${messageOf(e)}`), 5000);
  }
});

/** The document to export: with the answers, when there are any. A locked
 *  one needs the create module, which is loaded for forms anyway. */
async function exportDoc() {
  if (!Object.keys(state.answers).length) return { doc: state.doc, free: false };
  if (state.info.encrypted) return { doc: (await lockedForm()).filled(JSON.stringify(state.answers)), free: true };
  return { doc: new TmoDocument(await filledBytes()), free: true };
}

/** A link on a page: a place in the document, or an address shown first. */
function followLink(e, href) {
  e.preventDefault();
  if (href.startsWith("#")) {
    const id = href.slice(1);
    for (let i = 0; i < state.pages.length; i++) {
      const line = state.pages[i].lines.find((l) => l.block === id);
      if (line) return goTo(i, line.top);
    }
    return;
  }
  if (!/^(https?:|mailto:)/i.test(href)) return;
  // Links are data (spec §5): the address is shown and opened only on
  // the reader's say-so.
  if (window.confirm(L(`فتح هذا الرابط؟\n\n${href}`, `Open this link?\n\n${href}`))) {
    if (isDesktop) openLink(href).catch(() => {});
    else window.open(href, "_blank", "noopener,noreferrer");
  }
}

// The text layer is built in page units (1 unit = 1 pt) and scaled as a
// whole, so zooming never has to re-measure.
function buildTextLayer(p) {
  p.spans = textSpans(p.lines);
  p.layer.append(...p.spans);
}

function layoutPages() {
  if (!state.pages.length) return;
  if (state.fit) {
    const avail = $("desk").clientWidth - (window.innerWidth <= 760 ? 16 : 48);
    const widest = Math.max(...state.pages.map((p) => p.w));
    state.zoom = Math.max(0.25, Math.min(2, avail / (widest * PT_TO_PX)));
  }
  const s = state.zoom * PT_TO_PX;
  for (const p of state.pages) {
    p.el.style.width = `${p.w * s}px`;
    p.el.style.height = `${p.h * s}px`;
    p.layer.style.transform = `scale(${s})`;
  }
  if (state.mode === "read") return;
  $("zoomLabel").textContent = `${n(Math.round(state.zoom * 100))}${L("٪", "%")}`;
  $("zoomLabel").setAttribute("aria-label", state.fit ? L("التكبير: ملاءمة العرض", "Zoom: fit to width") : L("ملاءمة العرض", "Fit to width"));
  redrawHits();
}

function setZoom(z) {
  const desk = $("desk");
  const ratio = desk.scrollTop / Math.max(1, desk.scrollHeight);
  state.fit = false;
  state.zoom = z;
  layoutPages();
  desk.scrollTop = ratio * desk.scrollHeight;
}

function stepZoom(dir) {
  if (state.mode === "read") {
    const i = READ_SIZES.indexOf(state.readSize);
    const next = READ_SIZES[Math.max(0, Math.min(READ_SIZES.length - 1, i + dir))];
    setReadSize(next);
    return;
  }
  const z = state.zoom;
  const next = dir > 0 ? ZOOMS.find((v) => v > z + 0.01) : [...ZOOMS].reverse().find((v) => v < z - 0.01);
  if (next) setZoom(next);
}

// ------------------------------------------------------------ navigation

function currentPage() {
  const desk = $("desk");
  const mid = desk.scrollTop + desk.clientHeight / 3;
  let idx = 0;
  for (const p of state.pages) {
    if (p.el.offsetTop <= mid) idx = +p.el.dataset.index;
  }
  return idx;
}

function goTo(index, topPt = 0) {
  const p = state.pages[Math.max(0, Math.min(state.pages.length - 1, index))];
  if (!p) return;
  const s = state.zoom * PT_TO_PX;
  $("desk").scrollTo({ top: p.el.offsetTop + topPt * s - 20 });
}

$("desk").addEventListener("scroll", () => {
  if (document.activeElement !== $("pageInput")) $("pageInput").value = n(currentPage() + 1);
}, { passive: true });

function parseNumber(s) {
  const western = s.replace(/[٠-٩]/g, (d) => "٠١٢٣٤٥٦٧٨٩".indexOf(d));
  return parseInt(western, 10);
}

$("pageInput").addEventListener("change", (e) => {
  const v = parseNumber(e.target.value);
  if (v >= 1) goTo(v - 1);
  e.target.value = n(currentPage() + 1);
});
$("pageInput").addEventListener("focus", (e) => e.target.select());

// --------------------------------------------------------------- outline

function buildOutline() {
  const box = $("outline");
  box.textContent = "";
  let items;
  try {
    items = JSON.parse(state.doc.outline());
  } catch {
    // No fixed pages: the headings of the content, without page numbers.
    items = headings(state.content.blocks);
  }
  if (!items.length) {
    const p = document.createElement("p");
    p.className = "empty-note";
    p.textContent = L("لا توجد عناوين في هذا المستند.", "This document has no headings.");
    box.append(p);
    return;
  }
  for (const it of items) {
    const b = document.createElement("button");
    b.className = "outline-item";
    b.dataset.level = it.level;
    const pg = document.createElement("span");
    pg.className = "pg";
    pg.textContent = it.page === undefined ? "" : n(it.page + 1);
    b.append(pg, document.createTextNode(it.text));
    b.addEventListener("click", () => {
      if (state.mode === "read") {
        const el = $("reading").querySelector(`[data-block="${CSS.escape(it.block)}"]`);
        if (el) $("desk").scrollTo({ top: el.offsetTop - 16 });
      } else {
        goTo(it.page, it.top);
      }
      if (window.innerWidth <= 760) toggleSide(false);
    });
    box.append(b);
  }
}

// ------------------------------------------------------------------ info

function sizeText(bytes) {
  if (bytes < 1024) return `${n(bytes)} ${L("بايت", "bytes")}`;
  if (bytes < 1024 * 1024) return `${n(Math.round(bytes / 102.4) / 10)} ${L("ك.ب", "KB")}`;
  return `${n(Math.round(bytes / 104857.6) / 10)} ${L("م.ب", "MB")}`;
}

const CHUNK_NAMES = {
  MANI: L("البيان", "Manifest"),
  CONT: L("المحتوى", "Content"),
  LAYT: L("تخطيط الصفحات", "Page layout"),
  FONT: L("خط مضمّن", "Embedded font"),
  IMAG: L("صورة", "Picture"),
  meta: L("البيانات الوصفية", "Metadata"),
  anno: L("تعليقات", "Notes"),
  form: L("نموذج", "Form"),
  sign: L("توقيع", "Signature"),
  LOCK: L("قفل التشفير", "Lock"),
};

function buildInfo() {
  const { info } = state;
  const box = $("info");
  box.textContent = "";

  const level = trustLevel(info.signatures);
  const verdict = document.createElement("div");
  verdict.className = `verdict ${level === "warn" || level === "bad" ? level : ""}`;
  const icon = { warn: "M12 6v8M12 18v.5", bad: "M7 7l10 10M17 7L7 17" }[level] || "M5 12.5l4.5 4.5L19 7.5";
  verdict.innerHTML = `<svg width="22" height="22" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="${icon}"/></svg>`;
  const vt = document.createElement("div");
  const strong = document.createElement("strong");
  const span = document.createElement("span");
  const crc = L(`تحقّقنا من ${n(info.chunks.length)} أجزاء برمز CRC-32، وكلها مطابقة.`, `All ${n(info.chunks.length)} parts match their CRC-32 checksums.`);
  [strong.textContent, span.textContent] = {
    plain: [L("الملف سليم", "The file is intact"), L(`${crc} المستند اجتاز فحص البنية أيضًا.`, `${crc} The document also passed the structure checks.`)],
    signed: [L("موقّع وسليم", "Signed and intact"), L(`كل توقيع يغطي المستند كما هو الآن، بلا أي تعديل بعده. ${crc}`, `Every signature covers the document as it is now, with nothing changed after it. ${crc}`)],
    warn: [L("عُدّل بعد التوقيع", "Changed after signing"), L("التوقيع نفسه صحيح، لكنه يخص نسخة سابقة من الملف، وأُضيف أو تغيّر شيء بعده. التفاصيل في قائمة التوقيعات.", "The signature itself is valid, but it covers an earlier version of the file, and something was added or changed since. The list of signatures has the details.")],
    bad: [L("توقيع غير صالح", "Invalid signature"), L("يوجد توقيع لا يطابق محتوى الملف: إما زُوّر أو عُدّل الملف بطريقة تخفي التعديل. لا تثق في هذا المحتوى.", "A signature does not match the file’s content: it was forged, or the file was changed in a way that hides the change. Do not trust this content.")],
  }[level];
  vt.append(strong, span);
  verdict.append(vt);
  box.append(verdict);

  const facts = document.createElement("dl");
  facts.className = "facts";
  const add = (k, v) => {
    if (v === undefined || v === null || v === "" || (Array.isArray(v) && !v.length)) return;
    const dt = document.createElement("dt");
    dt.textContent = k;
    const dd = document.createElement("dd");
    dd.textContent = Array.isArray(v) ? v.join(L("، ", ", ")) : v;
    facts.append(dt, dd);
  };
  add(L("العنوان", "Title"), info.title);
  add(L("المؤلف", "Author"), info.authors);
  add(L("الموضوع", "Subject"), info.subject);
  add(L("الكلمات", "Keywords"), info.keywords);
  add(L("الإنشاء", "Created"), info.created);
  add(L("اللغة", "Language"), info.lang);
  add(L("الاتجاه", "Direction"), info.rtl ? L("من اليمين لليسار", "Right to left") : L("من اليسار لليمين", "Left to right"));
  add(L("الصفحات", "Pages"), info.fixed ? n(info.pages) : L("مرنة (reflow)", "Flowing (reflow)"));
  add(L("الخطوط", "Fonts"), L(`${n(info.fonts)} مضمّنة`, `${n(info.fonts)} embedded`));
  add(L("المراجعات", "Revisions"), n(info.revisions));
  add(L("الحجم", "Size"), sizeText(info.file_size));
  add(L("الإصدار", "Version"), `TMO ${info.format_version}`);
  add(L("أنشأه", "Made with"), info.generator);
  if (info.encrypted) add(L("التشفير", "Encryption"), L("AES-256-GCM بكلمة سر، وفُك داخل المتصفح", "AES-256-GCM with a password, unlocked in your browser"));
  box.append(facts);

  const edit = document.createElement("button");
  edit.className = "edit-doc";
  edit.type = "button";
  edit.textContent = L("عدّل المستند ده", "Edit this document");
  edit.addEventListener("click", editDocument);
  const editNote = document.createElement("p");
  editNote.className = "empty-note";
  editNote.textContent = info.signatures.length
    ? L("بيفتح في صفحة الكتابة. التعديل بيعمل مستند جديد، والتوقيعات مبتتنقلش له.", "Opens in the editor. Editing makes a new document; the signatures do not carry over.")
    : L("بيفتح في صفحة الكتابة، وتنزّل منه ملف جديد.", "Opens in the editor, where you can download a new file.");
  box.append(edit, editNote);

  if (info.signatures.length) {
    const hs = document.createElement("h2");
    hs.className = "info-h";
    hs.textContent = L("التوقيعات", "Signatures");
    const list = document.createElement("ul");
    list.className = "sigs";
    for (const s of info.signatures) list.append(signatureItem(s));
    const note = document.createElement("p");
    note.className = "empty-note";
    note.textContent = L("اسم الموقّع يكتبه الموقّع نفسه. الثقة تأتي من البصمة: قارنها بالبصمة التي يعطيك إياها صاحب التوقيع.", "Signers type their own names. Trust comes from the fingerprint: compare it with the one the signer gives you.");
    box.append(hs, list, note);
  }

  const h1 = document.createElement("h2");
  h1.className = "info-h";
  h1.textContent = L("ما يضمنه هذا الملف", "What this file guarantees");
  const promises = document.createElement("ul");
  promises.className = "promises";
  for (const t of [
    L("لا يحتوي على أي كود قابل للتنفيذ؛ صيغة TMO لا تدعم السكربتات أصلًا.", "It holds no code that can run; the TMO format has no scripts at all."),
    L("يُعرض بالخطوط المضمّنة فيه فقط، فيبدو متطابقًا على كل الأجهزة.", "It is drawn only with the fonts inside it, so it looks the same on every device."),
    L("النص محفوظ بترتيبه المنطقي، فالنسخ والبحث يعطيان النص الصحيح.", "The text is kept in reading order, so copying and searching give the right text."),
    L("فُتح بالكامل داخل متصفحك، ولم يُرسل إلى أي خادم.", "It was opened entirely inside your browser and sent to no server."),
    ...(info.encrypted ? [L("كلمة السر استُخدمت داخل جهازك فقط، ولم تُحفظ.", "The password was used only on your device and was not kept.")] : []),
  ]) {
    const li = document.createElement("li");
    li.textContent = t;
    promises.append(li);
  }
  box.append(h1, promises);

  const h2 = document.createElement("h2");
  h2.className = "info-h";
  h2.textContent = L("أجزاء الملف", "Parts of the file");
  const table = document.createElement("table");
  table.className = "chunks";
  table.innerHTML = L("<thead><tr><th>الجزء</th><th></th><th class=n>الحجم</th></tr></thead>", "<thead><tr><th>Part</th><th></th><th class=n>Size</th></tr></thead>");
  const tb = document.createElement("tbody");
  for (const c of info.chunks) {
    const tr = document.createElement("tr");
    const a = document.createElement("td");
    a.innerHTML = "<code></code>";
    a.firstChild.textContent = c.id ? `${c.type} ${c.id}` : c.type;
    const b = document.createElement("td");
    b.textContent = CHUNK_NAMES[c.type] || "";
    b.dir = "rtl";
    const d = document.createElement("td");
    d.className = "n";
    d.textContent = fmtBytes(c.raw);
    d.title = c.encoding === "zstd" ? L(`مضغوط (zstd): ${fmtBytes(c.stored)}`, `Compressed (zstd): ${fmtBytes(c.stored)}`) : L("غير مضغوط", "Not compressed");
    tr.append(a, b, d);
    tb.append(tr);
  }
  table.append(tb);
  box.append(h2, table);
}

function reasonText(r) {
  if (/does not match/.test(r)) return L("التوقيع لا يطابق محتوى الملف ولا اسم الموقّع ووقته.", "The signature does not match the file’s content, or the signer’s name and time.");
  if (/malformed|unreadable/.test(r)) return L("بيانات التوقيع تالفة.", "The signature data is damaged.");
  if (/unknown algorithm/.test(r)) return L("خوارزمية توقيع غير معروفة.", "Unknown signature algorithm.");
  if (/revision/.test(r)) return L("يشير إلى مراجعة غير موجودة في الملف.", "It points to a revision the file does not have.");
  if (/key/.test(r)) return L("المفتاح العام غير صالح.", "The public key is not valid.");
  return r;
}

function signatureItem(s) {
  const li = document.createElement("li");
  li.className = `sig ${sigClass(s)}`;
  const line = (cls, text) => {
    const el = document.createElement("span");
    el.className = cls;
    el.textContent = text;
    li.append(el);
    li.append(document.createElement("br"));
    return el;
  };
  line("state", s.removed && s.status.kind === "valid" ? L("توقيع صالح، لكنه أُزيل", "Valid signature, but removed") : SIG_STATES[s.status.kind]);
  line("who", s.signer || L("(بدون اسم)", "(no name)"));
  if (s.fingerprint) {
    const fp = line("fp", s.fingerprint);
    fp.dir = "ltr";
    fp.title = L("بصمة المفتاح العام", "Public key fingerprint");
  }
  if (s.time) line("muted", L(`الوقت حسب الموقّع: ${s.time.replace("T", " ").replace("Z", " UTC")}`, `Time, as the signer gives it: ${s.time.replace("T", " ").replace("Z", " UTC")}`));
  line("muted", L(`يغطي المراجعة ${n(s.revision)} من ${n(state.info.revisions)}`, `Covers revision ${n(s.revision)} of ${n(state.info.revisions)}`));
  if (s.removed) line("muted", L("أُزيل هذا التوقيع في مراجعة لاحقة.", "This signature was removed in a later revision."));
  if (s.status.kind === "invalid" && s.status.reason) line("muted", reasonText(s.status.reason));
  if (s.changes.length) {
    const ul = document.createElement("ul");
    for (const c of s.changes) {
      const item = document.createElement("li");
      item.textContent = `${CHANGE_NAMES[c.kind] || c.kind}: ${CHUNK_NAMES[c.chunk] || c.chunk}`;
      ul.append(item);
    }
    li.append(ul);
  }
  li.lastChild.tagName === "BR" && li.lastChild.remove();
  return li;
}

function fmtBytes(v) {
  return v < 1024 ? `${v} B` : `${(v / 1024).toFixed(1)} KB`;
}

// ---------------------------------------------------------- reading mode

// The document's content as text that reflows to the screen: headings,
// paragraphs, lists, tables, quotes, code and pictures, without the pages.
function buildReading() {
  for (const url of state.imageUrls) URL.revokeObjectURL(url);
  state.imageUrls = [];
  state.content = JSON.parse(state.doc.contentJson());
  const box = $("reading");
  box.textContent = "";
  box.dir = state.info.rtl ? "rtl" : "ltr";
  box.lang = state.info.lang || "";
  const urls = new Map();
  renderBlocks(box, state.content.blocks, {
    answers: state.answers,
    image: (id) => {
      if (urls.has(id)) return urls.get(id);
      const data = state.doc.imageData(id);
      const type = state.doc.imageType(id);
      const url = data && type ? URL.createObjectURL(new Blob([data], { type })) : null;
      if (url) state.imageUrls.push(url);
      urls.set(id, url);
      return url;
    },
  });
  if (!box.childElementCount) {
    const p = document.createElement("p");
    p.className = "empty-note";
    p.textContent = L("هذا المستند بلا نص.", "This document has no text.");
    box.append(p);
  }
}

function setReadSize(px) {
  state.readSize = px;
  $("reading").style.fontSize = `${px}px`;
  $("zoomLabel").textContent = `${n(Math.round((px / 19) * 100))}${L("٪", "%")}`;
  $("zoomLabel").setAttribute("aria-label", L("حجم النص: رجوع للحجم العادي", "Text size: back to normal"));
}

function setMode(mode, remember = false) {
  const read = mode === "read";
  const desk = $("desk");
  // Keep the reader's place: the heading or block nearest the top.
  const anchor = read ? null : firstVisibleBlock();
  state.mode = read ? "read" : "pages";
  $("pages").hidden = read;
  $("reading").hidden = !read;
  $("pagerGroup").hidden = read;
  $("readMode").setAttribute("aria-pressed", String(read));
  document.body.classList.toggle("is-reading", read);
  if (remember) {
    try {
      localStorage.setItem(MODE_KEY, state.mode);
    } catch {
      // Private mode: the choice lasts for this page only.
    }
  }
  syncFields();
  clearHits();
  if (read) setReadSize(state.readSize);
  else layoutPages();
  const q = $("searchInput").value.trim();
  if (q) search(q);
  if (!read && anchor) {
    const item = JSON.parse(state.doc.outline() || "[]").find((o) => o.block === anchor);
    if (item) goTo(item.page, item.top);
  } else if (read) {
    desk.scrollTop = 0;
  }
}

function firstVisibleBlock() {
  const desk = $("desk");
  for (const el of $("reading").querySelectorAll("h1, h2, h3, h4, h5, h6")) {
    if (el.offsetTop >= desk.scrollTop - 4) return el.dataset.block;
  }
  return null;
}

$("readMode").addEventListener("click", () => setMode(state.mode === "read" ? "pages" : "read", true));

// Search in reading mode: the same folding as on pages, over the text
// nodes of the reading view, shown with the CSS Custom Highlight API where
// the browser has it, and by selecting the current hit otherwise.
function searchReading(query) {
  const q = fold(query.trim()).text;
  if (!q) {
    $("searchHits").textContent = "";
    return;
  }
  const walker = document.createTreeWalker($("reading"), NodeFilter.SHOW_TEXT);
  for (let node = walker.nextNode(); node; node = walker.nextNode()) {
    const f = fold(node.data);
    let at = f.text.indexOf(q);
    while (at !== -1) {
      const range = document.createRange();
      range.setStart(node, f.map[at]);
      range.setEnd(node, f.map[at + q.length - 1] + 1);
      state.hits.push({ range });
      at = f.text.indexOf(q, at + q.length);
    }
  }
  if (!state.hits.length) {
    $("searchHits").textContent = L("لا نتائج", "No matches");
    return;
  }
  if (window.CSS && CSS.highlights && window.Highlight) {
    CSS.highlights.set("tmo-hit", new Highlight(...state.hits.map((h) => h.range)));
  }
  selectHit(0);
}

function selectReadingHit() {
  const h = state.hits[state.hit];
  $("searchHits").textContent = L(`${n(state.hit + 1)} من ${n(state.hits.length)}`, `${n(state.hit + 1)} of ${n(state.hits.length)}`);
  if (window.CSS && CSS.highlights && window.Highlight) {
    CSS.highlights.set("tmo-hit-current", new Highlight(h.range));
  } else {
    const sel = getSelection();
    sel.removeAllRanges();
    sel.addRange(h.range);
  }
  const desk = $("desk");
  const box = h.range.getBoundingClientRect();
  const top = desk.getBoundingClientRect().top;
  desk.scrollTo({ top: desk.scrollTop + box.top - top - desk.clientHeight / 3 });
}

// ---------------------------------------------------------------- search

// Arabic search ignores diacritics and tatweel, and treats the alef and
// yaa/alef-maqsura variants alike.
function fold(s) {
  const out = [];
  const map = [];
  for (let i = 0; i < s.length; i++) {
    let c = s[i];
    if (/[ً-ٰٟـ]/.test(c)) continue;
    if (/[آأإٱ]/.test(c)) c = "ا";
    else if (c === "ى") c = "ي";
    else if (c === "ة") c = "ه";
    out.push(c.toLowerCase());
    map.push(i);
  }
  return { text: out.join(""), map };
}

function search(query) {
  clearHits();
  if (state.mode === "read") {
    searchReading(query);
    return;
  }
  const q = fold(query.trim()).text;
  if (!q) {
    $("searchHits").textContent = "";
    return;
  }
  for (const p of state.pages) {
    p.lines.forEach((line, li) => {
      const f = fold(line.text);
      let at = f.text.indexOf(q);
      while (at !== -1) {
        const start = f.map[at];
        const end = f.map[at + q.length - 1] + 1;
        const hit = { page: p, line: li, start, end, els: [] };
        drawHit(hit);
        state.hits.push(hit);
        at = f.text.indexOf(q, at + q.length);
      }
    });
  }
  if (!state.hits.length) {
    $("searchHits").textContent = L("لا نتائج", "No matches");
    return;
  }
  selectHit(0);
}

function clearHits() {
  for (const h of state.hits) h.els?.forEach((e) => e.remove());
  state.hits = [];
  state.hit = -1;
  if (window.CSS && CSS.highlights) {
    CSS.highlights.delete("tmo-hit");
    CSS.highlights.delete("tmo-hit-current");
  }
}

// Hits are drawn from the character boxes the file itself provides, inside
// the scaled text layer, so they sit exactly on the glyphs at any zoom.
function drawHit(h) {
  const line = h.page.lines[h.line];
  // UTF-16 offsets → character (code point) indices.
  const cps = Array.from(line.text);
  const cpIndex = [];
  let u = 0;
  cps.forEach((c, i) => {
    for (let k = 0; k < c.length; k++) cpIndex[u + k] = i;
    u += c.length;
  });
  const a = cpIndex[h.start];
  const b = cpIndex[h.end - 1];
  let x0 = Infinity;
  let x1 = -Infinity;
  for (let i = a; i <= b; i++) {
    const [l, r] = line.boxes[i] || [0, 0];
    if (r > l) {
      x0 = Math.min(x0, l);
      x1 = Math.max(x1, r);
    }
  }
  if (!(x1 > x0)) return;
  const d = document.createElement("div");
  d.className = "hl";
  d.style.left = `${x0}px`;
  d.style.top = `${line.top}px`;
  d.style.width = `${x1 - x0}px`;
  d.style.height = `${line.height}px`;
  h.page.layer.prepend(d);
  h.els.push(d);
}

function redrawHits() {
  if (state.hit >= 0) markCurrent();
}

function markCurrent() {
  state.hits.forEach((h, i) => h.els?.forEach((e) => e.classList.toggle("current", i === state.hit)));
}

function selectHit(i) {
  if (!state.hits.length) return;
  state.hit = (i + state.hits.length) % state.hits.length;
  if (state.mode === "read") {
    selectReadingHit();
    return;
  }
  markCurrent();
  const h = state.hits[state.hit];
  $("searchHits").textContent = L(`${n(state.hit + 1)} من ${n(state.hits.length)}`, `${n(state.hit + 1)} of ${n(state.hits.length)}`);
  const line = h.page.lines[h.line];
  const desk = $("desk");
  const s = state.zoom * PT_TO_PX;
  desk.scrollTo({ top: h.page.el.offsetTop + line.top * s - desk.clientHeight / 3 });
}

let lastQuery = "";
$("searchForm").addEventListener("submit", (e) => {
  e.preventDefault();
  const q = $("searchInput").value;
  if (q === lastQuery && state.hits.length) selectHit(state.hit + 1);
  else {
    lastQuery = q;
    search(q);
  }
});
$("searchInput").addEventListener("input", (e) => {
  if (!e.target.value) {
    lastQuery = "";
    clearHits();
    $("searchHits").textContent = "";
  }
});
$("nextHit").addEventListener("click", () => selectHit(state.hit + 1));
$("prevHit").addEventListener("click", () => selectHit(state.hit - 1));

// ------------------------------------------------------------ side panel

function toggleSide(show) {
  const side = $("side");
  const want = show ?? side.hidden;
  side.hidden = !want;
  $("toggleSide").setAttribute("aria-expanded", String(want));
  if (state.fit) layoutPages();
}

function showTab(which) {
  for (const [name, tab] of [["outline", "tabOutline"], ["info", "tabInfo"], ["extras", "tabExtras"]]) {
    $(tab).setAttribute("aria-selected", String(name === which));
    $(name).hidden = name !== which;
  }
}

/** Attached files and the comments readers added (spec §4.7, §4.8). */
function buildExtras() {
  const box = $("extras");
  box.textContent = "";
  let files = [];
  let notes = [];
  try {
    files = JSON.parse(state.doc.attachments());
    notes = JSON.parse(state.doc.annotations());
  } catch {
    // An older module without these: nothing to show.
  }
  $("tabExtras").hidden = !files.length && !notes.length;
  if ($("tabExtras").hidden && $("tabExtras").getAttribute("aria-selected") === "true") showTab("outline");

  const size = (b) => (b < 1024 ? `${n(b)} ${L("بايت", "bytes")}` : b < 1048576 ? `${n(Math.round(b / 1024))} ${L("ك.ب", "KB")}` : `${n(Math.round(b / 104857.6) / 10)} ${L("م.ب", "MB")}`);
  if (files.length) {
    const h = document.createElement("h3");
    h.textContent = L("ملفات مرفقة", "Attached files");
    const hint = document.createElement("p");
    hint.className = "hint";
    hint.textContent = L("تُحفظ كما هي ولا تُفتح ولا تُشغَّل من هنا. افتحها بعد حفظها فقط إن كنت تثق بمصدرها.", "They are saved as they are, never opened or run from here. Open one after saving it only if you trust where it came from.");
    box.append(h, hint);
    const ul = document.createElement("ul");
    ul.className = "attachments";
    for (const f of files) {
      const li = document.createElement("li");
      const name = document.createElement("bdi");
      name.textContent = f.name;
      const meta = document.createElement("small");
      meta.textContent = `${size(f.size)}${f.description ? ` — ${f.description}` : ""}`;
      const save = document.createElement("button");
      save.type = "button";
      save.textContent = L("حفظ", "Save");
      save.addEventListener("click", () => {
        const data = state.doc.attachmentData(f.id);
        if (!data) return;
        // Always as an opaque download, whatever the file claims to be.
        download(data, "application/octet-stream", f.name);
      });
      li.append(name, meta, save);
      ul.append(li);
    }
    box.append(ul);
  }
  if (notes.length) {
    const h = document.createElement("h3");
    h.textContent = L("تعليقات", "Notes");
    box.append(h);
    const kinds = { note: L("تعليق", "Note"), highlight: L("تظليل", "Highlight"), underline: L("تسطير", "Underline"), strike: L("شطب", "Strike-through") };
    const ul = document.createElement("ul");
    ul.className = "notes";
    for (const a of notes) {
      const li = document.createElement("li");
      const who = document.createElement("strong");
      who.textContent = `${kinds[a.kind] || kinds.note}${a.author ? ` — ${a.author}` : ""}`;
      li.append(who);
      if (a.date) {
        const d = document.createElement("small");
        d.textContent = a.date.slice(0, 10);
        li.append(d);
      }
      if (a.text) {
        const p = document.createElement("p");
        p.textContent = a.text;
        li.append(p);
      }
      const go = document.createElement("button");
      go.type = "button";
      go.textContent = L("اذهب إليه", "Go to it");
      go.addEventListener("click", () => {
        for (let i = 0; i < state.pages.length; i++) {
          const line = state.pages[i].lines.find((l) => l.block === a.block);
          if (line) return goTo(i, line.top);
        }
      });
      li.append(go);
      ul.append(li);
    }
    box.append(ul);
  }
}

$("toggleSide").addEventListener("click", () => toggleSide());
$("tabOutline").addEventListener("click", () => showTab("outline"));
$("tabInfo").addEventListener("click", () => showTab("info"));
$("tabExtras").addEventListener("click", () => showTab("extras"));
$("seal").addEventListener("click", () => {
  toggleSide(true);
  showTab("info");
});

// ------------------------------------------------------------- the rest

function toast(text, ms = 2200) {
  const t = $("toast");
  t.textContent = text;
  t.hidden = false;
  clearTimeout(toast.timer);
  toast.timer = setTimeout(() => (t.hidden = true), ms);
}

/** The create module: it has the shaper, so it can draw a form's answers
 * into a PDF. Loaded only for documents with fields. */
let createModule = null;
function loadCreateModule() {
  createModule ||= import("./pkg-create/tmo_wasm.js").then(async (m) => {
    await m.default();
    return m;
  });
  return createModule;
}

async function fetchFont() {
  const res = await fetch("NotoNaskhArabic-Regular.ttf");
  if (!res.ok) throw new Error(L("الخط غير موجود", "The font is missing"));
  return new Uint8Array(await res.arrayBuffer());
}

/** The document as a PDF, filled in as it is now. A form's answers are
 * drawn into their fields, so PDF readers without Arabic fonts of their
 * own still show them; if that cannot be done here, readers draw them. */
async function pdfBytes(name) {
  if (state.fields.length) {
    try {
      const [m, font] = await Promise.all([loadCreateModule(), fetchFont()]);
      const doc = state.info.encrypted
        ? (await lockedForm()).filled(JSON.stringify(state.answers))
        : new m.TmoDocument(await filledBytes());
      try {
        return doc.toPdfWithAnswers(name, font);
      } finally {
        doc.free();
      }
    } catch (e) {
      console.warn("answers left to the PDF reader:", e);
    }
  }
  const out = await exportDoc();
  try {
    return out.doc.toPdf(name);
  } finally {
    if (out.free) out.doc.free();
  }
}

$("savePdf").addEventListener("click", async () => {
  try {
    const name = state.name || "document.tmo";
    const pdf = await pdfBytes(name);
    if (await download(pdf, "application/pdf", name.replace(/\.tmo$/i, "") + ".pdf")) {
      toast(L("نُزّل ملف PDF، والملف الأصلي مرفق داخله", "PDF downloaded, with the original file attached inside it"));
    }
  } catch (e) {
    toast(L(`تعذّر إنشاء PDF: ${e.message || e}`, `Could not make the PDF: ${e.message || e}`));
  }
});

// Printing: each page at its own paper size, as vector drawings, with the
// text kept underneath (see print.js). Ctrl+P goes through the same path.
// A document without fixed pages prints its text, laid out by the browser
// on the chosen paper.
$("printDoc").addEventListener("click", () => {
  if (!state.doc) return;
  const doc = state.doc;
  printDocument(doc, {
    pdf: () => pdfBytes(state.name || "document.tmo"),
  }).then((done) => {
    if (!done) window.print();
  });
});
window.addEventListener("beforeprint", () => {
  if (state.doc && state.doc.pageCount()) {
    if (!printReady()) preparePrint(state.doc);
  } else {
    cleanupPrint();
  }
});

$("copyAll").addEventListener("click", async () => {
  try {
    await navigator.clipboard.writeText(state.doc.plainText());
    toast(L("نُسخ نص المستند كله", "Copied all of the document’s text"));
  } catch {
    toast(L("لم يسمح المتصفح بالنسخ", "The browser did not allow copying"));
  }
});

$("zoomIn").addEventListener("click", () => stepZoom(1));
$("zoomOut").addEventListener("click", () => stepZoom(-1));
$("zoomLabel").addEventListener("click", () => {
  if (state.mode === "read") {
    setReadSize(19);
    return;
  }
  state.fit = true;
  layoutPages();
});

$("fileInput").addEventListener("change", (e) => {
  openFile(e.target.files[0]);
  e.target.value = "";
});
$("openOther").addEventListener("click", () => $("fileInput").click());

// "Edit" hands the file to the create page, which opens it in the editor.
async function editDocument() {
  if (!state.bytes) return;
  try {
    await handOff("edit", state.name || "document.tmo", state.bytes);
  } catch {
    toast(L("المتصفح ده مش سامح نحفظ الملف مؤقتًا. نزّله وافتحه من «فتح ملف» في صفحة الكتابة.", "This browser does not let us keep the file for a moment. Download it, then open it with “Open file” in the editor."), 7000);
    return;
  }
  location.href = "create.html?edit=1";
}
$("editDoc").addEventListener("click", editDocument);
$("openSample").addEventListener("click", () => openSample());
document.querySelectorAll("[data-sample]").forEach((b) =>
  b.addEventListener("click", () => openSample(b.dataset.sample)));

let dragDepth = 0;
window.addEventListener("dragenter", (e) => {
  if (![...e.dataTransfer.types].includes("Files")) return;
  dragDepth++;
  $("drop").hidden = false;
});
window.addEventListener("dragleave", () => {
  if (--dragDepth <= 0) {
    dragDepth = 0;
    $("drop").hidden = true;
  }
});
window.addEventListener("dragover", (e) => e.preventDefault());
window.addEventListener("drop", (e) => {
  e.preventDefault();
  dragDepth = 0;
  $("drop").hidden = true;
  openFile(e.dataTransfer.files[0]);
});

window.addEventListener("keydown", (e) => {
  const mod = e.ctrlKey || e.metaKey;
  if (mod && e.key === "f" && state.doc) {
    e.preventDefault();
    $("searchInput").focus();
    $("searchInput").select();
  } else if (mod && e.key === "o") {
    e.preventDefault();
    $("fileInput").click();
  } else if (mod && (e.key === "=" || e.key === "+") && state.doc) {
    e.preventDefault();
    stepZoom(1);
  } else if (mod && e.key === "-" && state.doc) {
    e.preventDefault();
    stepZoom(-1);
  } else if (mod && e.key === "0" && state.doc) {
    e.preventDefault();
    state.fit = true;
    layoutPages();
  } else if (e.key === "Escape" && document.activeElement === $("searchInput")) {
    $("searchInput").value = "";
    lastQuery = "";
    clearHits();
    $("searchHits").textContent = "";
  }
});

let resizeTimer;
window.addEventListener("resize", () => {
  clearTimeout(resizeTimer);
  resizeTimer = setTimeout(() => state.fit && layoutPages(), 120);
});

// A file handed over by the create page ("Open in the viewer").
const params = new URLSearchParams(location.search);
if (params.get("from") === "create") {
  history.replaceState(null, "", location.pathname);
  takeHandOff("view")
    .then((file) => file && openFile(file))
    .catch(() => showError(L("تعذّر استلام الملف من صفحة الإنشاء.", "Could not receive the file from the editor.")));
}

// Opened from the system: a .tmo file double-clicked, or "Open with", once
// the app is installed (manifest.webmanifest, file_handlers).
if ("launchQueue" in window) {
  window.launchQueue.setConsumer(async ({ files }) => {
    if (!files || !files.length) return;
    try {
      openFile(await files[0].getFile());
    } catch {
      showError(L("تعذّر فتح الملف.", "Could not open the file."));
    }
  });
}

// ?file=URL opens a document on load (same origin or CORS-enabled).
const fileParam = params.get("file");
if (fileParam) {
  openUrl(fileParam, fileParam.split("/").pop()).then((ok) => {
    if (!ok) showError(L(`تعذّر تحميل «${fileParam}».`, `Could not load “${fileParam}”.`));
    // ?print=1 (the home page's "print the sample") opens the print dialog
    // once the pages are on screen.
    else if (params.get("print") === "1" && state.doc) setTimeout(() => $("printDoc").click(), 400);
  });
}

// Exposed for automated tests.
window.tmoViewer = { state, openBytes, search };
