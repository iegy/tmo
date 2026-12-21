// Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
// SPDX-License-Identifier: Apache-2.0
//
// Sets the create page's pages away from the page itself, so typing never
// waits for them. It holds a builder of its own that the page keeps in step
// (fonts, pictures, kept answers and attached files), builds the file when
// asked, and draws a page as SVG only when the page asks for it: the pages
// on screen first, the others when they are scrolled to.

import init, { TmoBuilder, TmoDocument } from "./pkg-create/tmo_wasm.js";

let builder = null;
let doc = null; // the last file built, to draw its pages from
let docGen = -1;

const steps = {
  reset({ defaultFont, userFont }) {
    if (builder) builder.free();
    builder = new TmoBuilder(defaultFont, userFont ?? undefined);
  },
  font({ data }) {
    builder.addFont(data);
  },
  image({ name, data, width }) {
    builder.setImage(name, data, width);
  },
  keep({ kept }) {
    builder.keep(kept);
  },
  attach({ name, mime, description, data }) {
    builder.keepAttachment(name, mime, description, data);
  },
  build({ gen, args, pages }) {
    let bytes;
    try {
      bytes = builder.buildTree(...args);
    } catch (e) {
      self.postMessage({ op: "built", gen, error: (e && e.message) || String(e) });
      return;
    }
    if (doc) doc.free();
    doc = new TmoDocument(bytes);
    docGen = gen;
    const count = doc.pageCount();
    const sizes = [];
    for (let i = 0; i < count; i++) sizes.push(doc.pageSize(i));
    self.postMessage({ op: "built", gen, bytes, sizes }, [bytes.buffer]);
    draw({ gen, pages });
  },
  draw,
};

/** Sends the SVG of each page asked for, if the file is still the latest. */
function draw({ gen, pages }) {
  if (!doc || gen !== docGen) return;
  const svgs = {};
  for (const i of pages || []) if (i >= 0 && i < doc.pageCount()) svgs[i] = doc.pageSvg(i);
  self.postMessage({ op: "pages", gen, svgs });
}

const ready = init();
self.onmessage = async ({ data }) => {
  try {
    await ready;
    steps[data.op](data);
  } catch (e) {
    // A WebAssembly trap leaves the module unusable: the page goes on
    // without this worker.
    self.postMessage({ op: "broken", error: (e && e.message) || String(e) });
  }
};
