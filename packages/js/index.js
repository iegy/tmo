// Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
// SPDX-License-Identifier: Apache-2.0

// The TMO library for Node.js. Browsers and bundlers use "@iegy/tmo/web".

import { readFile } from "node:fs/promises";
import { createRequire } from "node:module";

const require = createRequire(import.meta.url);
const wasm = require("./dist/node/tmo_wasm.js");

export const {
  TmoDocument,
  TmoBuilder,
  isEncrypted,
  encryptTmo,
  importTmo,
  importWord,
  importPdf,
  importHtml,
  version,
} = wasm;

/** The Noto Naskh Arabic font that comes with the package (OFL 1.1). */
export function defaultFont() {
  return readFile(new URL("./dist/fonts/NotoNaskhArabic-Regular.ttf", import.meta.url));
}

/**
 * Opens a .tmo file from bytes. Every checksum is checked and the
 * document validated; signatures are verified. A locked file needs its
 * password.
 */
export function open(bytes, password) {
  const data = bytes instanceof Uint8Array ? bytes : new Uint8Array(bytes);
  return password === undefined ? new TmoDocument(data) : TmoDocument.withPassword(data, password);
}

/**
 * Typesets Markdown into a .tmo file with fixed pages. Options: paper
 * (a4, a5, letter, a4-landscape, ...), dir (auto, rtl, ltr), title,
 * author, font (bytes of a font tried before the built-in one) and
 * images ({ name: bytes } for ![alt](name)).
 */
export async function build(markdown, options = {}) {
  const builder = new TmoBuilder(await defaultFont(), options.font);
  try {
    for (const [name, data] of Object.entries(options.images || {})) {
      if (!builder.setImage(name, data, 0)) throw new Error(`not a PNG, JPEG or WebP picture: ${name}`);
    }
    return builder.build(markdown, options.paper || "a4", options.dir || "auto", options.title || "", options.author || "");
  } finally {
    builder.free();
  }
}
