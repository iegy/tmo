// Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
// SPDX-License-Identifier: Apache-2.0

// Turns a document's semantic content (the `CONT` chunk, as given by
// `doc.contentJson()`) into HTML that reflows to any width: the viewer's
// reading mode and the home page use it.
//
// Text is always set with textContent, and links keep only http(s) and
// mailto addresses, so nothing in a file can run script or load anything.

import { L } from "./i18n.js";

const HEX = /^#[0-9a-f]{6}([0-9a-f]{2})?$/i;
const CMYK = /^cmyk\(\s*(\d{1,3})\s*,\s*(\d{1,3})\s*,\s*(\d{1,3})\s*,\s*(\d{1,3})\s*\)$/;

/** A colour of the format (sRGB hex or CMYK) as a hex colour for the screen, or null. */
export function screenColor(c) {
  if (typeof c !== "string") return null;
  if (HEX.test(c)) return c;
  const m = CMYK.exec(c);
  if (!m) return null;
  const [cc, mm, yy, kk] = m.slice(1).map(Number);
  if ([cc, mm, yy, kk].some((v) => v > 100)) return null;
  const f = (v) => Math.round(255 * (1 - v / 100) * (1 - kk / 100)).toString(16).padStart(2, "0");
  return `#${f(cc)}${f(mm)}${f(yy)}`;
}

// `COLOR.test(c)`: whether `c` is a colour the format allows.
const COLOR = { test: (c) => screenColor(c) !== null };

/** Scrolls to the block `id` in the same rendered document as `from`. */
function jump(from, id) {
  const root = from.closest("[data-tmo-root]") || document;
  const target = [...root.querySelectorAll("[data-block]")].find((n) => n.dataset.block === id);
  if (target) target.scrollIntoView({ behavior: "smooth", block: "start" });
}

const SVG_NS = "http://www.w3.org/2000/svg";
// Path data: only the commands the format defines, with whole numbers.
const PATH_DATA = /^(?:[MLCQZ]|-?\d+|[\s,])+$/;

/** A vector drawing as inline SVG, built node by node (spec §4.2). */
function drawing(b) {
  const svg = document.createElementNS(SVG_NS, "svg");
  const w = Number(b.width);
  const h = Number(b.height);
  if (!(w > 0 && h > 0)) return null;
  svg.setAttribute("viewBox", `0 0 ${w} ${h}`);
  svg.setAttribute("role", "img");
  svg.setAttribute("aria-label", b.alt || L("رسم", "Drawing"));
  // Natural size (1 px = 75 tu), scaled down to fit; shapes may overhang.
  svg.style.width = `${Math.round(w / 75)}px`;
  svg.style.maxWidth = "100%";
  svg.style.height = "auto";
  svg.style.display = "block";
  svg.style.margin = "0 auto";
  svg.style.overflow = "visible";
  svg.style.aspectRatio = `${w} / ${h}`;
  const paint = (el, attr, color) => {
    if (!COLOR.test(color || "")) return false;
    const rgb = screenColor(color);
    el.setAttribute(attr, rgb.slice(0, 7));
    if (rgb.length === 9) {
      el.setAttribute(`${attr}-opacity`, (parseInt(rgb.slice(7), 16) / 255).toFixed(3));
    }
    return true;
  };
  for (const s of b.shapes || []) {
    if (typeof s.d !== "string" || !PATH_DATA.test(s.d)) continue;
    const path = document.createElementNS(SVG_NS, "path");
    path.setAttribute("d", s.d);
    if (!paint(path, "fill", s.fill)) path.setAttribute("fill", "none");
    if (paint(path, "stroke", s.stroke)) {
      path.setAttribute("stroke-width", String(Number(s.stroke_width) > 0 ? Number(s.stroke_width) : 100));
      path.setAttribute("stroke-linecap", "round");
      path.setAttribute("stroke-linejoin", "round");
    }
    if (s.even_odd) path.setAttribute("fill-rule", "evenodd");
    svg.append(path);
  }
  return svg;
}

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
        if (/^(https?:|mailto:)/i.test(mark.link)) {
          el.href = mark.link;
          el.rel = "noopener noreferrer";
          el.target = "_blank";
        } else if (mark.link.startsWith("#") && mark.link.length > 1) {
          // A place in the document: scroll to the block.
          el.href = "#";
          el.dataset.target = mark.link.slice(1);
          el.addEventListener("click", (e) => {
            e.preventDefault();
            jump(el, el.dataset.target);
          });
        }
      } else if (mark && typeof mark.note === "string" && mark.note) {
        // A footnote reference: a raised number that leads to the note.
        const a = document.createElement("a");
        a.href = "#";
        a.className = "note-ref";
        a.dataset.target = mark.note;
        a.addEventListener("click", (e) => {
          e.preventDefault();
          jump(a, a.dataset.target);
        });
        el = document.createElement("sup");
        a.append(node);
        node = a;
      } else if (mark && typeof mark.color === "string" && COLOR.test(mark.color)) {
        el = document.createElement("span");
        el.style.color = screenColor(mark.color);
      } else if (mark && typeof mark.highlight === "string" && COLOR.test(mark.highlight)) {
        el = document.createElement("mark");
        el.style.background = screenColor(mark.highlight);
      } else if (mark && Number.isFinite(mark.size) && mark.size > 0) {
        el = document.createElement("span");
        // Relative to body text (12 pt), so reading mode keeps its own size.
        el.style.fontSize = `${Math.min(400, Math.max(40, Math.round(mark.size / 12)))}%`;
      } else {
        continue;
      }
      el.append(node);
      node = el;
    }
    parent.append(node);
  }
}

/**
 * Appends `blocks` to `parent`.
 *
 * Options:
 * - `headingBase`: the HTML level of a level-1 heading (default 1);
 * - `image(id)`: a URL for image `id`, or null to show its description;
 * - `answers`: an object holding what was filled in, by field name; form
 *   fields in the content read and write it.
 */
export function renderBlocks(parent, blocks, options = {}) {
  const base = options.headingBase || 1;
  // Tables of contents list every heading of the document.
  const top = !options.all;
  if (top) options = { ...options, all: blocks };
  for (const b of blocks || []) {
    let el;
    switch (b.type) {
      // Footnotes are gathered at the end.
      case "footnote":
        continue;
      case "heading":
        el = document.createElement(`h${Math.min(6, Math.max(1, (b.level || 1) + base - 1))}`);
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
          renderBlocks(li, item, options);
          // A list item of one paragraph reads better without the margins.
          if (li.childElementCount === 1 && li.firstElementChild.tagName === "P") {
            li.replaceChildren(...li.firstElementChild.childNodes);
          }
          el.append(li);
        }
        break;
      case "table": {
        el = document.createElement("div");
        el.className = "table-wrap";
        const table = document.createElement("table");
        for (const row of b.rows || []) {
          const tr = table.insertRow();
          for (const cell of row) {
            const td = tr.insertCell();
            // A cell is its blocks, or an object with blocks and settings.
            const list = Array.isArray(cell) ? cell : (cell && cell.blocks) || [];
            if (!Array.isArray(cell) && cell) {
              if (cell.colspan > 1) td.colSpan = Math.min(cell.colspan, 1000);
              if (cell.rowspan > 1) td.rowSpan = Math.min(cell.rowspan, 1000);
              if (COLOR.test(cell.background || "")) td.style.background = screenColor(cell.background);
              if (["top", "middle", "bottom"].includes(cell.valign)) td.style.verticalAlign = cell.valign;
            }
            renderBlocks(td, list, options);
          }
        }
        el.append(table);
        break;
      }
      case "quote":
        el = document.createElement("blockquote");
        renderBlocks(el, b.blocks, options);
        break;
      case "code": {
        el = document.createElement("pre");
        el.dir = "ltr";
        const code = document.createElement("code");
        code.textContent = b.text;
        el.append(code);
        break;
      }
      case "image": {
        const url = options.image ? options.image(b.image) : null;
        el = document.createElement("figure");
        if (url) {
          const img = document.createElement("img");
          img.src = url;
          img.alt = b.alt || "";
          img.loading = "lazy";
          el.append(img);
        } else {
          el.className = "missing";
          el.textContent = L(`صورة: ${b.alt || "بلا وصف"}`, `Picture: ${b.alt || "no description"}`);
        }
        break;
      }
      case "math": {
        // A display equation: left to right, centred.
        el = document.createElement("div");
        el.className = "math";
        el.dir = "ltr";
        el.setAttribute("role", "math");
        if (b.alt) el.setAttribute("aria-label", b.alt);
        el.textContent = b.text || "";
        break;
      }
      case "drawing": {
        const svg = drawing(b);
        if (!svg) continue;
        el = document.createElement("figure");
        el.append(svg);
        if (b.caption && b.caption.length) {
          const cap = document.createElement("figcaption");
          spans(cap, b.caption);
          el.append(cap);
        }
        break;
      }
      case "toc": {
        el = document.createElement("nav");
        el.className = "toc";
        const levels = Number.isFinite(b.levels) ? b.levels : 3;
        const list = document.createElement("ol");
        for (const h of headings(options.all)) {
          if (h.level > levels) continue;
          const li = document.createElement("li");
          li.style.marginInlineStart = `${(h.level - 1) * 1.5}em`;
          const a = document.createElement("a");
          a.href = "#";
          a.textContent = h.text;
          a.addEventListener("click", (e) => {
            e.preventDefault();
            jump(a, h.block);
          });
          li.append(a);
          list.append(li);
        }
        el.append(list);
        break;
      }
      case "field": {
        el = document.createElement("div");
        el.className = "form-field";
        const label = document.createElement("label");
        const text = document.createElement("span");
        text.textContent = b.label || "";
        let input;
        const answers = options.answers || {};
        if (b.kind === "checkbox") {
          input = document.createElement("input");
          input.type = "checkbox";
          input.checked = answers[b.name] === true;
          input.addEventListener("change", () => (answers[b.name] = input.checked));
          label.append(input, text);
        } else {
          if (b.kind === "choice") {
            input = document.createElement("select");
            input.append(new Option("", ""));
            for (const o of b.options || []) input.append(new Option(o, o));
            input.value = answers[b.name] || "";
            input.addEventListener("change", () => (answers[b.name] = input.value));
          } else {
            input = document.createElement(b.kind === "multiline" ? "textarea" : "input");
            if (b.kind !== "multiline") input.type = "text";
            if (b.max_length) input.maxLength = b.max_length;
            input.value = answers[b.name] || "";
            input.addEventListener("input", () => (answers[b.name] = input.value));
          }
          label.append(text, input);
        }
        if (b.required) input.required = true;
        input.dataset.field = b.name;
        el.append(label);
        break;
      }
      case "page_break":
        el = document.createElement("hr");
        el.className = "page-break";
        break;
      default:
        continue;
    }
    if (b.id) el.dataset.block = b.id;
    const st = b.style || {};
    if (["start", "end", "center", "justify"].includes(st.align)) el.style.textAlign = st.align;
    if (COLOR.test(st.color || "")) el.style.color = screenColor(st.color);
    if (COLOR.test(st.background || "")) {
      el.style.background = screenColor(st.background);
      el.style.padding = "0.3em 0.5em";
    }
    // Text blocks take their direction from their own text; lists, tables
    // and quotes follow the document's.
    if (!el.dir && /^(H\d|P)$/.test(el.tagName)) el.dir = "auto";
    parent.append(el);
  }
  const notes = top ? (blocks || []).filter((b) => b && b.type === "footnote") : [];
  if (notes.length) {
    const section = document.createElement("section");
    section.className = "footnotes";
    section.setAttribute("aria-label", L("الحواشي", "Footnotes"));
    for (const n of notes) {
      const div = document.createElement("div");
      div.className = "footnote";
      if (n.id) div.dataset.block = n.id;
      renderBlocks(div, n.blocks, options);
      // Back to the text that refers to the note.
      const back = document.createElement("a");
      back.href = "#";
      back.className = "note-back";
      back.textContent = "↩";
      back.setAttribute("aria-label", L("رجوع إلى النص", "Back to the text"));
      back.addEventListener("click", (e) => {
        e.preventDefault();
        const root = back.closest("[data-tmo-root]") || document;
        const ref = [...root.querySelectorAll("a.note-ref")].find((r) => r.dataset.target === n.id);
        if (ref) ref.scrollIntoView({ behavior: "smooth", block: "center" });
      });
      div.append(back);
      section.append(div);
    }
    parent.append(section);
  }
}

/** Headings of the content, in order: [{ block, level, text }]. */
export function headings(blocks, out = []) {
  for (const b of blocks || []) {
    if (b.type === "heading") {
      out.push({ block: b.id, level: b.level || 1, text: (b.content || []).map((s) => s.text).join("") });
    } else if (b.type === "quote") {
      headings(b.blocks, out);
    } else if (b.type === "list") {
      for (const item of b.items || []) headings(item, out);
    }
  }
  return out;
}
