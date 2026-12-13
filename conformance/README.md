<!--
Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
SPDX-License-Identifier: CC-BY-4.0
-->

# TMO conformance suite

Files for checking that a TMO reader follows the
specification ([1.0 candidate](../spec/tmo-spec-v1.0-rc2.md), [0.1](../spec/tmo-spec-v0.1.md)). `valid/` holds files a
conforming reader must open; `invalid/` holds files it must refuse. Each
invalid file breaks exactly one rule and is otherwise well formed, CRCs
included, so a reader that opens it has missed that rule.

[`manifest.json`](manifest.json) lists every file:

| Field | Meaning |
|---|---|
| `file` | Path from this folder |
| `expect` | `accept` or `reject` |
| `level` | `MUST`, or `SHOULD` for behaviour the specification recommends |
| `section` | The section of the specification the file tests |
| `description` | What the file contains |
| `password` | The password to open it with, if any |
| `pages` | For accepted files: the number of fixed pages |
| `text` | For accepted files: the document's text starts with this |
| `signatures` | For accepted files: each signature's status, in order (`valid`, `modified_after_signing` or `invalid`) |

A reader passes a file when it opens it (and draws every fixed page) if
`expect` is `accept`, and refuses it if `expect` is `reject`, with the
given password in both cases. "Refusing" means not showing the document:
reporting an error is enough.

## Running it

The reference implementation is checked against the suite on every
change (`cargo test`). By hand:

```sh
cargo run -p tmo-conformance -- check conformance
```

`generate` writes the files again from [`tool/src/main.rs`](tool/src/main.rs),
which builds most of them byte by byte. The files are reproducible except
the encrypted ones, whose keys and nonces are random each time.

```sh
cargo run -p tmo-conformance -- generate conformance
```

To test another implementation, read `manifest.json` and open each file
with it. The libraries make this short:

```python
import json, pathlib, tmo
root = pathlib.Path("conformance")
for case in json.loads((root / "manifest.json").read_text()):
    try:
        doc = tmo.open(root / case["file"], case.get("password"))
        opened = all(doc.page_svg(i) for i in range(doc.page_count))
    except tmo.TmoError:
        opened = False
    print("ok  " if opened == (case["expect"] == "accept") else "FAIL", case["file"])
```

The files and the manifest are under CC BY 4.0, like the specification;
the tool is under Apache-2.0.
