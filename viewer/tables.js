// Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
// SPDX-License-Identifier: Apache-2.0

// Tables in the editor as a grid: every cell with its row, column and spans,
// so rows and columns can be added and removed, and cells merged and split,
// without breaking merged cells. Column 0 is on the start side (the right in
// Arabic), the same as the document's tables.

const EMPTY = "<br>";

/** The grid of a table: `{ rows, cols, header, cells: [{ r, c, rs, cs, el }] }`.
 *  Holes in ragged rows are filled with empty cells. */
export function gridOf(table) {
  const taken = [];
  const cells = [];
  const trs = [...table.rows];
  let header = 0;
  let body = false;
  trs.forEach((tr, r) => {
    taken[r] = taken[r] || [];
    let c = 0;
    let heads = tr.cells.length > 0;
    for (const el of tr.cells) {
      while (taken[r][c]) c++;
      const rs = Math.max(1, Math.min(el.rowSpan || 1, trs.length - r));
      const cs = Math.max(1, el.colSpan || 1);
      for (let i = r; i < r + rs; i++) {
        taken[i] = taken[i] || [];
        for (let j = c; j < c + cs; j++) taken[i][j] = true;
      }
      cells.push({ r, c, rs, cs, el });
      if (el.tagName !== "TH") heads = false;
      c += cs;
    }
    if (heads && !body) header++;
    else body = true;
  });
  const g = { rows: trs.length, cols: Math.max(0, ...taken.map((t) => t.length)), header, cells, table };
  if (header >= g.rows) g.header = 0;
  fillHoles(g);
  return g;
}

function newCell() {
  const td = document.createElement("td");
  td.innerHTML = EMPTY;
  return td;
}

function fillHoles(g) {
  for (let r = 0; r < g.rows; r++)
    for (let c = 0; c < g.cols; c++) if (!at(g, r, c)) g.cells.push({ r, c, rs: 1, cs: 1, el: newCell() });
}

/** The cell covering row `r`, column `c`. */
export function at(g, r, c) {
  return g.cells.find((x) => r >= x.r && r < x.r + x.rs && c >= x.c && c < x.c + x.cs) || null;
}

/** The grid cell of a `td` or `th`. */
export const cellOf = (g, el) => g.cells.find((x) => x.el === el) || null;

/** Puts the grid back into its table: rows in order, cells by column,
 *  header rows as `th`. */
export function render(g) {
  const t = g.table;
  [...t.querySelectorAll(":scope > thead, :scope > tbody, :scope > tfoot, :scope > tr")].forEach((n) => n.remove());
  const body = document.createElement("tbody");
  for (let r = 0; r < g.rows; r++) {
    const tr = document.createElement("tr");
    for (const x of g.cells.filter((x) => x.r === r).sort((a, b) => a.c - b.c)) {
      const tag = r < g.header ? "TH" : "TD";
      if (x.el.tagName !== tag) x.el = retag(x.el, tag);
      x.el.rowSpan = x.rs;
      x.el.colSpan = x.cs;
      if (x.rs === 1) x.el.removeAttribute("rowspan");
      if (x.cs === 1) x.el.removeAttribute("colspan");
      tr.append(x.el);
    }
    body.append(tr);
  }
  t.append(body);
  putWidths(t, widthsOf(t, g.cols));
}

function retag(el, tag) {
  const n = document.createElement(tag);
  for (const a of el.attributes) n.setAttribute(a.name, a.value);
  n.append(...el.childNodes);
  return n;
}

/** Adds an empty row before row `r` (r = rows adds one at the end). */
export function insertRow(g, r) {
  for (const x of g.cells) {
    if (x.r >= r) x.r++;
    else if (x.r + x.rs > r) x.rs++;
  }
  g.rows++;
  if (r < g.header) g.header++;
  for (let c = 0; c < g.cols; c++) if (!at(g, r, c)) g.cells.push({ r, c, rs: 1, cs: 1, el: newCell() });
}

/** Adds an empty column before column `c`, keeping the widths. */
export function insertCol(g, c) {
  const w = widthsOf(g.table, g.cols);
  for (const x of g.cells) {
    if (x.c >= c) x.c++;
    else if (x.c + x.cs > c) x.cs++;
  }
  g.cols++;
  for (let r = 0; r < g.rows; r++) if (!at(g, r, c)) g.cells.push({ r, c, rs: 1, cs: 1, el: newCell() });
  if (w) {
    const share = Math.round(w.reduce((a, b) => a + b, 0) / w.length);
    w.splice(c, 0, share);
    setMeta(g.table, { widths: w });
  }
}

/** Removes rows `r0`–`r1`. A merged cell that starts there keeps its
 *  text in the rows below it. */
export function deleteRows(g, r0, r1) {
  for (let row = r1; row >= r0; row--) {
    g.cells = g.cells.filter((x) => !(x.r === row && x.rs === 1));
    for (const x of g.cells) {
      if (x.r === row || (x.r < row && x.r + x.rs > row)) x.rs--;
      else if (x.r > row) x.r--;
    }
    g.rows--;
    if (row < g.header) g.header--;
  }
}

/** Removes columns `c0`–`c1`. */
export function deleteCols(g, c0, c1) {
  const w = widthsOf(g.table, g.cols);
  for (let col = c1; col >= c0; col--) {
    g.cells = g.cells.filter((x) => !(x.c === col && x.cs === 1));
    for (const x of g.cells) {
      if (x.c === col || (x.c < col && x.c + x.cs > col)) x.cs--;
      else if (x.c > col) x.c--;
    }
    g.cols--;
    if (w) w.splice(col, 1);
  }
  if (w) setMeta(g.table, { widths: w.length ? w : null });
}

/** The smallest rectangle of whole cells holding rows `r0`–`r1` and
 *  columns `c0`–`c1`. */
export function expand(g, r0, c0, r1, c1) {
  let box = { r0: Math.min(r0, r1), r1: Math.max(r0, r1), c0: Math.min(c0, c1), c1: Math.max(c0, c1) };
  for (let grown = true; grown; ) {
    grown = false;
    for (const x of g.cells) {
      const inside = x.r <= box.r1 && x.r + x.rs - 1 >= box.r0 && x.c <= box.c1 && x.c + x.cs - 1 >= box.c0;
      if (!inside) continue;
      const nb = {
        r0: Math.min(box.r0, x.r),
        r1: Math.max(box.r1, x.r + x.rs - 1),
        c0: Math.min(box.c0, x.c),
        c1: Math.max(box.c1, x.c + x.cs - 1),
      };
      if (nb.r0 !== box.r0 || nb.r1 !== box.r1 || nb.c0 !== box.c0 || nb.c1 !== box.c1) {
        box = nb;
        grown = true;
      }
    }
  }
  return box;
}

/** The cells inside a rectangle from `expand`. */
export const cellsIn = (g, box) => g.cells.filter((x) => x.r >= box.r0 && x.r <= box.r1 && x.c >= box.c0 && x.c <= box.c1);

const blank = (el) => !el.textContent.trim() && !el.querySelector("img,[data-locked],table");

/** Merges the cells of a rectangle into its first one; their text is kept,
 *  one after the other. */
export function merge(g, box) {
  const inside = cellsIn(g, box).sort((a, b) => a.r - b.r || a.c - b.c);
  if (inside.length < 2) return null;
  const [first, ...rest] = inside;
  for (const x of rest) {
    if (blank(x.el)) continue;
    if (blank(first.el)) first.el.textContent = "";
    else first.el.append(document.createElement("br"));
    first.el.append(...x.el.childNodes);
  }
  g.cells = g.cells.filter((x) => !rest.includes(x));
  first.rs = box.r1 - box.r0 + 1;
  first.cs = box.c1 - box.c0 + 1;
  return first;
}

/** Splits a merged cell back into single cells; its text stays in the
 *  first. */
export function split(g, cell) {
  for (let r = cell.r; r < cell.r + cell.rs; r++)
    for (let c = cell.c; c < cell.c + cell.cs; c++)
      if (r !== cell.r || c !== cell.c) {
        const el = newCell();
        if (cell.el.style.backgroundColor) el.style.backgroundColor = cell.el.style.backgroundColor;
        g.cells.push({ r, c, rs: 1, cs: 1, el });
      }
  cell.rs = 1;
  cell.cs = 1;
}

// -- column widths and borders, kept with the table (`data-meta`)

function meta(t) {
  try {
    return JSON.parse(t.dataset.meta || "{}") || {};
  } catch {
    return {};
  }
}

/** Changes the table's widths or border; null removes one. */
export function setMeta(t, change) {
  const m = { ...meta(t), ...change };
  for (const k of Object.keys(m)) if (m[k] === null || m[k] === undefined) delete m[k];
  if (Object.keys(m).length) t.dataset.meta = JSON.stringify(m);
  else delete t.dataset.meta;
  putWidths(t, widthsOf(t));
  t.classList.toggle("no-border", !!m.border && m.border.width === 0);
  t.classList.toggle("thick-border", !!m.border && m.border.width > 100);
}

/** The relative column widths, when the table has its own. */
export function widthsOf(t, cols) {
  const w = meta(t).widths;
  if (!Array.isArray(w) || !w.length || (cols && w.length !== cols)) return null;
  return [...w];
}

export const borderOf = (t) => meta(t).border || null;

/** Shows the widths in the editor (a `colgroup` in percent). */
export function putWidths(t, w) {
  t.querySelector(":scope > colgroup")?.remove();
  t.classList.toggle("sized", !!w);
  if (!w) return;
  const sum = w.reduce((a, b) => a + b, 0) || 1;
  const cg = document.createElement("colgroup");
  for (const x of w) {
    const col = document.createElement("col");
    col.style.width = `${((x / sum) * 100).toFixed(2)}%`;
    cg.append(col);
  }
  t.prepend(cg);
}
