<!--
Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
SPDX-License-Identifier: Apache-2.0
-->

# @iegy/tmo

Read, verify, draw, convert and create [TMO](https://iegy.net/tmo/) documents
(`.tmo`) from JavaScript: in Node.js, in browsers and in bundlers. TMO is an
open, Arabic-first replacement for PDF: fixed pages that look the same
everywhere, the real text in reading order, signatures and password locks.

The library is the same Rust code as the `tmo` command-line tool, compiled to
WebAssembly. Nothing is sent anywhere.

```sh
npm install @iegy/tmo
```

## Node.js

```js
import { readFile, writeFile } from "node:fs/promises";
import { open, build } from "@iegy/tmo";

// Open: every checksum is checked and the document validated.
const doc = open(await readFile("report.tmo"));
const info = JSON.parse(doc.info());
console.log(info.title, info.pages, "pages");

// Signatures, checked against the file's bytes.
for (const s of info.signatures) console.log(s.signer, s.fingerprint, s.status.kind);

// The text in reading order, a page as SVG, the whole document as PDF.
console.log(doc.plainText());
await writeFile("page-1.svg", doc.pageSvg(0));
await writeFile("report.pdf", doc.toPdf("report.tmo"));
doc.free();

// A locked file needs its password.
const locked = open(await readFile("locked.tmo"), "the password");

// Create a document from Markdown, typeset into fixed pages.
const bytes = await build("# عنوان\n\nفقرة بالعربي و English.", {
  paper: "a4",          // a3, a4, a5, b5, letter, legal; add -landscape
  author: "Mohammed",
  images: { "logo.png": await readFile("logo.png") }, // ![شعار](logo.png)
});
await writeFile("new.tmo", bytes);
```

## Browsers and bundlers

```js
import init, { TmoDocument } from "@iegy/tmo/web";

await init();
const bytes = new Uint8Array(await file.arrayBuffer());
const doc = new TmoDocument(bytes);   // TmoDocument.withPassword(bytes, pw) when locked
document.querySelector("#page").innerHTML = doc.pageSvg(0);
```

## What is in the package

| | |
|---|---|
| `open(bytes, password?)` | Opens a file (Node.js) |
| `build(markdown, options?)` | Markdown to a `.tmo` file with fixed pages (Node.js) |
| `defaultFont()` | The Noto Naskh Arabic font that ships with the package |
| `TmoDocument` | `pageCount`, `pageSize`, `pageSvg`, `textLayer`, `plainText`, `outline`, `contentJson`, `imageData`, `toPdf`, `info` |
| `TmoBuilder` | The typesetter behind `build`, keeping its fonts between builds |
| `isEncrypted`, `encryptTmo` | Password locks (AES-256-GCM, Argon2id) |
| `importWord`, `importPdf`, `importHtml`, `importTmo` | Other documents to Markdown and pictures, as JSON |
| `version()` | The library version |

Structured results (`info`, `outline`, `textLayer`, `contentJson`, the
imports) are JSON strings. Free a `TmoDocument` with `free()` when you are
done with it.

## License

Apache-2.0. The bundled font is under the SIL Open Font License 1.1.
Copyright (c) 2026 Mohammed Hussein (https://iegy.net).
