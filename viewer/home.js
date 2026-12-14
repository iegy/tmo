// Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
// SPDX-License-Identifier: Apache-2.0

// The home page:
//  - the copy test in the hero, which shows what an ordinary Arabic PDF
//    gives back when its text is copied, for any sentence the reader types;
//  - a real document opened by the viewer's own WebAssembly module, shown
//    as fixed pages or as reflowing text;
//  - the latest release, for the version badge and the download button.

import "./app.js";
import { EN, L, LOCALE } from "./i18n.js";

const reduceMotion = matchMedia("(prefers-reduced-motion: reduce)").matches;

// ---------------------------------------------------------------------------
// The copy test

// Arabic presentation forms (Unicode block FE70–FEFF), per base letter:
// isolated, final, initial, medial (0 where the letter has no such form).
// Many PDFs store Arabic this way, in visual order, so copying gives back
// these glyph codes backwards instead of the letters that were written.
const FORMS = (() => {
  const table = "621:fe80,0,0,0 622:fe81,fe82,0,0 623:fe83,fe84,0,0 624:fe85,fe86,0,0 625:fe87,fe88,0,0 626:fe89,fe8a,fe8b,fe8c 627:fe8d,fe8e,0,0 628:fe8f,fe90,fe91,fe92 629:fe93,fe94,0,0 62a:fe95,fe96,fe97,fe98 62b:fe99,fe9a,fe9b,fe9c 62c:fe9d,fe9e,fe9f,fea0 62d:fea1,fea2,fea3,fea4 62e:fea5,fea6,fea7,fea8 62f:fea9,feaa,0,0 630:feab,feac,0,0 631:fead,feae,0,0 632:feaf,feb0,0,0 633:feb1,feb2,feb3,feb4 634:feb5,feb6,feb7,feb8 635:feb9,feba,febb,febc 636:febd,febe,febf,fec0 637:fec1,fec2,fec3,fec4 638:fec5,fec6,fec7,fec8 639:fec9,feca,fecb,fecc 63a:fecd,fece,fecf,fed0 641:fed1,fed2,fed3,fed4 642:fed5,fed6,fed7,fed8 643:fed9,feda,fedb,fedc 644:fedd,fede,fedf,fee0 645:fee1,fee2,fee3,fee4 646:fee5,fee6,fee7,fee8 647:fee9,feea,feeb,feec 648:feed,feee,0,0 649:feef,fef0,0,0 64a:fef1,fef2,fef3,fef4";
  const map = new Map();
  for (const entry of table.split(" ")) {
    const [base, forms] = entry.split(":");
    map.set(String.fromCodePoint(parseInt(base, 16)), forms.split(",").map((f) => parseInt(f, 16)));
  }
  return map;
})();
// Lam followed by an alef: one ligature glyph (isolated, final).
const LAM_ALEF = { "\u0622": [0xfef5, 0xfef6], "\u0623": [0xfef7, 0xfef8], "\u0625": [0xfef9, 0xfefa], "\u0627": [0xfefb, 0xfefc] };
const MARKS = /[\u064B-\u065F\u0670\u0640]/u;
const ARABIC = /[\u0600-\u06FF]/u;
const LETTER = /[\u0621-\u064A]/u;
const DIGIT = /[0-9\u0660-\u0669\u06F0-\u06F9]/u;

const joinsBoth = (c) => FORMS.has(c) && FORMS.get(c)[2] !== 0;

/** What copying `text` out of a typical Arabic PDF gives back. */
function pdfCopy(text) {
  if (!LETTER.test(text)) return text;
  // Tashkeel and tatweel are usually lost or misplaced; leave them out.
  const letters = [...text.normalize("NFC")].filter((c) => !MARKS.test(c));
  const glyphs = [];
  for (let i = 0; i < letters.length; i++) {
    const c = letters[i];
    if (!FORMS.has(c)) { glyphs.push(c); continue; }
    const prev = letters[i - 1];
    const joinsBefore = prev !== undefined && joinsBoth(prev);
    if (c === "\u0644" && LAM_ALEF[letters[i + 1]]) {
      glyphs.push(String.fromCodePoint(LAM_ALEF[letters[i + 1]][joinsBefore ? 1 : 0]));
      i++;
      continue;
    }
    const next = letters[i + 1];
    const joinsAfter = joinsBoth(c) && next !== undefined && FORMS.has(next);
    const [iso, fin, ini, med] = FORMS.get(c);
    const form = joinsBefore && joinsAfter ? med : joinsBefore ? fin : joinsAfter ? ini : iso;
    glyphs.push(String.fromCodePoint(form || iso));
  }
  // Glyphs come out in visual order: the Arabic runs backwards, while
  // numbers and Latin words keep their order.
  const runs = [];
  for (const g of glyphs) {
    const kind = /\s/u.test(g) ? "space" : DIGIT.test(g) ? "other" : g.codePointAt(0) >= 0xfe70 || ARABIC.test(g) ? "ar" : "other";
    const last = runs[runs.length - 1];
    if (last && last.kind === kind) last.text.push(g);
    else runs.push({ kind, text: [g] });
  }
  return runs.reverse().map((r) => (r.kind === "ar" ? r.text.reverse() : r.text).join("")).join("");
}

function wireCopyTest() {
  const demo = document.getElementById("demo");
  const sample = document.getElementById("sample");
  const pdf = document.getElementById("pdfCopy");
  const tmo = document.getElementById("tmoCopy");
  const verdict = document.getElementById("pdfVerdict");
  if (!sample) return;

  try {
    sample.contentEditable = "plaintext-only";
  } catch {
    sample.contentEditable = "true";
  }
  if (sample.contentEditable !== "plaintext-only") sample.contentEditable = "true";
  sample.setAttribute("aria-labelledby", "demoCap");

  const update = () => {
    const text = sample.textContent.replace(/\s+/gu, " ").trim();
    tmo.textContent = text;
    pdf.textContent = pdfCopy(text);
    const words = text.split(" ").map((w) => w.replace(/[^\u0621-\u064A\u0660-\u0669\u064B-\u0652]/gu, ""));
    const word = words.filter((w) => LETTER.test(w)).sort((a, b) => b.length - a.length)[0];
    if (!text) verdict.textContent = L("اكتب جملة في الورقة لترى ما يُنسخ منها.", "Type a sentence on the paper to see what gets copied from it.");
    else if (!word) verdict.textContent = L("النص غير العربي يُنسخ عادة سليمًا. اكتب بالعربية لترى الفرق.", "Text that is not Arabic usually copies fine. Type in Arabic to see the difference.");
    else verdict.textContent = L(`الحروف معكوسة ومقطّعة، والبحث عن «${word}» لا يجد شيئًا.`, `The letters come out reversed and broken apart, and searching for “${word}” finds nothing.`);
  };
  sample.addEventListener("input", update);
  sample.addEventListener("keydown", (e) => {
    if (e.key === "Enter") e.preventDefault();
  });
  sample.addEventListener("paste", (e) => {
    if (sample.contentEditable === "plaintext-only") return;
    e.preventDefault();
    const text = (e.clipboardData || window.clipboardData).getData("text/plain").replace(/\s+/gu, " ");
    document.execCommand("insertText", false, text);
  });
  // The sweep is a highlight on the first sentence only: once the reader
  // types, the text is theirs.
  sample.addEventListener("focus", () => sample.classList.remove("sweep"), { once: true });
  update();
  if (!reduceMotion) demo.classList.add("play");
}

// ---------------------------------------------------------------------------
// The latest release

const PLATFORMS = [
  { key: "windows-x64", label: L("ويندوز", "Windows") },
  { key: "macos-arm64", label: L("ماك (M1 وأحدث)", "Mac (M1 and later)") },
  { key: "macos-x64", label: L("ماك (Intel)", "Mac (Intel)") },
  { key: "linux-x64", label: L("لينكس", "Linux") },
  { key: "linux-arm64", label: L("لينكس (Arm)", "Linux (Arm)") },
];

function guessPlatform() {
  const ua = navigator.userAgent;
  const platform = (navigator.userAgentData && navigator.userAgentData.platform) || navigator.platform || "";
  if (/Android|iPhone|iPad/i.test(ua)) return null;
  if (/Win/i.test(platform) || /Windows/.test(ua)) return "windows-x64";
  if (/Mac/i.test(platform) || /Mac OS X/.test(ua)) {
    // Browsers on Apple silicon still report Intel; most Macs sold since
    // 2021 are Arm, and the Intel build is offered next to it.
    return "macos-arm64";
  }
  if (/Linux/i.test(platform)) return /aarch64|arm64/i.test(ua + platform) ? "linux-arm64" : "linux-x64";
  return null;
}

async function wireRelease() {
  let release;
  try {
    const res = await fetch("https://api.github.com/repos/iegy/tmo/releases/latest", {
      headers: { Accept: "application/vnd.github+json" },
    });
    if (!res.ok) return;
    release = await res.json();
  } catch {
    return;
  }
  const badge = document.getElementById("release");
  if (release.tag_name) {
    badge.textContent = release.tag_name;
    badge.title = L("أحدث إصدار", "Latest release");
    badge.href = release.html_url || badge.href;
    badge.hidden = false;
  }

  const assets = new Map();
  for (const a of release.assets || []) {
    const p = PLATFORMS.find((x) => a.name.includes(`-${x.key}.`));
    if (p) assets.set(p.key, a.browser_download_url);
  }
  if (!assets.size) return;
  const mine = guessPlatform();
  const main = document.getElementById("dlMain");
  const others = document.getElementById("dlOthers");
  if (mine && assets.has(mine)) {
    main.href = assets.get(mine);
    main.textContent = L(`نزّل لـ${PLATFORMS.find((p) => p.key === mine).label}`, `Download for ${PLATFORMS.find((p) => p.key === mine).label}`);
  }
  others.textContent = mine ? L("أو لنظام آخر: ", "Or for another system: ") : L(`الإصدار ${release.tag_name}: `, `Release ${release.tag_name}: `);
  for (const p of PLATFORMS) {
    if (p.key === mine || !assets.has(p.key)) continue;
    const a = document.createElement("a");
    a.href = assets.get(p.key);
    a.textContent = p.label;
    others.append(a);
  }
}

// ---------------------------------------------------------------------------
// A real document, two layers

const MARK_TAGS = { bold: "strong", italic: "em", underline: "u", strike: "s", code: "code", sup: "sup", sub: "sub" };

function spans(parent, list) {
  for (const span of list || []) {
    let node = document.createTextNode(span.text);
    for (const mark of span.marks || []) {
      let el;
      if (typeof mark === "string") {
        el = document.createElement(MARK_TAGS[mark] || "span");
        // Inline code is a directional isolate, as on the page (spec §4.2):
        // ".tmo" in an Arabic sentence stays ".tmo".
        if (mark === "code") el.dir = "auto";
      } else if (mark && typeof mark.link === "string") {
        el = document.createElement("a");
        if (/^(https?:|mailto:)/i.test(mark.link)) el.href = mark.link;
      } else {
        continue;
      }
      el.append(node);
      node = el;
    }
    parent.append(node);
  }
}

function blocks(parent, list) {
  for (const b of list || []) {
    let el;
    switch (b.type) {
      case "heading":
        el = document.createElement(`h${Math.min(6, Math.max(3, (b.level || 1) + 2))}`);
        spans(el, b.content);
        break;
      case "paragraph":
        el = document.createElement("p");
        spans(el, b.content);
        break;
      case "list":
        el = document.createElement(b.ordered ? "ol" : "ul");
        for (const item of b.items || []) {
          const li = document.createElement("li");
          blocks(li, item);
          // A list item of one paragraph reads better without the margins.
          if (li.childElementCount === 1 && li.firstChild.tagName === "P") li.replaceChildren(...li.firstChild.childNodes);
          el.append(li);
        }
        break;
      case "table":
        el = document.createElement("table");
        for (const row of b.rows || []) {
          const tr = el.insertRow();
          for (const cell of row) blocks(tr.insertCell(), cell);
        }
        break;
      case "quote":
        el = document.createElement("blockquote");
        blocks(el, b.blocks);
        break;
      case "code": {
        el = document.createElement("pre");
        el.dir = "ltr";
        const code = document.createElement("code");
        code.textContent = b.text;
        el.append(code);
        break;
      }
      case "image":
        el = document.createElement("p");
        el.className = "figure";
        el.textContent = L(`صورة: ${b.alt || "بلا وصف"}`, `Picture: ${b.alt || "no description"}`);
        break;
      default:
        continue;
    }
    el.dir = "auto";
    parent.append(el);
  }
}

function wireLayers() {
  const section = document.getElementById("layers");
  const stage = document.getElementById("stage");
  const holder = document.getElementById("pageHolder");
  const note = document.getElementById("stageNote");
  const pager = document.getElementById("pager");
  const pageNo = document.getElementById("pageNo");
  const prev = document.getElementById("prevPage");
  const next = document.getElementById("nextPage");
  const reflow = document.getElementById("reflow");
  const facts = document.getElementById("docFacts");
  const tabs = [document.getElementById("tabPage"), document.getElementById("tabText")];
  if (!section) return;

  let doc = null;
  let page = 0;
  const show = (i) => {
    page = Math.max(0, Math.min(doc.pageCount() - 1, i));
    holder.innerHTML = doc.pageSvg(page);
    const svg = holder.querySelector("svg");
    if (svg) {
      svg.setAttribute("role", "img");
      svg.setAttribute("aria-label", L(`الصفحة ${page + 1} من المستند`, `Page ${page + 1} of the document`));
    }
    pageNo.textContent = L(`صفحة ${page + 1} من ${doc.pageCount()}`, `Page ${page + 1} of ${doc.pageCount()}`);
    prev.disabled = page === 0;
    next.disabled = page === doc.pageCount() - 1;
  };
  prev.addEventListener("click", () => show(page - 1));
  next.addEventListener("click", () => show(page + 1));

  const select = (tab) => {
    for (const t of tabs) {
      const on = t === tab;
      t.setAttribute("aria-selected", String(on));
      t.tabIndex = on ? 0 : -1;
      document.getElementById(t.getAttribute("aria-controls")).hidden = !on;
    }
  };
  for (const t of tabs) {
    t.addEventListener("click", () => select(t));
    t.addEventListener("keydown", (e) => {
      if (e.key !== "ArrowLeft" && e.key !== "ArrowRight" && e.key !== "Home" && e.key !== "End") return;
      e.preventDefault();
      const other = tabs[1 - tabs.indexOf(t)];
      const target = e.key === "Home" ? tabs[0] : e.key === "End" ? tabs[1] : other;
      select(target);
      target.focus();
    });
  }

  const load = async () => {
    try {
      note.textContent = L("يُحمَّل العارض…", "Loading the viewer…");
      const [{ default: init, TmoDocument }, bytes] = await Promise.all([
        import("./pkg/tmo_wasm.js"),
        fetch("report-ar.tmo").then((r) => {
          if (!r.ok) throw new Error(String(r.status));
          return r.arrayBuffer();
        }),
      ]);
      await init();
      doc = new TmoDocument(new Uint8Array(bytes));
      const content = JSON.parse(doc.contentJson());
      blocks(reflow, content.blocks);
      const words = doc.plainText().split(/\s+/u).filter(Boolean).length;
      const n = (x) => x.toLocaleString(LOCALE, { maximumFractionDigits: 0 });
      const pages = doc.pageCount();
      const pageWord = pages === 1 ? "صفحة واحدة" : pages === 2 ? "صفحتان" : pages <= 10 ? `${n(pages)} صفحات` : `${n(pages)} صفحة`;
      facts.textContent = EN
        ? `${n(pages)} page${pages === 1 ? "" : "s"}, ${n(words)} words, ${n(bytes.byteLength / 1024)} KB with its font embedded.`
        : `${pageWord}، و${n(words)} كلمة، و${n(bytes.byteLength / 1024)} ك.ب. بالخط المدمج فيه.`;
      show(0);
      pager.hidden = false;
      stage.dataset.state = "ready";
    } catch {
      note.textContent = L("تعذّر تحميل المستند هنا. افتحه في العارض.", "Could not load the document here. Open it in the viewer.");
      stage.dataset.state = "error";
    }
  };

  if (!("IntersectionObserver" in window)) return void load();
  const seen = new IntersectionObserver((entries) => {
    if (entries.some((e) => e.isIntersecting)) {
      seen.disconnect();
      load();
    }
  }, { rootMargin: "600px 0px" });
  seen.observe(section);
}

wireCopyTest();
wireLayers();
wireRelease();

// "Install the app": shown only when the browser offers to install the site
// (see manifest.webmanifest and sw.js).
function wireInstall() {
  const button = document.getElementById("installApp");
  if (!button) return;
  let offer = null;
  window.addEventListener("beforeinstallprompt", (e) => {
    e.preventDefault();
    offer = e;
    button.hidden = false;
  });
  button.addEventListener("click", async () => {
    if (!offer) return;
    offer.prompt();
    await offer.userChoice.catch(() => null);
    offer = null;
    button.hidden = true;
  });
  window.addEventListener("appinstalled", () => {
    offer = null;
    button.hidden = true;
  });
}
wireInstall();
