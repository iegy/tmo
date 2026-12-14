// Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
// SPDX-License-Identifier: Apache-2.0

// The visual editor of TMO Studio. It shows the Markdown as a page you type
// on, and turns what you typed back into Markdown, which stays the one
// source of truth (the real typesetter and the page preview read it).
//
// Alignment, colour, size, underline and highlight are kept in the Markdown
// as the small HTML the typesetter reads (<div style="text-align:center">,
// <span style="color:#C62828">, <u>); the editor's buttons write it, so
// nobody has to.
//
// Only the everyday parts of Markdown are edited visually: headings,
// paragraphs with bold, italic, strike, code, links and pictures, lists,
// quotes, tables, code blocks and rules. Anything else (drawings, form
// fields, equations, footnotes, the table of contents, raw HTML) is kept
// byte for byte as a locked block that is edited in Markdown mode.


// ---------------------------------------------------------------- look (CSS)

const HEX = /^#([0-9a-f]{3}|[0-9a-f]{6})$/i;

/** `#RRGGBB` for a colour the browser or the file gave, or "". */
export function cssColor(v) {
  v = String(v || "").trim().toLowerCase();
  if (HEX.test(v)) return v.length === 4 ? "#" + [...v.slice(1)].map((c) => c + c).join("").toUpperCase() : v.toUpperCase();
  const m = /^rgba?\(\s*(\d+(?:\.\d+)?)[,\s]+(\d+(?:\.\d+)?)[,\s]+(\d+(?:\.\d+)?)(?:[,\s/]+([\d.]+%?))?\s*\)$/.exec(v);
  if (!m || (m[4] !== undefined && parseFloat(m[4]) === 0)) return "";
  return "#" + [m[1], m[2], m[3]].map((n) => Math.min(255, Math.round(+n)).toString(16).padStart(2, "0")).join("").toUpperCase();
}

/** A size in points as a number, from "14pt" or "18.5px"; 0 when none. */
export function ptOf(v) {
  const m = /^(\d+(?:\.\d+)?)(pt|px)$/.exec(String(v || "").trim());
  if (!m) return 0;
  const n = m[2] === "px" ? +m[1] * 0.75 : +m[1];
  return n >= 4 && n <= 200 ? Math.round(n * 100) / 100 : 0;
}

const num = (n) => String(Math.round(n * 100) / 100);

const ALIGNS = new Set(["start", "end", "center", "justify", "left", "right"]);

/** The settings a `style` attribute may carry, checked: nothing else gets in. */
function cssSettings(style) {
  const out = {};
  for (const d of String(style || "").split(";")) {
    const at = d.indexOf(":");
    if (at < 0) continue;
    const k = d.slice(0, at).trim().toLowerCase();
    const v = d.slice(at + 1).trim().toLowerCase();
    if (k === "text-align" && ALIGNS.has(v)) out.align = v;
    else if (k === "color" && cssColor(v)) out.color = cssColor(v);
    else if ((k === "background" || k === "background-color") && cssColor(v)) out.background = cssColor(v);
    else if (k === "font-size" && ptOf(v)) out.size = ptOf(v);
    else if (k === "line-height" && /^\d+(\.\d+)?%?$/.test(v)) out.line = v.endsWith("%") ? parseFloat(v) / 100 : parseFloat(v);
    else if (k === "direction" && /^(rtl|ltr)$/.test(v)) out.dir = v;
  }
  return out;
}

function putSettings(node, o) {
  if (o.align && o.align !== "start") node.style.textAlign = o.align;
  if (o.color) node.style.color = o.color;
  if (o.background) node.style.backgroundColor = o.background;
  if (o.size) node.style.fontSize = num(o.size) + "pt";
  if (o.line) node.style.lineHeight = num(o.line);
  if (o.dir) node.style.direction = o.dir;
}

/** The `style` value for a block element, or "". */
function blockCss(n) {
  const s = n.style;
  const parts = [];
  const align = s.textAlign;
  if (ALIGNS.has(align) && align !== "start") parts.push("text-align:" + align);
  if (/^(rtl|ltr)$/.test(s.direction)) parts.push("direction:" + s.direction);
  if (cssColor(s.color)) parts.push("color:" + cssColor(s.color));
  if (cssColor(s.backgroundColor)) parts.push("background-color:" + cssColor(s.backgroundColor));
  if (ptOf(s.fontSize)) parts.push("font-size:" + num(ptOf(s.fontSize)) + "pt");
  const lh = parseFloat(s.lineHeight);
  if (lh > 0 && /^\d+(\.\d+)?$/.test(s.lineHeight)) parts.push("line-height:" + num(lh));
  return parts.join(";");
}

/** What a run of text carries, from its element. */
function lookOf(n) {
  const s = n.style;
  const t = n.tagName;
  const size = ptOf(s.fontSize) || (t === "FONT" ? { 1: 8, 2: 10, 3: 12, 4: 14, 5: 18, 6: 24, 7: 36 }[n.getAttribute("size")] || 0 : 0);
  return {
    color: cssColor(s.color) || (t === "FONT" ? cssColor(n.getAttribute("color")) : ""),
    background: cssColor(s.backgroundColor) || (t === "MARK" ? "#FFF59D" : ""),
    size,
    underline: t === "U" || t === "INS" || /underline/.test(s.textDecorationLine + s.textDecoration),
  };
}

function lookWrap(inner, look) {
  if (!inner.trim()) return inner;
  const css = [];
  if (look.color) css.push("color:" + look.color);
  if (look.background) css.push("background-color:" + look.background);
  if (look.size) css.push("font-size:" + num(look.size) + "pt");
  let out = inner;
  if (look.underline) out = `<u>${out}</u>`;
  if (css.length) out = `<span style="${css.join(";")}">${out}</span>`;
  return out;
}

/** The index in `s` of the end tag that closes the `name` tag opened before
 *  `from`, and the length of that end tag; or null. */
function closing(s, name, from) {
  const re = new RegExp(`<(/?)${name}(\\s[^<>]*)?>`, "gi");
  re.lastIndex = from;
  let depth = 1;
  let m;
  while ((m = re.exec(s))) {
    depth += m[1] ? -1 : 1;
    if (!depth) return [m.index, m[0].length];
  }
  return null;
}

// ---------------------------------------------------------------- Markdown → DOM

const el = (tag, attrs, ...kids) => {
  const e = document.createElement(tag);
  for (const [k, v] of Object.entries(attrs || {})) e.setAttribute(k, v);
  e.append(...kids);
  return e;
};

const RAW_LABELS = [
  [/^```\s*svg/i, "رسم SVG"],
  [/^```\s*form/i, "حقل استمارة"],
  [/^\$\$/, "معادلة"],
  [/^\[TOC\]/i, "فهرس المحتويات"],
  [/^\[\^[^\]]+\]:/, "حاشية"],
  [/^</, "كود HTML"],
];

function raw(text) {
  const label = (RAW_LABELS.find(([re]) => re.test(text)) || [0, "جزء خاص"])[1];
  const box = el("div", { class: "raw", contenteditable: "false", "data-raw": text, title: "ده جزء مش بيتعدّل بصريًا. اضغط مرتين لفتحه في وضع Markdown" });
  box.append(el("span", { class: "raw-label" }, label), el("code", { dir: "auto" }, text.split("\n")[0].slice(0, 80)));
  return box;
}

const FENCE = /^(\s*)(`{3,}|~{3,})\s*([^`\s]*)[^`]*$/;
const HEADING = /^(#{1,6})\s+(.*?)\s*#*\s*$/;
const RULE = /^\s{0,3}([-*_])(\s*\1){2,}\s*$/;
const ITEM = /^(\s*)([-*+]|\d{1,9}[.)])\s+(.*)$/;
// A line that starts raw HTML the editor keeps as it is. Tags for colour,
// size, underline and the like are part of a paragraph, not blocks.
const RAW_HTML = /^\s{0,3}<(?!(?:span|u|ins|mark|sup|sub|br)[\s>/])/i;
const TABLE_DELIM = /^\s*\|?\s*:?-{1,}:?\s*(\|\s*:?-{1,}:?\s*)*\|?\s*$/;

function startsBlock(line, next) {
  return (
    HEADING.test(line) || FENCE.test(line) || RULE.test(line) || ITEM.test(line) ||
    /^\s{0,3}>/.test(line) || /^\s*\$\$/.test(line) || /^\s*\[TOC\]\s*$/i.test(line) ||
    /^\[\^[^\]]+\]:/.test(line) || RAW_HTML.test(line) ||
    (line.includes("|") && next !== undefined && TABLE_DELIM.test(next) && next.includes("-"))
  );
}

function splitRow(line) {
  let s = line.trim();
  if (s.startsWith("|")) s = s.slice(1);
  if (s.endsWith("|") && !s.endsWith("\\|")) s = s.slice(0, -1);
  const cells = [];
  let cur = "";
  for (let i = 0; i < s.length; i++) {
    if (s[i] === "\\" && s[i + 1] === "|") {
      cur += "|";
      i++;
    } else if (s[i] === "|") {
      cells.push(cur.trim());
      cur = "";
    } else cur += s[i];
  }
  cells.push(cur.trim());
  return cells;
}

/** Parses `md` into block elements appended to `parent`. `images(name)` gives
 *  a URL to show for a picture name, or null. */
export function markdownToDom(md, parent, images = () => null) {
  parent.textContent = "";
  blocks(md.replace(/\r\n?/g, "\n").split("\n"), parent, images);
  if (!parent.firstChild) parent.append(el("p", {}, el("br")));
}

function blocks(lines, parent, images) {
  let i = 0;
  while (i < lines.length) {
    const line = lines[i];
    if (!line.trim()) {
      i++;
      continue;
    }
    // Fenced code (and the fences that are locked: svg, form).
    const f = FENCE.exec(line);
    if (f) {
      const fence = f[2];
      let j = i + 1;
      while (j < lines.length && !(lines[j].trim().startsWith(fence[0].repeat(fence.length)) && /^[`~]+\s*$/.test(lines[j].trim()))) j++;
      const closed = j < lines.length;
      const text = lines.slice(i, closed ? j + 1 : j).join("\n");
      if (/^(svg|form)$/i.test(f[3]) || !closed) parent.append(raw(text));
      else {
        const code = el("code", {}, lines.slice(i + 1, j).join("\n"));
        const pre = el("pre", f[3] ? { "data-lang": f[3] } : {}, code);
        parent.append(pre);
      }
      i = closed ? j + 1 : j;
      continue;
    }
    if (/^\s*\$\$/.test(line)) {
      let j = i;
      const one = /^\s*\$\$.+\$\$\s*$/.test(line);
      if (!one) {
        j = i + 1;
        while (j < lines.length && !/\$\$\s*$/.test(lines[j])) j++;
      }
      parent.append(raw(lines.slice(i, Math.min(j + 1, lines.length)).join("\n")));
      i = j + 1;
      continue;
    }
    if (/^\s*\[TOC\]\s*$/i.test(line)) {
      parent.append(raw(line.trim()));
      i++;
      continue;
    }
    if (/^\[\^[^\]]+\]:/.test(line)) {
      let j = i + 1;
      while (j < lines.length && (/^( {2,}|\t)\S/.test(lines[j]) || (!lines[j].trim() && /^( {2,}|\t)/.test(lines[j + 1] || "")))) j++;
      parent.append(raw(lines.slice(i, j).join("\n")));
      i = j;
      continue;
    }
    // <div style="text-align:center"> … </div>: the blocks inside are set that way.
    const dv = /^\s{0,3}<div(\s[^<>]*)?>\s*$/i.exec(line);
    if (dv) {
      let depth = 1;
      let j = i + 1;
      while (j < lines.length && depth) {
        if (/^\s{0,3}<div(\s[^<>]*)?>\s*$/i.test(lines[j])) depth++;
        else if (/^\s{0,3}<\/div>\s*$/i.test(lines[j])) depth--;
        j++;
      }
      const attrs = dv[1] || "";
      const known = !/\s(?!style=|align=|dir=)[\w-]+\s*=/i.test(" " + attrs.trim().replace(/"[^"]*"|'[^']*'/g, '""'));
      if (!depth && known) {
        const o = cssSettings((/style\s*=\s*"([^"]*)"|style\s*=\s*'([^']*)'/i.exec(attrs) || []).slice(1).join(""));
        const a = /\salign\s*=\s*["']?(\w+)/i.exec(attrs);
        if (a && ALIGNS.has(a[1].toLowerCase())) o.align = a[1].toLowerCase();
        const d = /\sdir\s*=\s*["']?(\w+)/i.exec(attrs);
        if (d && /^(rtl|ltr)$/i.test(d[1])) o.dir = d[1].toLowerCase();
        const holder = el("div");
        blocks(lines.slice(i + 1, j - 1), holder, images);
        for (const c of [...holder.children]) {
          if (/^(P|H[1-6]|UL|OL|BLOCKQUOTE|TABLE)$/.test(c.tagName)) putSettings(c, o);
          parent.append(c);
        }
        i = j;
        continue;
      }
    }
    if (RAW_HTML.test(line)) {
      let j = i;
      while (j < lines.length && lines[j].trim()) j++;
      parent.append(raw(lines.slice(i, j).join("\n")));
      i = j;
      continue;
    }
    const h = HEADING.exec(line);
    if (h) {
      const node = el("h" + h[1].length);
      inline(h[2], node, images);
      parent.append(node);
      i++;
      continue;
    }
    if (RULE.test(line)) {
      parent.append(el("hr"));
      i++;
      continue;
    }
    if (/^\s{0,3}>/.test(line)) {
      let j = i;
      const inner = [];
      while (j < lines.length && /^\s{0,3}>/.test(lines[j])) {
        inner.push(lines[j].replace(/^\s{0,3}> ?/, ""));
        j++;
      }
      const q = el("blockquote");
      blocks(inner, q, images);
      parent.append(q);
      i = j;
      continue;
    }
    if (line.includes("|") && TABLE_DELIM.test(lines[i + 1] || "") && (lines[i + 1] || "").includes("-")) {
      const head = splitRow(line);
      let j = i + 2;
      const rows = [];
      while (j < lines.length && lines[j].trim() && lines[j].includes("|")) rows.push(splitRow(lines[j++]));
      const table = el("table");
      const tr = el("tr");
      for (const c of head) {
        const th = el("th");
        inline(c, th, images);
        tr.append(th);
      }
      table.append(el("thead", {}, tr));
      const body = el("tbody");
      for (const r of rows) {
        const row = el("tr");
        for (let k = 0; k < head.length; k++) {
          const td = el("td");
          inline(r[k] || "", td, images);
          row.append(td);
        }
        body.append(row);
      }
      table.append(body);
      parent.append(table);
      i = j;
      continue;
    }
    if (ITEM.test(line)) {
      const end = listEnd(lines, i);
      const part = lines.slice(i, end);
      // Items with several paragraphs are not edited here.
      const body = part.join("\n").replace(/\n+$/, "");
      if (/\n\s*\n[ \t]+(?![-*+]\s|\d+[.)]\s)\S/.test(body)) parent.append(raw(body));
      else parent.append(list(part.filter((l) => l.trim()), images));
      i = end;
      continue;
    }
    // A paragraph: lines up to a blank line or the start of another block.
    let j = i + 1;
    while (j < lines.length && lines[j].trim() && !startsBlock(lines[j], lines[j + 1])) j++;
    const p = el("p");
    inline(lines.slice(i, j).map((l, k, a) => (k < a.length - 1 && / {2}$|\\$/.test(l) ? l.replace(/ {2}$|\\$/, "") + "\u0001" : l.trim())).join(" ").replace(/ ?\u0001 ?/g, "\u0001"), p, images);
    parent.append(p);
    i = j;
  }
}

function listEnd(lines, i) {
  const first = ITEM.exec(lines[i]);
  const base = first[1].length;
  const ordered = /\d/.test(first[2]);
  // Another kind of list at the same level starts a new list.
  const other = (l) => {
    const m = ITEM.exec(l);
    return m && m[1].length <= base && /\d/.test(m[2]) !== ordered;
  };
  let j = i + 1;
  while (j < lines.length) {
    const l = lines[j];
    if (other(l) || (!l.trim() && other(lines[j + 1] || ""))) break;
    if (!l.trim()) {
      // A blank line ends the list unless an indented line follows.
      const next = lines[j + 1];
      if (next !== undefined && (ITEM.test(next) ? ITEM.exec(next)[1].length >= base : /^\s{2,}\S/.test(next))) {
        j++;
        continue;
      }
      break;
    }
    if (ITEM.test(l) ? ITEM.exec(l)[1].length < base : !/^\s+\S/.test(l)) {
      if (!ITEM.test(l) && !startsBlock(l, lines[j + 1])) {
        j++;
        continue;
      }
      break;
    }
    j++;
  }
  return j;
}

function list(lines, images) {
  const first = ITEM.exec(lines[0]);
  const ordered = /\d/.test(first[2]);
  const base = first[1].length;
  const node = el(ordered ? "ol" : "ul");
  let cur = null;
  let sub = [];
  const flush = () => {
    if (cur && sub.length) {
      const inner = list(sub.filter((l) => l.trim()), images);
      cur.append(inner);
    }
    sub = [];
  };
  for (const l of lines) {
    const m = ITEM.exec(l);
    if (m && m[1].length <= base) {
      flush();
      cur = el("li");
      inline(m[3], cur, images);
      node.append(cur);
    } else if (cur) {
      if (m || !sub.length) {
        if (m) sub.push(l);
        else if (l.trim()) {
          cur.append(" ");
          inline(l.trim(), cur, images);
        }
      } else sub.push(l);
    }
  }
  flush();
  return node;
}

// Inline: `code`, ![alt](src), [text](url), **bold**, *italic*, ~~strike~~,
// backslash escapes. Anything else is plain text.
function inline(s, parent, images) {
  let text = "";
  const put = () => {
    if (text) parent.append(document.createTextNode(text));
    text = "";
  };
  for (let i = 0; i < s.length; ) {
    const c = s[i];
    const rest = s.slice(i);
    let m;
    if (c === "\u0001") {
      put();
      parent.append(el("br"));
      i++;
    } else if (c === "\\" && i + 1 < s.length && /[\\`*_{}\[\]()#+\-.!|~<>$&]/.test(s[i + 1])) {
      text += s[i + 1];
      i += 2;
    } else if ((m = /^<br\s*\/?>/i.exec(rest))) {
      put();
      parent.append(el("br"));
      i += m[0].length;
    } else if ((m = /^<(span|u|ins|mark|sup|sub)(\s[^<>]*)?>/i.exec(rest)) && closing(rest, m[1].toLowerCase(), m[0].length)) {
      put();
      const name = m[1].toLowerCase();
      const [at, len] = closing(rest, name, m[0].length);
      const node = el(name === "ins" ? "u" : name);
      if (name === "span") {
        putSettings(node, cssSettings((/style\s*=\s*"([^"]*)"|style\s*=\s*'([^']*)'/i.exec(m[2] || "") || []).slice(1).join("")));
      }
      inline(rest.slice(m[0].length, at), node, images);
      parent.append(node);
      i += at + len;
    } else if ((m = /^(`+)([^`]|[^`][\s\S]*?[^`])\1(?!`)/.exec(rest))) {
      put();
      parent.append(el("code", {}, m[2].replace(/^ (.*) $/, "$1")));
      i += m[0].length;
    } else if ((m = /^!\[((?:[^\]\\]|\\.)*)\]\((<[^>]*>|[^)\s]*)(?:\s+"[^"]*")?\)/.exec(rest))) {
      put();
      const name = m[2].replace(/^<|>$/g, "");
      const url = images(name);
      const alt = m[1].replace(/\\(.)/g, "$1");
      const img = el("img", { alt, "data-src": name });
      if (url) img.setAttribute("src", url);
      else img.setAttribute("src", "data:image/svg+xml;utf8," + encodeURIComponent('<svg xmlns="http://www.w3.org/2000/svg" width="120" height="60"><rect width="120" height="60" fill="#e8edf2"/></svg>'));
      parent.append(img);
      i += m[0].length;
    } else if ((m = /^\[((?:[^\]\\]|\\.)*)\]\(([^)\s]*)(?:\s+"[^"]*")?\)/.exec(rest))) {
      put();
      const a = el("a", { href: m[2] });
      inline(m[1], a, images);
      parent.append(a);
      i += m[0].length;
    } else if ((m = /^(\*\*|__)(?=\S)([\s\S]*?\S)\1/.exec(rest))) {
      put();
      const b = el("strong");
      inline(m[2], b, images);
      parent.append(b);
      i += m[0].length;
    } else if ((m = /^~~(?=\S)([\s\S]*?\S)~~/.exec(rest))) {
      put();
      const d = el("del");
      inline(m[1], d, images);
      parent.append(d);
      i += m[0].length;
    } else if ((m = /^(\*|_)(?=\S)((?:[^*_\\]|\\.)*?\S)\1(?![\p{L}\p{N}])/u.exec(rest)) && (c === "*" || i === 0 || !/[\p{L}\p{N}]/u.test(s[i - 1]))) {
      put();
      const em = el("em");
      inline(m[2], em, images);
      parent.append(em);
      i += m[0].length;
    } else {
      text += c;
      i++;
    }
  }
  put();
}

// ---------------------------------------------------------------- DOM → Markdown

const BLOCK_TAGS = new Set(["P", "DIV", "H1", "H2", "H3", "H4", "H5", "H6", "UL", "OL", "BLOCKQUOTE", "PRE", "TABLE", "HR", "LI", "SECTION", "ARTICLE", "FIGURE"]);

function esc(t) {
  // Only what would change the meaning: backslash, emphasis, code, and the
  // marks that start a block at the start of a line.
  return t
    .replace(/\\/g, "\\\\")
    .replace(/([*`~<])/g, "\\$1")
    .replace(/&(?=[\p{L}\p{N}#])/gu, "\\&")
    .replace(/(^|[^\p{L}\p{N}])_|_(?=[^\p{L}\p{N}]|$)/gu, (m) => m.replace("_", "\\_"))
    .replace(/\|/g, "\\|");
}

function inlineMd(node) {
  let out = "";
  for (const n of node.childNodes) {
    if (n.nodeType === 3) out += esc(n.nodeValue.replace(/ /g, " "));
    else if (n.nodeType === 1) {
      const t = n.tagName;
      const inner = () => inlineMd(n);
      if (t === "BR") out += "  \n";
      else if (t === "STRONG" || t === "B") out += wrapMd("**", inner());
      else if (t === "EM" || t === "I") out += wrapMd("*", inner());
      else if (t === "DEL" || t === "S" || t === "STRIKE") out += wrapMd("~~", inner());
      else if (t === "CODE") out += codeSpan(n.textContent);
      else if (t === "A") {
        const href = n.getAttribute("href") || "";
        out += href ? `[${inner()}](${href.replace(/ /g, "%20").replace(/\)/g, "%29")})` : inner();
      } else if (t === "IMG") {
        const name = n.getAttribute("data-src") || n.getAttribute("src") || "";
        const alt = (n.getAttribute("alt") || "").replace(/[\[\]\\]/g, "\\$&");
        out += `![${alt}](${/[\s()]/.test(name) ? `<${name}>` : name})`;
      } else if (n.classList && n.classList.contains("raw")) out += "";
      else if (t === "SPAN" || t === "U" || t === "INS" || t === "FONT" || t === "MARK" || t === "SUP" || t === "SUB" || t === "LABEL") {
        // Colour, highlight, size and underline are written as the small
        // HTML the typesetter reads; weight and slant as Markdown.
        const style = (n.getAttribute("style") || "");
        let text = inner();
        if (t === "SUP" || t === "SUB") text = `<${t.toLowerCase()}>${text}</${t.toLowerCase()}>`;
        const look = lookOf(n);
        if (look.color || look.background || look.size || look.underline) text = lookWrap(text, look);
        if (/line-through/.test(style)) text = wrapMd("~~", text);
        if (/font-weight:\s*(bold|[6-9]00)/.test(style)) text = wrapMd("**", text);
        if (/font-style:\s*italic/.test(style)) text = wrapMd("*", text);
        out += text;
      } else if (!BLOCK_TAGS.has(t)) out += inner();
    }
  }
  return out;
}

function wrapMd(mark, inner) {
  // The marks must hug the text: move edge spaces outside.
  const m = /^(\s*)([\s\S]*?)(\s*)$/.exec(inner);
  if (!m[2]) return inner;
  return `${m[1]}${mark}${m[2]}${mark}${m[3]}`;
}

function codeSpan(text) {
  let fence = "`";
  while (text.includes(fence)) fence += "`";
  const pad = /^`|`$/.test(text) ? " " : "";
  return `${fence}${pad}${text}${pad}${fence}`;
}

/** The Markdown of the editor's contents. */
export function domToMarkdown(root) {
  return blockList(root).join("\n\n").replace(/\n{3,}/g, "\n\n").trim() + "\n";
}

function blockList(parent) {
  const out = [];
  let run = null; // inline content between blocks, kept as one paragraph
  const flush = () => {
    if (run) {
      const t = run.trim();
      if (t) out.push(t);
      run = null;
    }
  };
  for (const n of parent.childNodes) {
    if (n.nodeType === 3 || (n.nodeType === 1 && !BLOCK_TAGS.has(n.tagName) && !(n.classList && n.classList.contains("raw")))) {
      if (n.nodeType === 3) run = (run || "") + esc(n.nodeValue.replace(/ /g, " "));
      else {
        const holder = document.createElement("div");
        holder.append(n.cloneNode(true));
        run = (run || "") + inlineMd(holder);
      }
      continue;
    }
    if (n.nodeType !== 1) continue;
    flush();
    const md = blockMd(n);
    if (md) out.push(md);
  }
  flush();
  return out;
}

function blockMd(n) {
  const md = plainBlockMd(n);
  // Alignment, colour, size and line spacing go in a <div> around the block.
  if (md && /^(P|DIV|H[1-6]|UL|OL|BLOCKQUOTE|TABLE)$/.test(n.tagName) && n.style) {
    const css = blockCss(n);
    if (css) return `<div style="${css}">\n\n${md}\n\n</div>`;
  }
  return md;
}

function plainBlockMd(n) {
  const t = n.tagName;
  if (n.classList && n.classList.contains("raw")) return n.getAttribute("data-raw") || "";
  if (/^H[1-6]$/.test(t)) {
    const text = inlineMd(n).replace(/\s*\n\s*/g, " ").trim();
    return text ? `${"#".repeat(+t[1])} ${text}` : "";
  }
  if (t === "P") {
    // A list or table the browser put inside a paragraph.
    if ([...n.children].some((c) => /^(UL|OL|TABLE|BLOCKQUOTE|PRE|H[1-6])$/.test(c.tagName))) return blockList(n).join("\n\n");
    const text = inlineMd(n).replace(/^\s+|\s+$/g, "");
    return protect(text);
  }
  if (t === "DIV" || t === "SECTION" || t === "ARTICLE" || t === "FIGURE") {
    // A line break the browser made, or a wrapper: paragraphs inside, or text.
    if ([...n.children].some((c) => BLOCK_TAGS.has(c.tagName) || (c.classList && c.classList.contains("raw")))) {
      return blockList(n).join("\n\n");
    }
    return protect(inlineMd(n).trim());
  }
  if (t === "UL" || t === "OL") return listMd(n, 0);
  if (t === "BLOCKQUOTE") {
    return blockList(n)
      .join("\n\n")
      .split("\n")
      .map((l) => (l ? `> ${l}` : ">"))
      .join("\n");
  }
  if (t === "PRE") {
    const text = n.textContent.replace(/\n$/, "");
    let fence = "```";
    while (text.includes(fence)) fence += "`";
    return `${fence}${n.getAttribute("data-lang") || ""}\n${text}\n${fence}`;
  }
  if (t === "HR") return "---";
  if (t === "TABLE") return tableMd(n);
  return "";
}

/** A paragraph whose text looks like the start of another block gets its
 *  first mark escaped so it stays a paragraph. */
function protect(text) {
  return text
    .split("\n")
    .map((l) => l.replace(/^(\s*)([#>]|[-+*](?=\s)|\d+[.)](?=\s)|\$\$|```|~~~|\[TOC\])/i, "$1\\$2"))
    .join("\n");
}

function listMd(list, depth) {
  const ordered = list.tagName === "OL";
  const lines = [];
  let k = 1;
  const pad = "   ".repeat(depth);
  for (const li of list.children) {
    if (li.tagName !== "LI") continue;
    let own = "";
    const nested = [];
    for (const c of li.childNodes) {
      if (c.nodeType === 1 && (c.tagName === "UL" || c.tagName === "OL")) nested.push(listMd(c, depth + 1));
      else if (c.nodeType === 1 && (c.tagName === "P" || c.tagName === "DIV")) own += (own ? " " : "") + inlineMd(c).trim();
      else if (c.nodeType === 3) own += esc(c.nodeValue.replace(/ /g, " "));
      else if (c.nodeType === 1) {
        const h = document.createElement("div");
        h.append(c.cloneNode(true));
        own += inlineMd(h);
      }
    }
    const mark = ordered ? `${k++}. ` : "- ";
    lines.push(`${pad}${mark}${own.replace(/\s*\n\s*/g, " ").trim()}`);
    lines.push(...nested);
  }
  return lines.join("\n");
}

function tableMd(table) {
  const rows = [...table.querySelectorAll("tr")].map((tr) =>
    [...tr.children].map((c) => inlineMd(c).replace(/\s*\n\s*/g, " ").trim()),
  );
  if (!rows.length) return "";
  const width = Math.max(...rows.map((r) => r.length));
  const line = (r) => `| ${Array.from({ length: width }, (_, i) => r[i] || "").join(" | ")} |`;
  return [line(rows[0]), `|${"---|".repeat(width)}`, ...rows.slice(1).map(line)].join("\n");
}
