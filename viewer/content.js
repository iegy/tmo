// Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
// SPDX-License-Identifier: Apache-2.0

// Turns a document's semantic content (the `CONT` chunk, as given by
// `doc.contentJson()`) into HTML that reflows to any width: the viewer's
// reading mode and the home page use it.
//
// Text is always set with textContent, and links keep only http(s) and
// mailto addresses, so nothing in a file can run script or load anything.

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
        }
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
 * - `image(id)`: a URL for image `id`, or null to show its description.
 */
export function renderBlocks(parent, blocks, options = {}) {
  const base = options.headingBase || 1;
  for (const b of blocks || []) {
    let el;
    switch (b.type) {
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
            renderBlocks(td, cell, options);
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
          el.textContent = `صورة: ${b.alt || "بلا وصف"}`;
        }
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
    // Text blocks take their direction from their own text; lists, tables
    // and quotes follow the document's.
    if (!el.dir && /^(H\d|P)$/.test(el.tagName)) el.dir = "auto";
    parent.append(el);
  }
}

/** Headings of the content, in order: [{ block, level, text }]. */
export function headings(blocks, out = []) {
  for (const b of blocks || []) {
    if (b.type === "heading") {
      out.push({ block: b.id, level: b.level || 1, text: (b.content || []).map((s) => s.text).join("") });
    } else if (b.type === "quote") {
      headings(b.blocks, out);
    }
  }
  return out;
}
