<!--
Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
SPDX-License-Identifier: Apache-2.0
-->

# tmo-format

Read, verify, draw, convert and create [TMO](https://iegy.net/tmo/) documents
(`.tmo`) from Python. TMO is an open, Arabic-first replacement for PDF: fixed
pages that look the same everywhere, the real text in reading order,
signatures and password locks.

The package is the same Rust code as the `tmo` command-line tool. It needs
nothing else installed.

```sh
pip install tmo-format
```

```python
import tmo

# Open: every checksum is checked, the document validated and its
# signatures verified. A damaged file raises tmo.TmoError.
doc = tmo.open("report.tmo")            # tmo.open(path_or_bytes, password=...)
print(doc.title, doc.page_count, "pages", "rtl" if doc.info["rtl"] else "ltr")

for s in doc.signatures:
    # Trust a signer by fingerprint: anyone can write any name.
    print(s["signer"], s["fingerprint"], s["status"]["kind"])

print(doc.text)                          # the text in reading order
open("page-1.svg", "w").write(doc.page_svg(0))
doc.save_pdf("report.pdf")               # same look, real text, .tmo attached

# Create a document from Markdown, typeset into fixed pages.
data = tmo.build(
    "# عنوان\n\nفقرة بالعربي و English.\n\n![الشعار](logo.png)",
    paper="a4",                          # a3, a4, a5, b5, letter, legal; -landscape
    author="Mohammed",
    images={"logo.png": open("logo.png", "rb").read()},
)

# Sign it, and lock it with a password.
secret, public, fp = tmo.generate_key()  # keep `secret` private
signed = tmo.sign(data, secret, signer="Mohammed")
locked = tmo.encrypt(signed, "a strong password")
open("report.tmo", "wb").write(locked)

# Word, PDF and HTML files to Markdown and pictures, ready for build().
imported = tmo.import_file("letter.docx")
print(imported["markdown"])
```

| | |
|---|---|
| `tmo.open(source, password=None)` | A `Document`: `info`, `title`, `authors`, `signatures`, `encrypted`, `text`, `content()`, `outline()`, `image(id)`, `page_count`, `page_size(i)`, `page_svg(i)`, `text_layer(i)`, `to_pdf()`, `save_pdf(path)` |
| `tmo.build(markdown, ...)` | Markdown to `.tmo` bytes |
| `tmo.sign`, `tmo.generate_key`, `tmo.fingerprint` | Ed25519 signatures |
| `tmo.encrypt`, `tmo.is_encrypted` | Password locks (AES-256-GCM, Argon2id) |
| `tmo.import_file(source, kind=None)` | Word, PDF, HTML or `.tmo` to Markdown |
| `tmo.default_font()` | The Noto Naskh Arabic font that ships with the package |

## License

Apache-2.0. The bundled font is under the SIL Open Font License 1.1.
Copyright (c) 2026 Mohammed Hussein (https://iegy.net).
