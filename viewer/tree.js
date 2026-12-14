// Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
// SPDX-License-Identifier: Apache-2.0

// The document tree in TMO Studio's visual editor. The editor shows the
// content tree (the CONT chunk) as a page you type on, and reads the page
// back into the tree, which the typesetter builds from. Nothing passes
// through Markdown, so nothing the editor does not show is lost:
//
// - every block keeps its id (`data-id`), so notes and links stay on it;
// - paragraph settings (alignment, direction, line spacing, space before
//   and after, indents, colour, shade, size, font) are the element's own
//   style, and text settings are the inline elements around the text;
// - blocks the page does not edit (equations, drawings, form fields,
//   footnotes, the table of contents, page breaks) are locked boxes that
//   keep their block as it was;
// - tables keep merged cells, cell shades and column widths.
//
// Lengths in the tree are in tu (1/100 pt); the page uses pt.

import { setMeta } from "./tables.js";
import { L } from "./i18n.js";

const tuToPt = (tu) => Math.round(tu) / 100;
const ptToTu = (pt) => Math.round(pt * 100);
const num = (n) => String(Math.round(n * 100) / 100);

const HEX = /^#([0-9a-f]{3}|[0-9a-f]{6})$/i;

/** `#RRGGBB` for a colour the browser or the file gave, or "". */
export function cssColor(v) {
  v = String(v || "").trim().toLowerCase();
  if (HEX.test(v)) return v.length === 4 ? "#" + [...v.slice(1)].map((c) => c + c).join("").toUpperCase() : v.toUpperCase();
  const m = /^rgba?\(\s*(\d+(?:\.\d+)?)[,\s]+(\d+(?:\.\d+)?)[,\s]+(\d+(?:\.\d+)?)(?:[,\s/]+([\d.]+%?))?\s*\)$/.exec(v);
  if (!m || (m[4] !== undefined && parseFloat(m[4]) === 0)) return "";
  return "#" + [m[1], m[2], m[3]].map((n) => Math.min(255, Math.round(+n)).toString(16).padStart(2, "0")).join("").toUpperCase();
}

/** A length as tu, from "12pt", "16px" or "1cm"; null when none. */
function lengthTu(v) {
  const m = /^(-?\d+(?:\.\d+)?)(pt|px|cm|mm|in)$/.exec(String(v || "").trim());
  if (!m) return null;
  const pt = +m[1] * { pt: 1, px: 0.75, cm: 72 / 2.54, mm: 72 / 25.4, in: 72 }[m[2]];
  return ptToTu(pt);
}

/** A font size as tu (4–200 pt), or 0. */
function sizeTu(v) {
  const tu = lengthTu(v);
  return tu && tu >= 400 && tu <= 20000 ? tu : 0;
}

/** The first family of a `font-family` value, without quotes. */
function family(v) {
  const f = String(v || "").split(",")[0].trim().replace(/^["']|["']$/g, "");
  return f && !/^(inherit|initial|serif|sans-serif|monospace|system-ui)$/i.test(f) ? f : "";
}

const css = (s) => (/^[\w .-]+$/.test(s) ? `"${s}"` : "");

// ---------------------------------------------------------------- block settings

/** Puts a block's settings on its element. */
export function putStyle(node, st) {
  if (!st) return;
  const s = node.style;
  if (st.align && st.align !== "start") s.textAlign = st.align;
  if (st.dir) node.setAttribute("dir", st.dir);
  if (st.line_height) s.lineHeight = num(st.line_height / 100);
  if (st.space_before != null) s.marginTop = num(tuToPt(st.space_before)) + "pt";
  if (st.space_after != null) s.marginBottom = num(tuToPt(st.space_after)) + "pt";
  if (st.indent_start != null) s.marginInlineStart = num(tuToPt(st.indent_start)) + "pt";
  if (st.indent_end != null) s.marginInlineEnd = num(tuToPt(st.indent_end)) + "pt";
  if (st.first_line != null) s.textIndent = num(tuToPt(st.first_line)) + "pt";
  if (st.color) s.color = st.color;
  if (st.background) s.backgroundColor = st.background;
  if (st.size) s.fontSize = num(tuToPt(st.size)) + "pt";
  if (st.font && css(st.font)) s.fontFamily = css(st.font);
}

/** A block's settings from its element; null when it has none. */
export function styleOf(node) {
  const s = node.style;
  const st = {};
  const align = s.textAlign;
  if (/^(end|center|justify)$/.test(align)) st.align = align;
  else if (align === "left" || align === "right") {
    // The page's own direction decides which side "left" is.
    const rtl = (node.closest("[dir]")?.getAttribute("dir") || "rtl") === "rtl";
    st.align = (align === "right") === rtl ? "start" : "end";
    if (st.align === "start") delete st.align;
  }
  const dir = node.getAttribute("dir") || s.direction;
  if (dir === "rtl" || dir === "ltr") st.dir = dir;
  const lh = parseFloat(s.lineHeight);
  if (/^\d+(\.\d+)?$/.test(s.lineHeight) && lh >= 0.5 && lh <= 5) st.line_height = Math.round(lh * 100);
  const len = (v, key, min, max) => {
    const tu = lengthTu(v);
    if (tu != null && tu >= min && tu <= max) st[key] = tu;
  };
  len(s.marginTop, "space_before", 0, 20000);
  len(s.marginBottom, "space_after", 0, 20000);
  len(s.marginInlineStart || (node.closest("[dir]")?.getAttribute("dir") === "ltr" ? s.marginLeft : s.marginRight), "indent_start", 0, 50000);
  len(s.marginInlineEnd || (node.closest("[dir]")?.getAttribute("dir") === "ltr" ? s.marginRight : s.marginLeft), "indent_end", 0, 50000);
  len(s.textIndent, "first_line", -50000, 50000);
  if (cssColor(s.color)) st.color = cssColor(s.color);
  if (cssColor(s.backgroundColor)) st.background = cssColor(s.backgroundColor);
  if (sizeTu(s.fontSize)) st.size = sizeTu(s.fontSize);
  if (family(s.fontFamily)) st.font = family(s.fontFamily);
  return Object.keys(st).length ? st : null;
}

// ---------------------------------------------------------------- text

const SIMPLE = ["bold", "italic", "underline", "strike", "code", "sup", "sub"];
const TAGS = { bold: "strong", italic: "em", underline: "u", strike: "s", code: "code", sup: "sup", sub: "sub" };

/** The marks of a run of text, in one order, so equal runs compare equal. */
function marksOf(m) {
  const out = SIMPLE.filter((k) => m[k]);
  if (m.link) out.push({ link: m.link });
  if (m.color) out.push({ color: m.color });
  if (m.highlight) out.push({ highlight: m.highlight });
  if (m.size) out.push({ size: m.size });
  if (m.font) out.push({ font: m.font });
  return out;
}

function textNodes(text) {
  const out = [];
  text.split("\n").forEach((line, i) => {
    if (i) out.push(document.createElement("br"));
    if (line) out.push(document.createTextNode(line));
  });
  return out;
}

/** The page's nodes for spans of text. */
export function putSpans(parent, spans) {
  for (const sp of spans || []) parent.append(spanNode(sp));
}

function spanNode({ text, marks = [] }) {
  const m = {};
  let special = null;
  for (const k of marks) {
    if (typeof k === "string") {
      if (k === "page" || k === "pages") special = { pg: k };
      else m[k] = true;
    } else if (k.note) special = { note: k.note };
    else Object.assign(m, k);
  }
  // Footnote references and page numbers are kept as they are.
  if (special) {
    const node = document.createElement(special.note ? "sup" : "span");
    node.className = special.note ? "note-ref" : "page-num";
    node.contentEditable = "false";
    node.dataset.span = JSON.stringify({ text, marks });
    node.textContent = special.note ? text : special.pg === "page" ? "#" : "##";
    node.title = special.note ? L("رقم حاشية: دبل كليك علشان تعدّلها", "Footnote number: double-click to edit it") : special.pg === "page" ? L("رقم الصفحة", "Page number") : L("عدد الصفحات", "Number of pages");
    return node;
  }
  let inner = textNodes(text);
  const wrap = (tag) => {
    const e = document.createElement(tag);
    e.append(...inner);
    inner = [e];
    return e;
  };
  for (const k of [...SIMPLE].reverse()) if (m[k]) wrap(TAGS[k]);
  if (m.color || m.highlight || m.size || m.font) {
    const e = wrap("span");
    if (m.color) e.style.color = m.color;
    if (m.highlight) e.style.backgroundColor = m.highlight;
    if (m.size) e.style.fontSize = num(tuToPt(m.size)) + "pt";
    if (m.font && css(m.font)) e.style.fontFamily = css(m.font);
  }
  if (m.link) wrap("a").setAttribute("href", m.link);
  const frag = document.createDocumentFragment();
  frag.append(...inner);
  return frag;
}

const FONT_SIZES = { 1: 8, 2: 10, 3: 12, 4: 14, 5: 18, 6: 24, 7: 36 };

/** What an inline element adds to the marks around it. */
function inlineMarks(n, m) {
  const t = n.tagName;
  const s = n.style;
  const o = { ...m };
  if (t === "B" || t === "STRONG") o.bold = true;
  if (t === "I" || t === "EM") o.italic = true;
  if (t === "U" || t === "INS") o.underline = true;
  if (t === "S" || t === "DEL" || t === "STRIKE") o.strike = true;
  if (t === "CODE" || t === "KBD") o.code = true;
  if (t === "SUP") o.sup = true;
  if (t === "SUB") o.sub = true;
  if (t === "A" && n.getAttribute("href")) o.link = n.getAttribute("href");
  if (t === "MARK") o.highlight = cssColor(s.backgroundColor) || "#FFF59D";
  if (t === "FONT") {
    if (cssColor(n.getAttribute("color"))) o.color = cssColor(n.getAttribute("color"));
    if (FONT_SIZES[n.getAttribute("size")]) o.size = FONT_SIZES[n.getAttribute("size")] * 100;
    if (family(n.getAttribute("face"))) o.font = family(n.getAttribute("face"));
  }
  if (s) {
    if (/^(bold|bolder|[6-9]00)$/.test(s.fontWeight)) o.bold = true;
    if (s.fontWeight === "normal" || s.fontWeight === "400") o.bold = false;
    if (s.fontStyle === "italic") o.italic = true;
    const deco = `${s.textDecorationLine} ${s.textDecoration}`;
    if (/underline/.test(deco)) o.underline = true;
    if (/line-through/.test(deco)) o.strike = true;
    if (s.verticalAlign === "super") o.sup = true;
    if (s.verticalAlign === "sub") o.sub = true;
    if (cssColor(s.color)) o.color = cssColor(s.color);
    if (cssColor(s.backgroundColor)) o.highlight = cssColor(s.backgroundColor);
    if (sizeTu(s.fontSize)) o.size = sizeTu(s.fontSize);
    if (family(s.fontFamily)) o.font = family(s.fontFamily);
  }
  return o;
}

/** Spans of text from page nodes. Pictures among them go to `onPicture`. */
function spansOf(nodes, onPicture) {
  const out = [];
  const push = (text, marks) => {
    if (!text) return;
    const last = out[out.length - 1];
    if (last && JSON.stringify(last.marks) === JSON.stringify(marks) && !last.fixed) last.text += text;
    else out.push({ text, marks });
  };
  const walk = (n, m) => {
    if (n.nodeType === 3) return push(n.nodeValue.replace(/ /g, " "), marksOf(m));
    if (n.nodeType !== 1) return;
    if (n.dataset.span) {
      try {
        out.push({ ...JSON.parse(n.dataset.span), fixed: true });
      } catch {
        // A damaged copy: its text stays.
        push(n.textContent, marksOf(m));
      }
      return;
    }
    if (n.tagName === "BR") return push("\n", marksOf(m));
    if (n.tagName === "IMG") return onPicture && onPicture(n);
    const inner = inlineMarks(n, m);
    for (const c of n.childNodes) walk(c, inner);
  };
  for (const n of nodes) walk(n, {});
  // A line break the browser keeps at the end of a block is not text.
  const last = out[out.length - 1];
  if (last && !last.fixed) {
    last.text = last.text.replace(/\n$/, "");
    if (!last.text) out.pop();
  }
  return out.map(({ text, marks }) => (marks && marks.length ? { text, marks } : { text }));
}

// ---------------------------------------------------------------- tree → page

/** Names of the blocks the page shows as locked boxes. */
const LOCKED = {
  math: L("معادلة", "Equation"),
  drawing: L("رسم", "Drawing"),
  field: L("حقل استمارة", "Form field"),
  footnote: L("حاشية", "Footnote"),
  toc: L("فهرس المحتويات", "Table of contents"),
  page_break: L("فاصل صفحة", "Page break"),
  code: null,
};
// A line drawn by the editor carries this description, in the language
// the editor was in; either one is read back as a line.
export const RULE_ALT = L("خط فاصل", "Horizontal line");
const RULE_ALTS = ["خط فاصل", "Horizontal line"];

/** A thin line across the page. */
export function ruleBlock(id) {
  return { type: "drawing", id, width: 45000, height: 1200, shapes: [{ d: "M 0 600 L 45000 600", stroke: "#9AA5B1", stroke_width: 75 }], alt: RULE_ALT };
}

const plainText = (spans) => (spans || []).map((s) => s.text).join("");

function blockText(b) {
  if (b.content) return plainText(b.content);
  if (b.blocks) return b.blocks.map(blockText).join(" ");
  return b.text || b.label || "";
}

/** Shows `content` (a CONT tree) in `root`. `picture(n)` gives the URL and
 *  name of picture `n`; `store.locked` gets the blocks shown locked. */
export function treeToDom(content, root, picture, store) {
  store.locked = new Map();
  root.replaceChildren(...(content.blocks || []).map((b) => blockNode(b, picture, store)));
  if (!root.firstChild) root.append(emptyParagraph());
}

export function emptyParagraph() {
  const p = document.createElement("p");
  p.append(document.createElement("br"));
  return p;
}

function textBlock(tag, b) {
  const e = document.createElement(tag);
  e.dataset.id = b.id;
  putSpans(e, b.content);
  if (!e.firstChild) e.append(document.createElement("br"));
  putStyle(e, b.style);
  return e;
}

/** A list item or table cell holding just one plain paragraph shows its
 *  text directly; the paragraph's id goes on the item. */
function holder(tag, blocks, picture, store) {
  const e = document.createElement(tag);
  const only = blocks.length === 1 && blocks[0].type === "paragraph" ? blocks[0] : null;
  if (only && !only.style) {
    e.dataset.pid = only.id;
    putSpans(e, only.content);
    if (!e.firstChild) e.append(document.createElement("br"));
  } else {
    for (const b of blocks) e.append(blockNode(b, picture, store));
    if (!blocks.length) e.append(document.createElement("br"));
  }
  return e;
}

/** A locked box for block `b`, kept in `store.locked`. */
export function lockedNode(b, store) {
  if (!store.locked) store.locked = new Map();
  store.locked.set(b.id, b);
  if (b.type === "drawing" && RULE_ALTS.includes(b.alt)) {
    const hr = document.createElement("hr");
    hr.dataset.locked = b.id;
    hr.contentEditable = "false";
    return hr;
  }
  const box = document.createElement("div");
  box.className = "raw";
  box.contentEditable = "false";
  box.dataset.locked = b.id;
  let label = LOCKED[b.type] || L("جزء خاص", "Special part");
  if (b.type === "page_break" && b.page) label = L("فاصل صفحة وإعداد صفحات جديد", "Page break with new page settings");
  const name = document.createElement("span");
  name.className = "raw-label";
  name.textContent = label;
  box.append(name);
  const peek = b.type === "math" ? b.text : b.type === "drawing" ? b.alt : b.type === "field" ? b.label : b.type === "footnote" ? blockText(b) : "";
  if (peek) {
    const c = document.createElement("code");
    c.dir = "auto";
    c.textContent = peek.slice(0, 80);
    box.append(c);
  }
  if (b.type === "toc") {
    const c = document.createElement("code");
    c.textContent = b.levels >= 6 ? L("كل العناوين", "All headings") : L(`لحد المستوى ${b.levels || 3}`, `Down to level ${b.levels || 3}`);
    box.append(c);
  }
  box.title = ["math", "field", "footnote", "toc"].includes(b.type)
    ? L("دبل كليك علشان تعدّله. وتقدر تمسحه أو تكتب قبله وبعده", "Double-click to edit it. You can also delete it, or write before and after it")
    : L("الجزء ده بيفضل زي ما هو. تقدر تمسحه أو تكتب قبله وبعده", "This part stays as it is. You can delete it, or write before and after it");
  return box;
}

function blockNode(b, picture, store) {
  switch (b.type) {
    case "heading":
      return textBlock(`h${Math.min(6, Math.max(1, b.level || 1))}`, b);
    case "paragraph":
      return textBlock("p", b);
    case "list": {
      const e = document.createElement(b.ordered ? "ol" : "ul");
      e.dataset.id = b.id;
      putStyle(e, b.style);
      for (const item of b.items || []) e.append(holder("li", item, picture, store));
      return e;
    }
    case "quote": {
      const e = document.createElement("blockquote");
      e.dataset.id = b.id;
      putStyle(e, b.style);
      for (const c of b.blocks || []) e.append(blockNode(c, picture, store));
      if (!e.firstChild) e.append(emptyParagraph());
      return e;
    }
    case "code": {
      const e = document.createElement("pre");
      e.dataset.id = b.id;
      if (b.lang) e.dataset.lang = b.lang;
      putStyle(e, b.style);
      e.textContent = b.text;
      return e;
    }
    case "table":
      return tableNode(b, picture, store);
    case "image": {
      const p = document.createElement("p");
      p.className = "pic";
      if (b.style) putStyle(p, b.style);
      const img = document.createElement("img");
      img.dataset.id = b.id;
      img.alt = b.alt || "";
      const pic = b.image ? picture(b.image) : null;
      if (pic) {
        img.src = pic.url;
        img.dataset.src = pic.name;
      } else {
        img.src = "data:image/svg+xml;utf8," + encodeURIComponent('<svg xmlns="http://www.w3.org/2000/svg" width="120" height="60"><rect width="120" height="60" fill="#e8edf2"/></svg>');
      }
      if (b.width) img.dataset.width = b.width;
      if (b.caption && b.caption.length) img.dataset.caption = JSON.stringify(b.caption);
      if (b.rotate) img.dataset.rotate = b.rotate;
      if (b.wrap && b.wrap !== "inline") img.dataset.wrap = b.wrap;
      if (b.position) img.dataset.position = JSON.stringify(b.position);
      showPicture(img);
      p.append(img);
      return p;
    }
    default:
      return lockedNode(b, store);
  }
}

/** Shows a picture's size and turn on the page; the settings themselves
 *  are its data attributes. */
export function showPicture(img) {
  const w = parseInt(img.dataset.width, 10);
  img.style.width = w > 0 ? num(tuToPt(w)) + "pt" : "";
  const r = parseInt(img.dataset.rotate, 10) || 0;
  img.style.transform = r ? `rotate(${r}deg)` : "";
  img.classList.toggle("floating", !!img.dataset.wrap);
  img.title = img.dataset.wrap === "front" ? L("أمام النص: اسحبها على الصفحة اللي جنبك", "In front of text: drag it on the page preview") : img.dataset.wrap === "behind" ? L("خلف النص: اسحبها على الصفحة اللي جنبك", "Behind text: drag it on the page preview") : "";
}

function tableNode(b, picture, store) {
  const t = document.createElement("table");
  t.dataset.id = b.id;
  putStyle(t, b.style);
  const meta = {};
  if (b.widths) meta.widths = b.widths;
  if (b.border) meta.border = b.border;
  if (Object.keys(meta).length) t.dataset.meta = JSON.stringify(meta);
  const body = document.createElement("tbody");
  (b.rows || []).forEach((row, r) => {
    const tr = document.createElement("tr");
    for (const raw of row) {
      const cell = Array.isArray(raw) ? { blocks: raw } : raw;
      const td = holder(r < (b.header_rows || 0) ? "th" : "td", cell.blocks || [], picture, store);
      if (cell.colspan > 1) td.colSpan = cell.colspan;
      if (cell.rowspan > 1) td.rowSpan = cell.rowspan;
      if (cell.background) td.style.backgroundColor = cell.background;
      if (cell.valign) td.style.verticalAlign = cell.valign;
      tr.append(td);
    }
    body.append(tr);
  });
  t.append(body);
  setMeta(t, {});
  return t;
}

// ---------------------------------------------------------------- page → tree

const BLOCK = /^(P|DIV|H[1-6]|UL|OL|BLOCKQUOTE|PRE|TABLE|HR|LI|SECTION|ARTICLE|FIGURE|HEADER|FOOTER|MAIN|NAV|ASIDE)$/;

const isBlock = (n) => n.nodeType === 1 && (BLOCK.test(n.tagName) || n.dataset.locked);

/** Reads the page back into a content tree: `{ blocks, sources }`, where
 *  image block `n` shows the picture called `sources[n - 1]`. Blocks get
 *  new ids where they have none or share one (the browser copies the
 *  attributes of a paragraph it splits); the ids are written back to the
 *  page so they stay put. */
export function domToTree(root, store) {
  if (!store.locked) store.locked = new Map();
  const ctx = {
    used: new Set(),
    sources: [],
    locked: store.locked,
  };
  const blocks = blocksOf(root.childNodes, ctx);
  // Empty paragraphs at the end are only where the caret was.
  while (blocks.length > 1 && blocks[blocks.length - 1].type === "paragraph" && !blocks[blocks.length - 1].content.length && !blocks[blocks.length - 1].style) blocks.pop();
  return { blocks, sources: ctx.sources };
}

let serial = 0;
function freshId(ctx, prefix = "b") {
  let id;
  do id = `${prefix}${Date.now().toString(36)}${(serial++).toString(36)}`;
  while (ctx.used.has(id));
  return id;
}

function claim(el, ctx, attr = "id") {
  let id = el.dataset[attr];
  if (!id || ctx.used.has(id)) {
    id = freshId(ctx);
    el.dataset[attr] = id;
  }
  ctx.used.add(id);
  return id;
}

function pictureNumber(name, ctx) {
  if (!name) return 0;
  let i = ctx.sources.indexOf(name);
  if (i < 0) i = ctx.sources.push(name) - 1;
  return i + 1;
}

function imageBlock(img, ctx) {
  const b = { type: "image", id: claim(img, ctx), image: pictureNumber(img.dataset.src, ctx), alt: (img.getAttribute("alt") || "").trim() || L("صورة", "Picture") };
  const w = parseInt(img.dataset.width, 10);
  if (w > 0) b.width = w;
  if (img.dataset.caption) {
    try {
      b.caption = JSON.parse(img.dataset.caption);
    } catch {
      // Left out.
    }
  }
  const r = (((parseInt(img.dataset.rotate, 10) || 0) % 360) + 360) % 360;
  if (r) b.rotate = r;
  if (img.dataset.wrap === "front" || img.dataset.wrap === "behind") {
    b.wrap = img.dataset.wrap;
    try {
      const pos = JSON.parse(img.dataset.position || "null");
      if (Array.isArray(pos) && pos.length === 2 && pos.every(Number.isFinite)) b.position = pos.map(Math.round);
    } catch {
      // Stays where its block is.
    }
  }
  const st = img.parentNode && img.parentNode.classList && img.parentNode.classList.contains("pic") ? styleOf(img.parentNode) : null;
  if (st) b.style = st;
  return b;
}

/** A text block from inline nodes, split around pictures. */
function textBlocks(type, nodes, ctx, el, extra = {}) {
  const out = [];
  let run = [];
  let first = true;
  const flush = (force) => {
    const spans = spansOf(run);
    run = [];
    if (!spans.length && !force) return;
    const b = { type, id: first && el ? claim(el, ctx, extra.attr || "id") : freshId(ctx), ...extra.fields, content: spans };
    const st = first && el && !extra.noStyle ? styleOf(el) : null;
    if (st) b.style = st;
    first = false;
    out.push(b);
  };
  for (const n of nodes) {
    if (n.nodeType === 1 && (n.tagName === "IMG" || n.querySelector?.("img"))) {
      // Pictures stand as blocks of their own.
      const parts = [];
      spansOf([n], (img) => parts.push(img));
      if (n.tagName === "IMG") {
        flush(false);
        out.push(imageBlock(n, ctx));
        continue;
      }
      if (parts.length) {
        flush(false);
        run.push(n);
        flush(false);
        for (const img of parts) out.push(imageBlock(img, ctx));
        continue;
      }
    }
    run.push(n);
  }
  flush(out.length === 0);
  return out;
}

/** Blocks from page nodes. Loose text between blocks becomes paragraphs;
 *  the first takes its id from `owner` (an element and the data key). */
function blocksOf(nodes, ctx, owner = null) {
  const out = [];
  let run = [];
  const flush = () => {
    if (run.some((n) => n.nodeType === 1 || n.nodeValue.trim())) {
      out.push(...textBlocks("paragraph", run, ctx, owner && owner[0], { attr: owner && owner[1], noStyle: true }));
      owner = null;
    }
    run = [];
  };
  for (const n of nodes) {
    if (!isBlock(n)) {
      if (n.nodeType === 1 || n.nodeType === 3) run.push(n);
      continue;
    }
    flush();
    out.push(...blockOf(n, ctx));
  }
  flush();
  return out;
}

/** Blocks of a list item or table cell. */
function heldBlocks(el, ctx) {
  const kids = [...el.childNodes];
  if (kids.some(isBlock)) {
    const blocks = blocksOf(kids, ctx, [el, "pid"]);
    if (blocks.length) return blocks;
  }
  return textBlocks("paragraph", kids, ctx, el, { attr: "pid", noStyle: true });
}

function blockOf(n, ctx) {
  const t = n.tagName;
  if (n.dataset.locked) {
    const kept = ctx.locked.get(n.dataset.locked);
    if (!kept) return [];
    const b = JSON.parse(JSON.stringify(kept));
    if (ctx.used.has(b.id)) b.id = freshId(ctx);
    ctx.used.add(b.id);
    return [b];
  }
  if (n.classList.contains("raw")) return [];
  if (/^H[1-6]$/.test(t)) return textBlocks("heading", [...n.childNodes], ctx, n, { fields: { level: +t[1] } });
  if (t === "P") {
    if ([...n.children].some(isBlock)) return blocksOf(n.childNodes, ctx);
    return textBlocks("paragraph", [...n.childNodes], ctx, n.classList.contains("pic") ? null : n);
  }
  if (t === "DIV" || t === "SECTION" || t === "ARTICLE" || t === "FIGURE" || t === "HEADER" || t === "FOOTER" || t === "MAIN" || t === "NAV" || t === "ASIDE") {
    if ([...n.children].some(isBlock)) {
      // A wrapper: its settings go to the blocks inside that have none.
      const st = styleOf(n);
      const inner = blocksOf(n.childNodes, ctx);
      if (st) for (const b of inner) if (b.type !== "image" && !b.style && "content" in b) b.style = st;
      return inner;
    }
    return textBlocks("paragraph", [...n.childNodes], ctx, n);
  }
  if (t === "UL" || t === "OL") {
    const b = { type: "list", id: claim(n, ctx), ordered: t === "OL", items: [] };
    for (const li of n.children) {
      if (li.tagName === "LI") b.items.push(heldBlocks(li, ctx));
      else if (li.tagName === "UL" || li.tagName === "OL") {
        // A list straight inside a list belongs to the item before it.
        const inner = blockOf(li, ctx);
        if (b.items.length) b.items[b.items.length - 1].push(...inner);
        else b.items.push(inner);
      }
    }
    if (!b.items.length) return [];
    const st = styleOf(n);
    if (st) b.style = st;
    return [b];
  }
  if (t === "LI") return heldBlocks(n, ctx);
  if (t === "BLOCKQUOTE") {
    const b = { type: "quote", id: claim(n, ctx), blocks: blocksOf(n.childNodes, ctx) };
    if (!b.blocks.length) return [];
    const st = styleOf(n);
    if (st) b.style = st;
    return [b];
  }
  if (t === "PRE") {
    const b = { type: "code", id: claim(n, ctx), text: n.textContent.replace(/\n$/, "") };
    if (n.dataset.lang) b.lang = n.dataset.lang;
    const st = styleOf(n);
    if (st) b.style = st;
    return [b];
  }
  if (t === "HR") {
    // A new line across the page: drawn as a thin rule, and kept like the
    // other locked blocks from now on.
    const b = ruleBlock(freshId(ctx));
    ctx.used.add(b.id);
    ctx.locked.set(b.id, b);
    n.dataset.locked = b.id;
    n.contentEditable = "false";
    return [JSON.parse(JSON.stringify(b))];
  }
  if (t === "TABLE") return [tableOf(n, ctx)].filter(Boolean);
  return blocksOf(n.childNodes, ctx);
}

function tableOf(t, ctx) {
  const b = { type: "table", id: claim(t, ctx), rows: [] };
  let header = 0;
  let body = false;
  for (const tr of t.querySelectorAll("tr")) {
    if (tr.closest("table") !== t) continue;
    const row = [];
    let heads = true;
    for (const td of tr.children) {
      if (td.tagName !== "TD" && td.tagName !== "TH") continue;
      if (td.tagName === "TD") heads = false;
      const cell = { blocks: heldBlocks(td, ctx) };
      if (td.colSpan > 1) cell.colspan = td.colSpan;
      if (td.rowSpan > 1) cell.rowspan = td.rowSpan;
      if (cssColor(td.style.backgroundColor)) cell.background = cssColor(td.style.backgroundColor);
      if (/^(top|middle|bottom)$/.test(td.style.verticalAlign)) cell.valign = td.style.verticalAlign;
      row.push(Object.keys(cell).length === 1 ? cell.blocks : cell);
    }
    if (!row.length) continue;
    if (heads && !body) header++;
    else body = true;
    b.rows.push(row);
  }
  if (!b.rows.length) return null;
  if (header && header < b.rows.length) b.header_rows = header;
  if (t.dataset.meta) {
    try {
      const meta = JSON.parse(t.dataset.meta);
      const cols = Math.max(...b.rows.map((r) => r.reduce((n, c) => n + (c.colspan || 1), 0)));
      if (Array.isArray(meta.widths) && meta.widths.length === cols) b.widths = meta.widths;
      if (meta.border) b.border = meta.border;
    } catch {
      // Left out.
    }
  }
  const st = styleOf(t);
  if (st) b.style = st;
  return b;
}
