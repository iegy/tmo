# TMO File Format Specification — Version 1.0

> Status: **Final**, 14 December 2026. Version 1.0 keeps the file layout of
> version 0.1, states the rules that 0.1 left implicit, and adds styling,
> page setup, richer tables, picture placement, footnotes, drawings,
> equations, forms, annotations and attached files (Appendix B lists every
> change). Later 1.x versions only add what a 1.0 reader can safely ignore
> (§2.1).
> Author: Mohammed Hussein ([iegy.net](https://iegy.net)).
> Copyright © 2026 Mohammed Hussein. All rights not granted by the license below are reserved.
> License: this specification is published under
> [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). Anyone may
> implement it, in any software, open or closed.

## 0. Goals

TMO (`.tmo`) is a document format meant to replace PDF for final,
shareable documents. It keeps what PDF does well and fixes what it does badly.

| Goal | What it means |
|---|---|
| **G1 Fidelity** | A document looks the same on every conforming reader. Layout is stored, not recomputed. |
| **G2 Real text** | The real Unicode text is always stored, in logical order. Copy, search and screen readers work for every script, Arabic included. |
| **G3 Structure** | The semantic structure (headings, paragraphs, lists, tables) is mandatory, not optional. |
| **G4 Reflow** | A reader may display the semantic layer reflowed for small screens instead of the fixed pages. |
| **G5 Safe by design** | No executable content. Ever. No scripts, no launch actions, no embedded executables. |
| **G6 Simple** | The full specification stays short enough to read in an afternoon. |
| **G7 Trust** | Built-in modern signatures and encryption; append-only revisions keep signatures valid. |
| **G8 Escape hatch** | Every TMO document can be converted to PDF without loss of appearance. |

Non-goals: scripting, 3D, multimedia, and arbitrary vector art beyond
what documents need.

## 1. Conventions

- The words MUST, MUST NOT, SHOULD and MAY are used as in RFC 2119.
- All integers are **little-endian**, unsigned unless stated otherwise.
- `u16`, `u32`, `u64` are unsigned integers of 2, 4 and 8 bytes.
- Text inside chunks is UTF-8 without a byte-order mark.
- **CRC-32** is the ISO-HDLC CRC-32 (the one used by ZIP and PNG,
  polynomial `0x04C11DB7`, reflected, init and xorout `0xFFFFFFFF`).
- A **writer** creates or changes TMO files; a **reader** opens them to
  show, print, search or convert them. To **refuse** a file is to not show
  it, reporting an error instead.

## 2. File structure

A TMO file is a sequence of four kinds of blocks:

```
+----------------------+  offset 0
| Header (20 bytes)    |
+----------------------+
| Chunk data ...       |  stored chunk payloads, back to back
+----------------------+
| Chunk table          |  revision 1
+----------------------+
| Trailer (24 bytes)   |
+----------------------+  -- a file may end here, or an update may follow --
| More chunk data ...  |  revision 2 (incremental update, see §6)
| Chunk table          |
| Trailer (24 bytes)   |
+----------------------+  end of file
```

A reader MUST start from the **last 24 bytes** of the file (the trailer),
which point to the latest chunk table. This lets writers stream a file in a
single pass and lets updates be appended without rewriting earlier bytes.

### 2.1 Header

| Offset | Size | Field | Value |
|---|---|---|---|
| 0 | 8 | magic | `89 54 4D 4F 0D 0A 1A 0A` (`\x89TMO\r\n\x1a\n`) |
| 8 | 2 | version_major | `1` |
| 10 | 2 | version_minor | `0` |
| 12 | 4 | flags | reserved, MUST be `0` |
| 16 | 4 | header_crc | CRC-32 of bytes 0–15 |

The magic number follows the PNG design: the high-bit byte detects 7-bit
transfers, and the CR LF / LF pair detects line-ending conversion.

A reader MUST verify `header_crc` before trusting any other header field.
The header layout (these 20 bytes) is frozen: future versions keep it.

A reader MUST refuse a file whose `version_major` it does not support, and
a file whose header `flags` has any bit set. Version 0.1 files have the
same layout as 1.0 files: a 1.0 reader MUST read them as 1.0 files.

**Versions.** Minor versions of 1 only add things a 1.0 reader can safely
ignore: ancillary chunks and optional JSON fields. Anything a reader must
understand to show a document correctly (a new block type, mark, layout
item kind or critical chunk) needs a new major version, or is only used in
files that need it. A writer following this text writes `1` and `0` in the
header and `"1.0"` in the manifest (§4.1), and MUST NOT write a higher
minor version than the features the file uses need. A reader SHOULD accept a higher `version_minor` of a
supported major version; it still refuses, as everywhere in this
specification, anything critical it does not understand.

### 2.2 Chunk table

| Size | Field | Notes |
|---|---|---|
| 4 | table_magic | ASCII `TBL1` |
| 4 | revision | `1` for the first table, then +1 per update |
| 8 | prev_table_offset | Offset of the previous table, `0` for revision 1 |
| 4 | entry_count | Number of entries that follow |
| 40 × n | entries | See §2.3 |
| 4 | table_crc | CRC-32 of every preceding byte of this table |

The table of a revision lists **every** chunk that is part of that revision,
including chunks stored by earlier revisions. A reader therefore needs only
the latest table to read the latest revision.

Revision numbers MUST start at 1 and go up by exactly 1, and each table's
`prev_table_offset` MUST point to an earlier offset in the file. A reader
MUST refuse a file whose chain of tables breaks these rules.

### 2.3 Chunk table entry (40 bytes)

| Offset | Size | Field | Notes |
|---|---|---|---|
| 0 | 4 | type | Four ASCII letters, see §3 |
| 4 | 4 | id | Distinguishes chunks of the same type (fonts, images, ...) |
| 8 | 2 | encoding | `0` = stored, `1` = zstd (RFC 8878) |
| 10 | 2 | flags | bit 0: encrypted (§7.2). Other bits reserved, MUST be `0` |
| 12 | 4 | crc | CRC-32 of the **stored** bytes |
| 16 | 8 | offset | Absolute offset of the stored bytes |
| 24 | 8 | stored_len | Length of the stored bytes |
| 32 | 8 | raw_len | Length after decoding |

Rules:

- `(type, id)` pairs MUST be unique within one table.
- Chunk data MUST lie strictly between the header and the table that
  references it, and MUST NOT overlap another chunk.
- A reader MUST verify `crc` before decoding, and MUST verify that the
  decoded length equals `raw_len`. For a stored chunk (`encoding` 0),
  `raw_len` MUST equal `stored_len`.
- A reader MUST refuse an entry with an `encoding` other than 0 or 1, or
  with a reserved flag bit set.

### 2.4 Trailer (24 bytes)

| Size | Field | Notes |
|---|---|---|
| 8 | table_offset | Offset of the latest chunk table |
| 8 | table_len | Its total length in bytes, including `table_crc` |
| 8 | end_magic | ASCII `TMO_END` followed by one `0x00` byte |

The table MUST end exactly where its trailer begins: `table_offset +
table_len` equals the offset of the trailer. For the latest revision that
is the file length minus 24.

## 3. Chunk types

A chunk type is four ASCII letters. As in PNG, the **case of the first
letter** carries meaning:

- **Uppercase first letter, critical.** A reader that does not understand a
  critical chunk MUST refuse to display the document. Example: `CONT`.
- **Lowercase first letter, ancillary.** A reader MAY ignore an ancillary
  chunk it does not understand. Example: `meta`.

| Type | Kind | Count | Content |
|---|---|---|---|
| `MANI` | critical | exactly 1 | Manifest (§4.1) |
| `CONT` | critical | exactly 1 | Semantic content tree (§4.2) |
| `LAYT` | critical | 0 or 1 | Fixed layout: pages and positioned glyphs (§4.3) |
| `FONT` | critical | 0..n | One embedded font per chunk; `id` = font id (§4.4) |
| `IMAG` | critical | 0..n | One image per chunk; `id` = image id (§4.5) |
| `meta` | ancillary | 0 or 1 | Document metadata (§4.6) |
| `anno` | ancillary | 0 or 1 | Annotations: comments and highlights (§4.8) |
| `form` | ancillary | 0 or 1 | Answers to the form's fields (§4.9) |
| `atch` | ancillary | 0 or 1 | The list of attached files (§4.7) |
| `file` | ancillary | 0..n | One attached file per chunk; `id` = file id (§4.7) |
| `sign` | ancillary | 0..n | Digital signatures (§7.1) |
| `LOCK` | critical | 0 or 1 | Encryption key slots (§7.2) |

A document without `LAYT` is **reflow-only**: readers lay it out themselves,
like an e-book. A document with `LAYT` is **fixed**: readers MUST draw the
stored layout when showing pages.

For the chunks this version defines (except `FONT`, `IMAG` and `file`, which
hold files), the payload is JSON (RFC 8259). A later
version may add a compact binary encoding (CBOR) as an alternative
`encoding` value. The logical data model will not change.

## 4. Chunk payloads

### 4.1 `MANI`: manifest

```json
{
  "format": "tmo",
  "version": "1.0",
  "generator": "tmo-core 1.0.0",
  "lang": "ar",
  "dir": "rtl",
  "page_count": 3,
  "profile": "fixed"
}
```

| Field | Required | Meaning |
|---|---|---|
| `format` | yes | Always `"tmo"` |
| `version` | yes | Spec version the writer followed: `"1.0"` (files written under 0.1 say `"0.1"`) |
| `generator` | no | Software that wrote the file |
| `lang` | yes | Main language, BCP 47 tag (`ar`, `en`, `ar-EG`, ...) |
| `dir` | yes | Base direction: `"rtl"` or `"ltr"` |
| `page_count` | if fixed | Number of pages in `LAYT` |
| `profile` | yes | `"fixed"` (has `LAYT`) or `"reflow"` (no `LAYT`) |

`format` MUST be `"tmo"` and `lang` MUST NOT be empty. A `fixed` document
MUST have a `LAYT` chunk and a `page_count` equal to its number of pages; a
`reflow` document MUST NOT have a `LAYT` chunk. `MANI` and `CONT` MUST have
id 0.

### 4.2 `CONT`: semantic content

The content is a tree of **blocks**. Every block has a stable `id` (a short
string, unique in the document) that the layout layer refers to.

```json
{
  "blocks": [
    { "id": "b1", "type": "heading", "level": 1,
      "content": [ { "text": "تقرير الربع الأول" } ] },
    { "id": "b2", "type": "paragraph",
      "content": [
        { "text": "الإيرادات زادت بنسبة " },
        { "text": "12%", "marks": ["bold"] },
        { "text": " مقارنة بـ Q4." }
      ] },
    { "id": "b3", "type": "image", "image": 1,
      "alt": "رسم بياني للإيرادات" }
  ]
}
```

Block types: `heading` (with `level` 1–6), `paragraph`, `list`
(with `ordered` and `items`, each item a list of blocks), `table` (with
`rows`, each row a list of cells, each cell a list of blocks), `image`
(with `image` id and **required** `alt`), `code` (with `text` and an
optional `lang`), `quote` (with `blocks`), `page_break`, `toc`, and
`footnote` (with `blocks`), `drawing`, `math`, and `field`.

A `math` block is a display equation: its `text` (not empty) is written in
**linear Unicode notation**, for example `x² + y² = z²`, `∑ᵢ aᵢ`, `√(b² − 4ac)`
or `a/b`; it is not TeX and has no markup, so every reader can show it and
read it. Layout engines set it on its own line, centred, **left to right**
whatever the document's direction, and give it a `block` like a paragraph.
It MAY have an `alt`: how to read it aloud, which MUST NOT be empty. A
reader SHOULD use a font that has the mathematical symbols.

A `field` block is a place where the reader types or ticks an answer. It has
a `name` (not empty, **unique** in the document: the answer is stored under
it), a `label` (not empty: the question, drawn above the box and used as its
accessible name) and a `kind`: `text` (one line), `multiline`, `checkbox` or
`choice`. A `choice` has `options` (a list of different, non-empty strings)
and no other kind has any. Optional: `required` (the reader's software asks
for it before saving; default false), `max_length` (characters, > 0, only for
`text` and `multiline`) and `width` (tu, > 0; the text width when absent;
ignored for a checkbox, which is square). The answers are **not** part of the
content: they live in the `form` chunk (§4.9), so filling a form changes
nothing that was signed. In Markdown a field is a ` ```form ` block holding
this object as JSON.

A `drawing` block is a vector picture: a `width` and `height` in tu (> 0)
and `shapes`, drawn in that box and scaled down, shapes and all, to fit
the text width and the page like an `image`. It MUST have a non-empty
`alt` text, and MAY have a `caption`, like an `image`. A **shape** is `{ "d": "...", "fill": "#RRGGBB",
"stroke": "#RRGGBB", "stroke_width": 100, "even_odd": false }`: at least
one of `fill` and `stroke`; `stroke_width` in tu (> 0, 100 when absent);
`even_odd` selects the even-odd fill rule instead of non-zero. `d` is
**path data**, a strict subset of SVG's: absolute commands `M x y`, `L x
y`, `C x1 y1 x2 y2 x y`, `Q x1 y1 x y` and `Z`, each command letter
written for each segment, numbers separated by spaces or commas, whole
numbers in tu (|n| ≤ 2³⁰), y downward from the top-left corner of the
drawing. A path MUST start with `M`, and MUST NOT have more than 100 000
segments. Anything else (relative commands, arcs, decimals, units) MUST
be refused. Converters turn SVG's richer syntax into this.

A `footnote` block holds the text of a footnote. It is not shown where it
stands: spans with a `note` mark refer to it, and readers show it at the
foot of the page (or column) of its first reference; reflowing readers
show it at the end, or on demand. Footnotes MUST stand at the top level
of `blocks` (not inside another block, nor in a page header or footer),
and their blocks MUST NOT include a `toc` or a `page_break`. A layout
engine SHOULD draw a footnote that no line of the body refers to (one
referred to only from a table, say) after the body.

A `toc` block is a **table of contents** that the layout engine fills in:
it lists the headings of the document whose `level` is at most the
block's `levels` (1–6, default 3), in order, each with the number of the
page it is printed on and an internal link to it. It has no text of its
own: reflowing readers build the list from the headings.

Block ids MUST be non-empty and unique across the whole tree, nested blocks
included. A heading's `level` MUST be 1 to 6. A reader MUST refuse content
with a block type or a mark this version does not define (see "Versions",
§2.1), so that it never shows a document with parts silently missing.

Inline content is a list of **spans**: `{ "text": "...", "marks": [...] }`.
Marks: `bold`, `italic`, `underline`, `strike`, `code`, `sup`, `sub`,
`page`, `pages`, and the marks with a value: `{ "link": "https://..." }`,
`{ "color": "#C62828" }`, `{ "highlight": "#FFF59D" }` (a shade behind the
text), `{ "size": 1600 }` (font size in tu, > 0) and `{ "font": "Amiri" }`
(a font family name, not empty), and `{ "note": "n1" }`: a footnote
reference, which MUST name a `footnote` block. The span's text (usually a
number) is what is shown, raised like `sup`; writers number the notes.
Colors here and everywhere in `CONT` have
the form given in §4.3. A span marked `page` or `pages` in a page header or
footer (§4.2.3) shows the number of the page it is drawn on, or the number
of pages, in place of its text; elsewhere its text is shown as is.

A `link` is an address (`https:`, `http:` or `mailto:`) or an **internal
link**: `#` followed by the `id` of a block of the document, which MUST
exist. A link MUST NOT be empty. Readers MUST NOT follow links with any
other scheme (§5).

Text MUST be stored in **logical order** (the order it is typed and read),
never in visual order. This one rule is what makes Arabic copy and search
work, which PDF does not guarantee.

A run of spans marked `code` (inline code) is a **directional isolate**
whose direction is that of its first strong character, as if it were
wrapped in FSI … PDI (UAX #9). Layout engines and reflowing readers MUST
treat it so: inside an Arabic sentence, `.tmo` is shown as `.tmo`, not
`tmo.`. Neighbouring `code` spans form one isolate.

Every `image` block MUST have a non-empty `alt` text. Readers MAY use
`alt` for screen readers and for reflow mode.

An `image` block's `image` is the `id` of an `IMAG` chunk (§4.5), or `0`
when the picture is not in the file (a converter could not find or read
it). Readers show the `alt` text in place of image `0`. Any other id MUST
name an `IMAG` chunk of the file. An `image` block MAY have a `width`: the
preferred width in tu (> 0), for example the size the picture had in the
document it was converted from. Without one, a layout engine SHOULD use
the picture's natural size at 96 pixels per inch (1 px = 75 tu). Either
way it is scaled down to fit the text width and the page. An `image`
block MAY have a `caption`: spans shown under the picture.

An `image` block MAY also say how it sits on the page:

- `rotate`: degrees clockwise, an integer 0–359 (absent means 0). The
  picture turns about its centre; with the text, it takes the room of its
  turned box.
- `wrap`: `"inline"` (the default: the picture has its own place between
  the blocks around it), `"front"` (drawn over the text) or `"behind"`
  (drawn under the text, like a watermark). A picture in front of or
  behind the text takes no room: the text flows as if it were not there.
- `position`: `[x, y]` in tu, for a picture in front of or behind the
  text: the top-left corner of its turned box, measured from the top-left
  corner of the text area (inside the margins) of the page the block falls
  on. Without one, the picture is at the place it would have with the
  text. Layout engines SHOULD keep at least half of the picture on the
  page. Readers MUST ignore `position` for an inline picture.

```json
{ "id": "b7", "type": "image", "image": 2, "alt": "ختم الشركة",
  "width": 7200, "rotate": 15, "wrap": "behind", "position": [30000, 52000] }
```

#### 4.2.1 Block styles

Every block except `page_break` MAY have a `style` object. Each field is
optional; what is left out comes from the reader's defaults, and `color`,
`size`, `font`, `align` and `dir` are also inherited by the blocks inside
a list, quote or table. Lengths are in tu.

```json
{ "id": "b4", "type": "paragraph",
  "style": { "align": "justify", "line_height": 150, "first_line": 1200,
             "space_after": 600, "color": "#1F2328", "background": "#E3F2FD" },
  "content": [ { "text": "..." } ] }
```

| Field | Meaning |
|---|---|
| `align` | `start`, `end`, `center` or `justify`. `start` is the side lines start on: the right in Arabic, the left in English. A justified paragraph's last line is set like `start`. Images use `start`, `end` and `center`. |
| `dir` | `rtl` or `ltr`: the base direction of the text, instead of its first strong letter. |
| `line_height` | Distance between baselines in percent of the font's own line height (100 single, 200 double); > 0. |
| `space_before`, `space_after` | Space above and below the block, instead of the reader's default; ≥ 0. |
| `indent_start`, `indent_end` | Indents on the start side and the other side; ≥ 0. |
| `first_line` | Extra indent of a paragraph's first line; negative for a hanging indent. |
| `color` | Text color. |
| `background` | Shade behind the block. |
| `size` | Font size; > 0. |
| `font` | Font family name; not empty. A reader without that font uses its own. |

#### 4.2.2 Tables

A table's `rows` are lists of **cells**. A cell is a list of blocks, or,
when it has settings, an object:

```json
{ "blocks": [ ... ], "colspan": 2, "rowspan": 1,
  "background": "#FFE0B2", "valign": "middle" }
```

`colspan` and `rowspan` (≥ 1, default 1) are the columns and rows the
cell covers; a cell that another cell covers is left out of its row. Each
cell goes in the first column of its row that no earlier cell covers.
`valign` is `top`, `middle` or `bottom`. A table MAY have `widths`
(relative column widths, each > 0, one per column), `header_rows` (the
number of rows at the top that head the table and are repeated on each
page) and `border` (`{ "width": 50, "color": "#D0D7DE" }`, width ≥ 0;
0 draws no lines). The first column is on the start side.

#### 4.2.3 Page setup

The content MAY have a `page` object, and a `page_break` block MAY have
one too: it then applies to the pages from that break on. What a page
setup leaves out stays as it was before it.

```json
{ "page": {
    "width": 59528, "height": 84189,
    "margins": { "top": 5669, "bottom": 5669, "start": 5669, "end": 5669 },
    "columns": 2, "column_gap": 2400,
    "header": [ { "id": "hd", "type": "paragraph",
                  "content": [ { "text": "تقرير الربع الأول" } ] } ],
    "footer": [ { "id": "ft", "type": "paragraph", "style": { "align": "center" },
                  "content": [ { "text": "صفحة " }, { "text": "1", "marks": ["page"] },
                               { "text": " من " }, { "text": "1", "marks": ["pages"] } ] } ],
    "numbers": true, "first_number": 1 } }
```

`width` and `height` are > 0; margins ≥ 0, with `start` on the side lines
start on; `columns` ≥ 1, filled from the start side; `column_gap` ≥ 0.
`header` and `footer` are blocks drawn in the top and bottom margin of
every page; their ids are block ids like any other. `numbers` asks for a
page number at the foot of pages that have no footer. `first_number` is
the number of the first page this setup applies to.

Styles and page setups are instructions to layout engines. A fixed
document's `LAYT` (§4.3) already shows their result, and is what readers
draw.

### 4.3 `LAYT`: fixed layout

Coordinates are integers in **TMO units (tu)**: 1 tu = 1/100 point =
1/7200 inch. Integers keep the layout exact and the same on every machine.
The origin is the **top-left** corner of the page, y grows downward.

```json
{
  "pages": [
    {
      "width": 59528, "height": 84189,
      "items": [
        { "kind": "glyphs", "block": "b1", "font": 1, "size": 2400,
          "color": "#1A1A1A", "x": 52000, "y": 9000,
          "glyphs": [ [412, 0, 0], [87, 1310, 0], [530, 2105, -380] ],
          "clusters": [ [0, 0], [1, 1], [2, 3] ] },
        { "kind": "image", "block": "b3", "image": 1,
          "x": 7000, "y": 20000, "w": 45000, "h": 25000 },
        { "kind": "rect", "x": 7000, "y": 18000, "w": 45528, "h": 30,
          "fill": "#CCCCCC" }
      ]
    }
  ]
}
```

- `glyphs` items draw a run of glyphs from one font at one size.
  - `x` and `y` place the run: `y` is the **baseline**.
  - `glyphs` is a list of `[glyph_id, x, y]` triples in tu, in **visual**
    order (left to right): `x` is relative to the run's `x`, and `y` is the
    offset from the baseline, positive downward (non-zero mostly for marks
    such as Arabic harakat).
  - `block` names the `CONT` block the run comes from. A run **without**
    `block` is *decoration*: list bullets and numbers, page numbers, and
    similar marks that are not part of the document's text. Readers MUST
    leave decoration out of copy, search and screen-reader output, and
    decoration MUST NOT have `clusters`.
  - `clusters` maps glyphs back to text: each `[glyph_index, char_index]`
    pair says that glyph starts the cluster beginning at that character
    index (Unicode scalar values) in the block's text. Selection and copy
    use this map. The text itself always comes from `CONT`.
  - `block`, when present, MUST name a `CONT` block that has text (a
    heading, paragraph, code, math or field block; for a field, its
    label), and every `clusters` pair MUST point inside the run's glyphs
    and the block's text, in increasing glyph order.
  - `size` is the font size in tu and MUST be greater than 0.
  - `bold` (tu, ≥ 0) asks for **synthetic bold**: the outlines are filled
    and also stroked in the run's color with a line this wide. `slant`
    asks for **synthetic italic**: the glyphs lean right by `slant`
    thousandths of their height above the baseline (`x' = x + slant/1000 ×
    height`). Both are for fonts that have no bold or italic face; 0 or
    absent means none.
- `font` is the `id` of a `FONT` chunk. Writers SHOULD number fonts from 1.
- `image` items draw an `IMAG` chunk scaled into the given box (`x`, `y`
  is its top-left corner; `w`, `h` ≥ 0). The `image` MUST name an `IMAG`
  chunk of the file. An item MAY have `rotate` (degrees clockwise, 0–359):
  the box is then turned about its centre. Readers SHOULD expose the
  block's `alt` text to assistive technology.
- Items are drawn in the order they are listed, each over the ones before
  it: a picture behind the text comes before the text items of its page.
- `rect` items draw filled rectangles (rules, table borders, backgrounds).
- `path` items draw a shape: `x`, `y` (the top-left corner of the
  drawing, in tu) and the fields of a shape (§4.2): `d`, `fill`,
  `stroke`, `stroke_width` and `even_odd`; the coordinates in `d` are
  relative to `x`, `y`. A `path` MAY name its `block`, which MUST then
  exist. Shapes have no `clusters`: they are not text, and readers expose
  the drawing's `alt` instead.
- `link` items mark a clickable area (`x`, `y`, `w`, `h`, with `w`, `h` ≥
  0) and its `href`, with the rules of a `link` mark (§4.2). They draw
  nothing. A layout engine writes one for each linked run of text and for
  each entry of a table of contents.
- `field` items (`block`, `x`, `y`, `w`, `h`, with `w`, `h` > 0) are the box of
  a `field` block, which `block` MUST name. A layout engine draws the label as
  text and the empty box as rectangles, then writes one `field` item; readers
  put their control (a text box, a check box, a menu) over it. The item draws
  nothing itself.
- Colors are `#RRGGBB` or `#RRGGBBAA` in sRGB, or `cmyk(c, m, y, k)` for
  print: four whole percents from 0 to 100, separated by commas (spaces
  allowed), no transparency. A reader MUST refuse any other form. A CMYK
  colour is kept as such for printing: exporters to PDF SHOULD write it
  as DeviceCMYK, and readers that show it on a screen convert it plainly
  to RGB, `255 × (1 − c) × (1 − k)` for red and likewise for green and
  blue. The format does not say which inks or profile a printer uses.
- Pages MUST have a width and height greater than 0. An `image` item MAY
  name its `block`, which MUST then exist.
- Each page has its own size, so one document can mix sizes and
  orientations. Common sizes, portrait (swap for landscape):

  | Paper | tu |
  |---|---|
  | A3 | `84189 × 119055` |
  | A4 | `59528 × 84189` |
  | A5 | `41953 × 59528` |
  | B5 (ISO) | `49890 × 70866` |
  | US Letter | `61200 × 79200` |
  | US Legal | `61200 × 100800` |

#### Printing

A fixed page is meant to come out of a printer exactly as it is drawn.
A reader that prints:

- MUST print each page at its own size (1 tu = 1/7200 inch), without
  scaling it, without adding margins, headers or footers, and with every
  page on its own sheet. When the paper in the printer differs, the
  reader MAY scale the page to fit, and SHOULD tell the user it did.
- MUST print the colors and backgrounds of the page.
- SHOULD print vector drawings and glyph outlines as such, not as
  low-resolution pictures.
- SHOULD keep the text of the page in the printed output when that
  output is a file (for example "print to PDF"), so it can still be
  searched and copied.

A converter to PDF SHOULD ask PDF readers to print at actual size
(`/ViewerPreferences << /PrintScaling /None >>`).

A converter to PDF SHOULD keep the logical text of every line (for
example as `/ActualText`). Many PDF readers ignore it and rebuild a line
from its glyphs, reversing right-to-left text character by character, the
characters of one glyph included; so the `ToUnicode` text of a glyph that
stands for several right-to-left characters (a letter and its marks, a
ligature) SHOULD be written in reverse, which gives these readers the
logical order back.

### 4.4 `FONT`: embedded fonts

The payload is a complete OpenType (TrueType or CFF) font, usually subset to
the glyphs the document uses. A subset MAY renumber glyphs and MAY drop
tables that fixed rendering does not need (such as `cmap`, `GSUB` and
`GPOS`): `LAYT` addresses glyphs by id, so a fixed document never needs to
shape text again. A fixed document MUST embed every font its
`LAYT` references. Readers MUST NOT substitute system fonts in fixed mode.

### 4.5 `IMAG`: images

The payload is a PNG, JPEG or WebP file, recognized by its own magic bytes.
Readers MUST support PNG and JPEG. WebP support is RECOMMENDED. Ids start
at 1 (`0` means "no picture", §4.2).

Writers SHOULD store images with `encoding = 0` (stored): these formats
are already compressed. To bound the memory a reader needs to decode one,
an image MUST NOT be wider or taller than 16384 pixels or have more than
64,000,000 pixels; readers MUST reject larger images, and SHOULD check the
size from the file's header before decoding it. A reader that fails to
decode an image MUST still show the rest of the page.

### 4.6 `meta`: metadata

```json
{
  "title": "تقرير الربع الأول",
  "authors": ["..."],
  "created": "2026-12-12T19:00:00Z",
  "modified": "2026-12-12T19:00:00Z",
  "subject": "...",
  "keywords": ["..."]
}
```

All fields are optional. Unknown fields MUST be preserved by editors.

### 4.7 `atch` and `file`: attached files

A document may carry other files: the spreadsheet behind a table, the
source of a drawing. Each file's bytes are one `file` chunk, with ids from
1. The `atch` chunk (id 0) says what they are:

```json
{
  "files": [
    { "id": 1, "name": "الأرقام.csv", "mime": "text/csv",
      "description": "الأرقام الأصلية للجدول" }
  ]
}
```

- `name` is a file name with no folder: it is not empty, has at most 255
  characters, is not `.` or `..`, and has no control characters, no `/`,
  `\` or `:`, and no bidirectional embedding or override characters
  (U+202A–U+202E, U+2066–U+2069), which could disguise its extension.
  No two names in a document are the same ignoring case.
- `mime` is a media type, `type/subtype`. `description` is optional.
- Every listed `id` has a `file` chunk; a `file` chunk that is not listed
  is ignored.

Readers MUST only offer attached files for saving, at the user's request,
under their `name`. They MUST NOT open, run or show them by themselves
(§5). Attachments are ancillary: a reader that ignores them shows the
document the same way.

### 4.8 `anno`: annotations

Comments and marks that readers add on top of the document. They live
outside `CONT`, so adding them (in a new revision, §6) changes neither the
content nor anything signed before (§7.1).

```json
{
  "annotations": [
    { "id": "n1", "kind": "highlight", "block": "p3", "range": [12, 30],
      "text": "رقم مهم", "author": "محمد", "date": "2026-12-13T10:00:00Z",
      "color": "#FFF176" },
    { "id": "n2", "block": "p3", "text": "موافق", "reply_to": "n1" }
  ]
}
```

| Field | Meaning |
|---|---|
| `id` | Unique, not empty. |
| `kind` | `note` (default), `highlight`, `underline` or `strike`. |
| `block` | Id of the block it is on; MUST exist. |
| `range` | Characters `[start, end)` of the block's text (counted as in `clusters`, §4.3); `start < end ≤` the text's length. The whole block when absent. |
| `text` | The comment, plain text. |
| `author`, `date` | Who and when (ISO 8601). |
| `color` | A colour (§4.3). |
| `reply_to` | Id of another annotation this one answers. |

Readers show annotations over the page or the text and MAY hide them; they
are never part of the document's text, so copying and searching ignore
them. Exporters may map them to the target format's own annotations.

### 4.9 `form`: answers to form fields

What readers filled into the document's `field` blocks (§4.2). Like
annotations (§4.8), answers live outside `CONT` and are added in a new
revision (§6), so the content and everything signed before stay as they were.

```json
{ "values": { "full_name": "محمد حسين", "city": "أسوان", "agree": true } }
```

Each key MUST be the `name` of a `field` block, and the value MUST fit it:
a `checkbox` takes `true` or `false`; a `choice` takes one of its `options`
(or the empty string for none); `text` takes a string with no line break and
`multiline` a string, both of at most `max_length` characters (at most
100 000 when it is absent). A reader MUST refuse a file whose answers do not
fit. A field with no answer has no entry. The chunk is ancillary: a reader that
ignores it shows the empty form.

A reader that lets people fill a form MUST keep the original bytes: it writes
the answers as a new revision of a copy (§6) and MUST NOT alter the file it
opened. It SHOULD ask for `required` fields before saving. An exporter to PDF
maps each field to the PDF's own form field and fills it with the answer.

## 5. Security requirements

These are not options. They define the format.

1. A TMO file MUST NOT contain executable content: no scripts, macros,
   launch actions, or embedded programs. Readers MUST NOT execute anything
   found in a file.
2. Links are data. A reader MUST show the target to the user and MUST NOT
   open it without a user action.
3. Readers MUST bound their resource use: a reader MAY refuse chunks whose
   `raw_len` exceeds a configurable limit (the reference implementation
   uses 1 GiB per chunk) and MUST NOT allocate memory based on unchecked
   lengths.
4. A reader MUST treat every offset and length as untrusted and check it
   against the file size before reading.
5. Attached files (§4.7) are data. A reader MUST NOT open or run them; it
   may only save them where the user chooses.
6. Form answers (§4.9) are data. They have no calculations, scripts or
   validation code, and a reader MUST NOT send them anywhere by itself.

## 6. Incremental updates (revisions)

To change a document without touching earlier bytes, a writer appends:

1. the stored data of new or changed chunks,
2. a new chunk table whose `revision` is the previous one plus 1, whose
   `prev_table_offset` points to the previous table, and that lists every
   chunk of the new revision (old chunks keep their old offsets),
3. a new trailer.

A chunk is removed simply by leaving it out of the new table. Because old
bytes never change, older signatures stay verifiable and every previous
revision can still be shown by following `prev_table_offset`.

Writers MAY instead rewrite the whole file as a single revision
("compaction"), which drops history and old signatures.

## 7. Trust

TMO uses only standard, widely reviewed primitives: SHA-256, Ed25519
(RFC 8032), AES-256-GCM and Argon2id (RFC 9106). Integers below are
little-endian, as everywhere in this format; `||` is concatenation.

### 7.1 Signatures (`sign`)

A signature covers one revision. Signing appends a new revision that adds a
`sign` chunk (§6), so the bytes being signed never change and several
people can sign one after another.

**Revision digest.** For a revision `r`, let `E` be its table entries
except `sign` chunks, sorted by `(type, id)`. For each entry, `P(e)` is the
decoded payload, or, if the entry is encrypted (flags bit 0), its stored
bytes. Then:

```
D(r) = SHA-256( "TMO digest v1" 0x00 || u32 count(E) ||
                for each e in E: type (4) || id (u32) || flags (u16) || SHA-256(P(e)) )
```

Because signatures are left out, adding one does not change the digest, and
because encrypted chunks are hashed as stored, signatures of an encrypted
document can be checked without the password.

**Signed message.** With `time` and `signer` as UTF-8 (empty when absent,
at most 1024 bytes each):

```
M = "TMO signature v1" 0x00 || u32 revision || D(revision) (32) ||
    u16 len(time) || time || u16 len(signer) || signer
```

The signature is Ed25519 over `M`. The `sign` payload is JSON:

```json
{
  "alg": "ed25519",
  "revision": 1,
  "digest": "<base64 D(revision), informative>",
  "public_key": "<base64, 32 bytes>",
  "signature": "<base64, 64 bytes>",
  "signer": "optional display name",
  "time": "2026-12-12T19:00:00Z"
}
```

**Verifying.** A reader collects every distinct `sign` chunk from all
revisions (a signature removed in a later revision is still reported, as
removed), recomputes `D` for the revision it names, and checks the Ed25519
signature over `M`; `digest` is never trusted. It then reports one of:

- **valid**: the signature verifies and `D(latest) = D(signed revision)`,
  i.e. nothing but signatures was added since;
- **valid, but changed after signing**: the signature verifies, but later
  revisions added, changed or removed chunks. Readers SHOULD list them;
- **invalid**: the signature does not verify or is malformed.

`signer` and `time` are the signer's own claims. Trust comes from the
public key: readers SHOULD show its **fingerprint**, the first 10 bytes of
SHA-256(public key) as upper-case hex in groups of four, so people can
compare it with one they received another way. Certificate chains and
trusted timestamps are left to a later version.

### 7.2 Encryption (`LOCK`)

An encrypted document has a `LOCK` chunk (id 0, stored as plain JSON) and
every other chunk, except `sign`, encrypted. `LOCK` is critical, so a
reader that does not support encryption refuses the file instead of
misreading it.

```json
{
  "alg": "aes-256-gcm",
  "recipients": [{
    "type": "password",
    "kdf": "argon2id",
    "salt": "<base64, 16 bytes>",
    "m_kib": 65536, "t": 3, "p": 1,
    "wrapped_key": "<base64: nonce (12) || ciphertext and tag>"
  }]
}
```

- A random 256-bit **content key** encrypts the chunks. Each recipient
  wraps it: for a password, `KEK = Argon2id(password, salt, m_kib, t, p)`
  (version 0x13, 32-byte output), and `wrapped_key` is AES-256-GCM of the
  content key under `KEK` with associated data
  `"TMO key v1" 0x00 || SHA-256(u32 n || for each encrypted entry, sorted:
  type || id (u32) || encoding (u16) || raw_len (u64))`. This binds the key to
  the exact set of encrypted chunks: none can be added or removed.
- Each chunk's stored bytes are `nonce (12) || AES-256-GCM(content key,
  encoded bytes)`, with a fresh random nonce and associated data
  `"TMO chunk v1" 0x00 || type || id (u32) || encoding (u16) || raw_len (u64)`.
  The entry keeps its `encoding` and `raw_len`, sets flags bit 0, and its
  `crc` covers the encrypted bytes. Chunks therefore cannot be swapped.
- A reader MUST refuse an encrypted document that also holds an
  unencrypted chunk other than `LOCK` and `sign`, MUST reject Argon2
  parameters above `m_kib` 524288, `t` 16 or `p` 8 (§5), and SHOULD not
  tell a wrong password apart from a modified file.
- Encrypting or decrypting writes a new file with one revision; earlier
  revisions and signatures are not kept. Sign after encrypting to have a
  signature that anyone can check without the password.

Public-key recipients are left to a later version.

## 8. Conformance

- A **conforming writer** produces files that follow §2–§7.
- A **conforming reader** verifies all CRCs, enforces §5, refuses every
  file this specification says to refuse, and, for fixed documents, draws
  `LAYT` exactly.
- A **conforming converter** to PDF keeps the appearance of every page and
  SHOULD write the semantic structure as Tagged PDF.

The **conformance suite** (`conformance/` in the reference repository)
holds files a reader must open and files it must refuse, each invalid one
breaking a single rule, with a manifest of what to expect. A conforming
reader passes every `MUST` file in it. The suite is part of the
specification's test material, not of its text: where they disagree, the
text wins and the suite is corrected.

## Appendix A. Why not ...

- **ZIP container (like DOCX or EPUB)?** ZIP's central directory and local
  headers duplicate data and allow inconsistencies, and ZIP has no native
  append-with-history. A small purpose-built container is simpler to verify.
- **Floating-point coordinates?** Floats print differently in different
  languages and libraries. Integer tu keeps files byte-for-byte reproducible.
- **Storing only glyphs, like PDF?** Then the real text is lost. TMO stores
  text (`CONT`) and glyphs (`LAYT`) and links them (`clusters`).

## Appendix B. Changes from version 0.1

The file layout is unchanged: every valid 0.1 file is a valid 1.0 file,
and 1.0 readers read both. What changed is what the text says:

- Version numbers: files say 1.0 (header and manifest). A policy for
  minor versions (§2.1, "Versions").
- Rules that 0.1 implied and the reference reader already enforced, now
  stated: header flags and entry flags set to reserved bits, unknown
  encodings, stored chunks with `raw_len` ≠ `stored_len`, a table that does
  not end at its trailer, and a broken chain of revisions are refused
  (§2); `format`, `lang`, `profile` and `page_count` must agree with the
  file (§4.1); heading levels, `alt` texts, block and layout references,
  glyph sizes, colours and page sizes are checked (§4.2, §4.3).
- Unknown block types and marks are refused rather than skipped (§4.2).
- Conformance refers to the conformance suite (§8).

Release candidate 2 added styling. Files that use none of it are unchanged.

- Marks `color`, `highlight`, `size`, `font`, `page` and `pages` (§4.2).
- Block `style` (§4.2.1), table cells with spans, backgrounds and vertical
  alignment, column `widths`, `header_rows` and `border` (§4.2.2), image
  `caption` (§4.2), and page setups for the document and at page breaks
  (§4.2.3).
- `bold` and `slant` on `glyphs` items (§4.3).
- Attached files: `atch` and `file` chunks (§4.7).
- Annotations: the `anno` chunk, reserved until now, is defined (§4.8).
- Internal links (`#` and a block id), the `toc` block (§4.2) and `link`
  items (§4.3).
- Footnotes: the `footnote` block and the `note` mark (§4.2).
- Vector drawings: the `drawing` block (§4.2) and `path` items (§4.3).
- Equations: the `math` block (§4.2).
- Print colours: `cmyk(c, m, y, k)` wherever a colour is allowed (§4.3).
- Forms: the `field` block (§4.2), `field` items (§4.3) and the `form` chunk,
  reserved until now, is defined (§4.9).

Version 1.0, after release candidate 2:

- Picture placement: `rotate`, `wrap` and `position` on `image` blocks
  (§4.2), and `rotate` on `image` items (§4.3). Items are drawn in order
  (§4.3).
- Writers write version 1.0 (§2.1, §4.1); certificate chains, trusted
  timestamps and public-key recipients are left to a later version.
