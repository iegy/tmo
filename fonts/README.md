Noto Naskh Arabic, from https://github.com/google/fonts (ofl/notonaskharabic).
Licensed under the SIL Open Font License 1.1, see OFL.txt.

It is the default font of `tmo build` (built into the `tmo` tool), the
font of the web viewer's create page, and the font of the test suite.

crates/tmo-wasm/fonts/DejaVuSansSymbols-subset.ttf (kept beside the code
that embeds it, so the crate builds on its own) is DejaVu Sans reduced to Latin-1, Greek,
punctuation, super- and subscripts, arrows, mathematical operators and
a few more symbol blocks (118 KB). It is the last fallback behind Noto
Naskh Arabic, so equations and symbols like ± ² √ ∑ ≤ → show instead of
empty boxes. DejaVu's licence (Bitstream Vera licence, changes in the
public domain) is in crates/tmo-wasm/fonts/DEJAVU-LICENSE.txt.

The editor's font list (the create page) adds three more, each fetched
only when a document uses it, and embedded as a subset like any font:

- Amiri-Regular.ttf, the Amiri typeface by Khaled Hosny. Copyright
  2010-2022 The Amiri Project Authors (https://github.com/aliftype/amiri).
- NotoKufiArabic-Regular.ttf (Noto Kufi Arabic). Copyright 2019 Google LLC.
- NotoSansArabic-Regular.ttf (Noto Sans Arabic). Copyright 2015-2020
  Google LLC.

All three are licensed under the SIL Open Font License 1.1 (OFL.txt).
