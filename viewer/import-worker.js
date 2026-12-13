// Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
// SPDX-License-Identifier: Apache-2.0
//
// Reads a Word, PDF, HTML or .tmo file for the create page. It runs in a worker
// of its own because a damaged PDF can stop the WebAssembly module for good:
// the page throws the worker away after each file.

import init, { importHtml, importPdf, importTmo, importWord } from "./pkg-import/tmo_wasm.js";

self.onmessage = async ({ data: { kind, bytes, password } }) => {
  try {
    await init();
    const json = kind === "tmo"
      ? importTmo(bytes, password ?? undefined)
      : { pdf: importPdf, html: importHtml, word: importWord }[kind](bytes);
    self.postMessage({ ok: true, json });
  } catch (e) {
    // A WebAssembly trap (RuntimeError, "unreachable") means the file broke
    // the reader: report it as damaged.
    const trap = e instanceof WebAssembly.RuntimeError || /unreachable/i.test(String(e));
    self.postMessage({ ok: false, error: trap ? "invalid" : (e && e.message) || String(e) });
  }
};
