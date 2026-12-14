// Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
// SPDX-License-Identifier: Apache-2.0

// Printing a TMO document from the browser, shared by the viewer and the
// create page.
//
// Every page goes to the printer as the vector drawing the viewer shows,
// at its own paper size, with no margins, headers or footers added by the
// browser, and with the colours kept. Under each drawing lies the page's
// invisible text, so "Save as PDF" in the print dialog gives a file whose
// text can still be searched and copied.
//
// Where the browser shows PDFs itself (Chrome, Edge and the like on a
// computer), `printDocument` prints the document's exported PDF instead:
// the browser's PDF printing keeps the embedded fonts and prints sharper
// than a web page does.
//
// Use `printDocument(doc)` for a print button. For Ctrl+P, call
// `preparePrint(doc)` from a `beforeprint` listener unless `printReady()`.
//
// The printed copy is not removed on `afterprint`: Safari on iOS and some
// Android browsers fire it as soon as `print()` returns, before the pages
// are drawn, which printed blank sheets. The copy is hidden on screen and
// replaced by the next `preparePrint`; call `cleanupPrint()` when the
// document goes away.

const ROOT_ID = "tmo-print";
const STYLE_ID = "tmo-print-style";
const PT_TO_PX = 96 / 72;

const measure = document.createElement("canvas").getContext("2d");

/**
 * Spans for one page's text layer, positioned in page units (1 unit =
 * 1 pt) so the layer can be scaled as a whole. `lines` is the parsed JSON
 * of `doc.textLayer(i)`.
 */
export function textSpans(lines) {
  const spans = [];
  for (const line of lines) {
    const span = document.createElement("span");
    const text = line.text.replace(/\n$/, "");
    span.textContent = line.text;
    span.dir = line.rtl ? "rtl" : "ltr";
    const size = line.size;
    span.style.fontSize = `${size}px`;
    span.style.left = `${line.x}px`;
    span.style.top = `${line.top + (line.height - size) / 2}px`;
    measure.font = `${size}px sans-serif`;
    const natural = measure.measureText(text).width;
    if (natural > 0) span.style.transform = `scale(${line.width / natural}, ${line.height / size})`;
    span.style.transformOrigin = "0 0";
    spans.push(span);
  }
  return spans;
}

// CSS for the printed copy. Page sizes are given in points, as the
// document gives them; each distinct size becomes a named @page so a
// document that mixes A4 portrait and landscape prints both correctly.
function printStyle(sizes) {
  const pages = sizes
    .map(([w, h], i) => `@page tmo-${i} { size: ${w}pt ${h}pt; margin: 0; }`)
    .join("\n");
  const [w, h] = sizes[0] || [595.28, 841.89];
  return `
@page { size: ${w}pt ${h}pt; margin: 0; }
${pages}
#${ROOT_ID} { display: none; }
@media print {
  html, body { margin: 0 !important; padding: 0 !important; background: #fff !important;
    height: auto !important; overflow: visible !important; display: block !important; }
  body > *:not(#${ROOT_ID}) { display: none !important; }
  #${ROOT_ID} { display: block; }
  #${ROOT_ID} .tmo-print-page {
    position: relative; overflow: hidden; margin: 0; padding: 0; background: #fff;
    break-after: page; break-inside: avoid;
    -webkit-print-color-adjust: exact; print-color-adjust: exact;
  }
  #${ROOT_ID} .tmo-print-page:last-child { break-after: auto; }
  #${ROOT_ID} svg { position: absolute; inset: 0; width: 100%; height: 100%; display: block; z-index: 1; }
  #${ROOT_ID} .tmo-print-text {
    position: absolute; top: 0; left: 0; transform-origin: 0 0; direction: ltr;
    transform: scale(${PT_TO_PX});
  }
  #${ROOT_ID} .tmo-print-text span {
    position: absolute; white-space: pre; line-height: 1; font-family: sans-serif;
    color: #fff; transform-origin: 0 0;
  }
}`;
}

/** Removes the printed copy, if any. */
export function cleanupPrint() {
  document.getElementById(ROOT_ID)?.remove();
  document.getElementById(STYLE_ID)?.remove();
}

/**
 * Builds the printed copy of `doc` (a TmoDocument with fixed pages).
 * Returns the number of pages, or 0 when the document has none.
 */
export function preparePrint(doc, { pages = null } = {}) {
  cleanupPrint();
  const count = doc.pageCount();
  if (!count) return 0;
  const wanted = (pages || [...Array(count).keys()]).filter((i) => i >= 0 && i < count);

  const sizes = [];
  const sizeIndex = new Map();
  const root = document.createElement("div");
  root.id = ROOT_ID;
  root.setAttribute("aria-hidden", "true");
  root.dataset.at = String(Date.now());

  for (const i of wanted) {
    const [w, h] = doc.pageSize(i);
    const key = `${w.toFixed(2)}x${h.toFixed(2)}`;
    if (!sizeIndex.has(key)) {
      sizeIndex.set(key, sizes.length);
      sizes.push([w, h]);
    }
    const page = document.createElement("div");
    page.className = "tmo-print-page";
    page.style.width = `${w}pt`;
    // A hair short of the sheet, so rounding never spills a sliver onto
    // an extra blank page.
    page.style.height = `calc(${h}pt - 1px)`;
    page.style.page = `tmo-${sizeIndex.get(key)}`;

    const holder = document.createElement("div");
    // The SVG comes from our own renderer: paths, rects, validated colours,
    // and images as data: URIs with escaped alt text.
    holder.innerHTML = doc.pageSvg(i);
    const svg = holder.firstElementChild;
    if (svg) {
      svg.removeAttribute("width");
      svg.removeAttribute("height");
      svg.setAttribute("preserveAspectRatio", "none");
      page.append(svg);
    }

    // The text lies under the drawing (whose first shape is a white
    // sheet) rather than over it in transparent ink: any transparency on
    // the page makes some browsers print it as a low-resolution picture.
    const text = document.createElement("div");
    text.className = "tmo-print-text";
    text.style.width = `${w}px`;
    text.style.height = `${h}px`;
    text.append(...textSpans(JSON.parse(doc.textLayer(i))));
    page.prepend(text);
    root.append(page);
  }

  const style = document.createElement("style");
  style.id = STYLE_ID;
  style.textContent = printStyle(sizes);
  document.head.append(style);
  document.body.append(root);
  return wanted.length;
}

/** True when a printed copy was built in the last two seconds. */
export function printReady() {
  const root = document.getElementById(ROOT_ID);
  return !!root && Date.now() - Number(root.dataset.at) < 2000;
}

const FRAME_ID = "tmo-print-pdf";

// Chromium browsers print a PDF shown in a frame of the page reliably.
// Firefox and Safari can show PDFs too but not always print them from a
// frame, so they use the page copy.
function printsPdfFrames() {
  const brands = navigator.userAgentData?.brands || [];
  return navigator.pdfViewerEnabled === true && !navigator.userAgentData?.mobile &&
    brands.some((b) => b.brand === "Chromium");
}

// Prints PDF bytes through a hidden frame. Resolves false if the frame
// could not print, so the caller can fall back.
function printPdf(bytes) {
  document.getElementById(FRAME_ID)?.remove();
  const url = URL.createObjectURL(new Blob([bytes], { type: "application/pdf" }));
  const frame = document.createElement("iframe");
  frame.id = FRAME_ID;
  frame.title = "print";
  frame.setAttribute("aria-hidden", "true");
  frame.style.cssText = "position:fixed;right:0;bottom:0;width:1px;height:1px;border:0;opacity:0;pointer-events:none";
  return new Promise((resolve) => {
    frame.addEventListener("load", () => {
      // The PDF viewer needs a moment after load before it can print.
      setTimeout(() => {
        try {
          frame.contentWindow.focus();
          frame.contentWindow.print();
          resolve(true);
        } catch {
          frame.remove();
          resolve(false);
        }
        setTimeout(() => URL.revokeObjectURL(url), 60000);
      }, 250);
    }, { once: true });
    frame.src = url;
    document.body.append(frame);
  });
}

/**
 * Opens the print dialog for `doc`. `pdf` is an optional function that
 * returns the document's exported PDF bytes. Returns false when `doc` has
 * no fixed pages.
 */
export async function printDocument(doc, options = {}) {
  if (!doc.pageCount()) return false;
  if (options.pdf && !options.pages && printsPdfFrames()) {
    try {
      if (await printPdf(await options.pdf())) return true;
    } catch {
      // fall through to the page copy
    }
  }
  if (!preparePrint(doc, options)) return false;
  window.print();
  return true;
}
