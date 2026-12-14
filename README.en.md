<!--
Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
SPDX-License-Identifier: Apache-2.0
-->
<p align="center"><img src="assets/logo.svg" alt="TMO logo" width="140"></p>

# TMO: an open-source replacement for PDF

[![Latest release](https://img.shields.io/github/v/release/iegy/tmo?label=release&color=023A46)](https://github.com/iegy/tmo/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/iegy/tmo/total?label=downloads&color=023A46)](https://github.com/iegy/tmo/releases)
[![CI](https://github.com/iegy/tmo/actions/workflows/ci.yml/badge.svg)](https://github.com/iegy/tmo/actions/workflows/ci.yml)
[![Website](https://img.shields.io/badge/website-iegy.net%2Ftmo-087A57)](https://iegy.net/tmo/en.html)
[![License](https://img.shields.io/badge/license-Apache--2.0-blue)](LICENSE)
[![Spec](https://img.shields.io/badge/spec-CC%20BY%204.0-lightgrey)](spec/LICENSE.md)

**[Website](https://iegy.net/tmo/en.html)** · **[Write a document](https://iegy.net/tmo/create.html?lang=en)** · **[Open a file](https://iegy.net/tmo/view.html?lang=en)** · **[User guide](https://iegy.net/tmo/guide-en.html)** · **[Download](https://github.com/iegy/tmo/releases/latest)** · **[Specification](spec/tmo-spec-v1.0.md)** · **[العربية](README.md)**

**TMO** (`.tmo`) is an open document format for the finished documents people
exchange: contracts, reports, invoices, books and papers. It keeps what PDF does
well, a page that looks the same everywhere, and adds what PDF lost: the real
text, in the right order, in any language, with the structure of the document.

It was built Arabic-first, because Arabic is where PDF fails most visibly, and
it works the same for every script.

The name: **T** for Text, **MO** for Mohammed, after the project's founder
**Mohammed Hussein** ([iegy.net](https://iegy.net)).

## Why TMO?

| The problem with PDF | What TMO does |
|---|---|
| Copied Arabic comes out as broken or reversed letters | The real text is stored in its logical order, so copying and searching work in any language |
| It can carry JavaScript and other active content | It cannot contain executable code, at all |
| It is very hard to edit | The full structure is kept: headings, paragraphs, lists, tables |
| It is awkward on a phone | Two layers in one file: fixed pages like PDF, and text that reflows to the screen |
| Structure for screen readers is optional and rarely there | Structure is required |
| Its specification runs to about a thousand pages | A short specification a developer can read in one sitting |
| Signatures and later edits are complicated | Ed25519 signatures; changes are appended, so earlier signatures stay checkable |
| Leaving PDF feels like a risk | Any `.tmo` file turns into a PDF that looks the same, with the original inside it |

## Status

The format is at **version 1.0**: the specification
([`spec/tmo-spec-v1.0.md`](spec/tmo-spec-v1.0.md)) is final, and files written
to it will keep opening.

- A container with checksums for every part, and a viewer that checks them before it shows anything
- A text engine for Arabic shaping, mixed Arabic, English and numbers on one line, and line breaking
- Pagination, embedded font subsets, and pages drawn from the file alone
- PDF export: the same look, real copyable text, tagged for screen readers, the original `.tmo` attached
- Ed25519 signatures and AES-256-GCM password encryption
- Import from Word (`.docx`), PDF (best effort), HTML and Markdown
- Pictures, footnotes, vector drawings, equations, tables of contents and internal links, comments, attachments, CMYK colours, and fillable forms with no scripts
- TMO Studio: a visual editor in the browser, in Arabic and English, and a desktop app ([`desktop/`](desktop/)) that opens `.tmo` files
- JavaScript and Python packages
- 104 conformance files ([`conformance/`](conformance/)) for anyone writing their own reader

## Making a .tmo file

**In the browser, nothing to install:** open
[iegy.net/tmo/create.html](https://iegy.net/tmo/create.html?lang=en) and write,
or press **Open** and bring in a `.tmo`, Word, PDF or HTML file and edit it.
The editor works like a word processor: a ribbon for headings, fonts, colours,
alignment, lists, tables, pictures, footnotes, equations, form fields and find
and replace. The pages build up beside you as you type. Download the result as
`.tmo` or PDF, or as a copy locked with a password. Everything happens inside
your browser; the text is never uploaded.

The [user guide](https://iegy.net/tmo/guide-en.html) walks through every tool.

**From the command line:** download the `tmo` tool for Windows, macOS or Linux
from the [releases page](https://github.com/iegy/tmo/releases/latest), then:

```
tmo build document.md -o document.tmo
tmo build report.docx -o report.tmo
tmo build report.pdf -o report.tmo
tmo build page.html -o page.tmo
```

Choose the paper with `--paper`: `a3`, `a4`, `a5`, `b5`, `letter` or `legal`;
add `-landscape` for landscape (for example `--paper a4-landscape`).

An Arabic font is built into the tool. With Rust installed you can also run
`cargo install --git https://github.com/iegy/tmo tmo-cli`.

**From your own program:** a JavaScript package for Node.js and browsers
([`packages/js`](packages/js)) and a Python package
([`packages/python`](packages/python)), built from the same code as the tool.
They open and verify files and their signatures, give the text and the pages,
export PDF, build from Markdown, sign, lock with a password, and import Word,
PDF and HTML.

```
npm install @iegy/tmo
pip install tmo-format
```

```python
import tmo
doc = tmo.open("report.tmo")
print(doc.title, doc.signatures, doc.text)
doc.save_pdf("report.pdf")
```

```js
import { readFile } from "node:fs/promises";
import { open } from "@iegy/tmo";
const doc = open(await readFile("report.tmo"));
const info = JSON.parse(doc.info());
console.log(info.title, info.pages, doc.plainText());
```

## What it looks like

An Arabic Markdown file ([`examples/report-ar.md`](examples/report-ar.md)) built
into [`examples/report-ar.tmo`](examples/report-ar.tmo): two pages, **29 KB with
the font embedded**. These pages are drawn from the file alone, with no font
from the computer:

<p align="center">
  <img src="docs/images/report-ar-page-1.png" alt="First page of the TMO report: Arabic headings, lists and a table" width="400">
  <img src="docs/images/report-ar-page-2.png" alt="Second page: a quotation, code, and mixed Arabic and English text" width="400">
</p>

The text engine on its own:

<p align="center">
  <img src="docs/images/text-engine-english.svg" alt="An English paragraph with an Arabic phrase, drawn by the TMO text engine" width="400">
  <img src="docs/images/text-engine-arabic.svg" alt="An Arabic paragraph with English words and numbers, drawn by the TMO text engine" width="400">
</p>

**The viewer ([iegy.net/tmo/view.html](https://iegy.net/tmo/view.html?lang=en))**
opens a `.tmo` file entirely inside the browser (WebAssembly), without uploading
it. It checks every part of the file before showing it. The text can be
selected, copied and searched, and Arabic search matches a word with or without
its vowel marks:

<p align="center">
  <img src="docs/images/viewer.png" alt="The TMO viewer: an Arabic page, search results highlighted, and a panel saying the file is intact" width="820">
</p>

**Reading mode** shows the same document as flowing text the width of the
screen, so there is no zooming and panning on a phone. Phones open in it by
default, and search and the outline work there too.

**Printing:** the Print button prints each page at its real size and colours,
with no headers or margins added by the browser, and with sharp vector text.
Choosing "Save as PDF" in the print dialog keeps the text searchable.

**An app on your computer:** install the site as an app from the browser
(the Install button on the home page, or Install in the Chrome and Edge menu).
After that `.tmo` files open with it directly, and it works offline.

**PDF export:** any `.tmo` file turns into a PDF that looks exactly the same
([`examples/report-ar.pdf`](examples/report-ar.pdf)). Unlike an ordinary Arabic
PDF, its text copies correctly: tested with Chrome's PDFium and with poppler,
Arabic comes out in the right order along with English and numbers. The PDF is
also tagged for screen readers, has bookmarks from the headings, and **carries
the original `.tmo` inside it**, so you can always get it back.

**Signatures and encryption:**
- **Signatures (Ed25519)** are added as a new revision at the end of the file, so
  the signed bytes never change and several people can sign in turn. The viewer
  tells apart three states that PDF readers often blur: **signed and intact**,
  **valid but changed after signing** (and what changed), and **invalid**. It
  shows the key fingerprint, because anyone can type a name.
- **Password encryption:** AES-256-GCM with a key derived by Argon2id. Every part
  is bound to its type, number and length, so parts cannot be swapped, added or
  removed without the password. The viewer decrypts inside the browser; the
  password never leaves the device.
- A signature on an encrypted file can be checked by anyone, without the password.
- Try them: [`examples/report-ar-signed.tmo`](examples/report-ar-signed.tmo)
  (signed) and [`examples/report-ar-locked.tmo`](examples/report-ar-locked.tmo)
  (encrypted and signed, password `tmo-2026`). The key that signed them is a
  sample key and has been deleted.

The plan is in [`ROADMAP.md`](ROADMAP.md) and the history in
[`CHANGELOG.md`](CHANGELOG.md).

## Quick start for developers

```bash
cargo build --release
./target/release/tmo sample demo.tmo     # write an Arabic/English sample document
./target/release/tmo validate demo.tmo   # verify all checksums and document rules
./target/release/tmo text demo.tmo       # print the text, in logical order
./target/release/tmo inspect demo.tmo    # show revisions and chunks

./target/release/tmo build examples/report-ar.md -o report.tmo
./target/release/tmo render report.tmo -o report.html          # all pages
./target/release/tmo convert report.tmo -o report.pdf          # tagged PDF, same look, real text

./target/release/tmo keygen -o me.key                  # me.key (private) + me.key.pub
./target/release/tmo sign report.tmo --key me.key --name "Your Name"
./target/release/tmo verify report.tmo --key me.key.pub
./target/release/tmo encrypt report.tmo -o locked.tmo  # asks for a password

# The web viewer and editor (needs the wasm32 target and wasm-bindgen-cli)
./viewer/build.sh && python3 -m http.server -d viewer 8000   # open http://localhost:8000

cargo test                               # run the test suite
```

## Repository layout

```
spec/               The TMO format specification (CC BY 4.0)
crates/tmo-core/    Container read/write/verify, document model
crates/tmo-text/    Text engine: shaping, bidi, line breaking, fallback
crates/tmo-layout/  Pagination into fixed pages, font subsetting
crates/tmo-render/  Draws fixed pages from the file alone (SVG/HTML), text layer, outline
crates/tmo-convert/ Markdown, HTML, Word (.docx) and PDF to TMO, TMO content to Markdown
crates/tmo-cli/     The `tmo` command-line tool
crates/tmo-pdf/     PDF export: same look, real text, tagged, original attached
crates/tmo-sign/    Signatures (Ed25519) and password encryption (AES-256-GCM, Argon2id)
crates/tmo-wasm/    The library behind the viewer and both packages (WebAssembly bindings)
packages/js/        The JavaScript package (Node.js, browsers, bundlers)
packages/python/    The Python package (PyO3)
conformance/        Conformance files, their manifest, and the tool that writes and checks them
viewer/             The website, viewer and editor (static HTML/CSS/JS plus the wasm)
desktop/            The desktop app (Tauri)
fonts/              Noto Naskh Arabic (OFL): the built-in font
examples/           Sample documents
```

## Contributing

Bug reports and pull requests are welcome. If you are writing your own reader or
writer, start with the specification and the conformance files: every file there
says whether a reader must open it or refuse it, and why.

## Author

**Mohammed Hussein** (محمد حسين): [iegy.net](https://iegy.net) · [github.com/iegy](https://github.com/iegy)

## License

Copyright © 2026 Mohammed Hussein, [iegy.net](https://iegy.net).

- Code: [Apache License 2.0](LICENSE). See [`NOTICE`](NOTICE).
- Specification: [CC BY 4.0](spec/LICENSE.md). Anyone may implement the format.

The license lets anyone use and change the code, provided they keep the author's
name, the `NOTICE` file and the copyright lines at the top of each file. The name
"TMO" is not covered by the license.
