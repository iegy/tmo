// Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
// SPDX-License-Identifier: Apache-2.0

// The visual editor of TMO Studio. It shows the Markdown as a page you type
// on, and turns what you typed back into Markdown, which stays the one
// source of truth (the real typesetter and the page preview read it).
//
// Only the everyday parts of Markdown are edited visually: headings,
// paragraphs with bold, italic, strike, code, links and pictures, lists,
// quotes, tables, code blocks and rules. Anything else (drawings, form
// fields, equations, footnotes, the table of contents, raw HTML) is kept
// byte for byte as a locked block that is edited in Markdown mode.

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
const TABLE_DELIM = /^\s*\|?\s*:?-{1,}:?\s*(\|\s*:?-{1,}:?\s*)*\|?\s*$/;

function startsBlock(line, next) {
  return (
    HEADING.test(line) || FENCE.test(line) || RULE.test(line) || ITEM.test(line) ||
    /^\s{0,3}>/.test(line) || /^\s*\$\$/.test(line) || /^\s*\[TOC\]\s*$/i.test(line) ||
    /^\[\^[^\]]+\]:/.test(line) || /^\s{0,3}</.test(line) ||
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
    if (/^\s{0,3}</.test(line)) {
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
    } else if (c === "\\" && i + 1 < s.length && /[\\`*_{}\[\]()#+\-.!|~<>$]/.test(s[i + 1])) {
      text += s[i + 1];
      i += 2;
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
    .replace(/([*`~])/g, "\\$1")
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
      else if (t === "SPAN" || t === "U" || t === "FONT" || t === "MARK" || t === "SUP" || t === "SUB" || t === "LABEL") {
        // Look-only tags: the text stays. Browsers add them when text is
        // pasted or styled.
        const style = (n.getAttribute("style") || "");
        if (/font-weight:\s*(bold|[6-9]00)/.test(style)) out += wrapMd("**", inner());
        else if (/font-style:\s*italic/.test(style)) out += wrapMd("*", inner());
        else out += inner();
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
  const t = n.tagName;
  if (n.classList && n.classList.contains("raw")) return n.getAttribute("data-raw") || "";
  if (/^H[1-6]$/.test(t)) {
    const text = inlineMd(n).replace(/\s*\n\s*/g, " ").trim();
    return text ? `${"#".repeat(+t[1])} ${text}` : "";
  }
  if (t === "P") {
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
    .map((l) => l.replace(/^(\s*)([#>]|[-+*](?=\s)|\d+[.)](?=\s)|\$\$|```|~~~|\[TOC\]|<)/i, "$1\\$2"))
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
