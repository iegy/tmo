// Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
// SPDX-License-Identifier: Apache-2.0

// Undo and redo for the visual editor. The browser's own undo only knows
// the typing it did itself, so changes made to the page directly (pictures,
// tables, indents) would be skipped or break it. This keeps copies of the
// page instead, with where the caret was.

const LIMIT = 150;
// Copies of a long document are big: past this many characters in all, the
// oldest go, so a phone does not run out of memory.
const BUDGET = 16e6;

/** Where the caret is, as a path of child indexes from `root`. */
function caretOf(root) {
  const sel = getSelection();
  if (!sel.rangeCount || !root.contains(sel.anchorNode)) return null;
  const path = (node) => {
    const p = [];
    while (node && node !== root) {
      p.unshift([...node.parentNode.childNodes].indexOf(node));
      node = node.parentNode;
    }
    return p;
  };
  return { path: path(sel.focusNode), offset: sel.focusOffset };
}

function putCaret(root, at) {
  if (!at) return;
  let node = root;
  for (const i of at.path) {
    if (!node.childNodes[i]) break;
    node = node.childNodes[i];
  }
  const max = node.nodeType === 3 ? node.length : node.childNodes.length;
  try {
    root.focus({ preventScroll: true });
    getSelection().collapse(node, Math.min(at.offset, max));
  } catch {
    // The caret stays where the browser puts it.
  }
}

/** Undo history of `root`. `record()` keeps the page as it is now (after a
 *  change, or before a change made directly to the page); `onRestore` runs
 *  after undo or redo has put an older page back. */
export function makeHistory(root, onRestore) {
  let stack = [];
  let at = -1;
  let timer = 0;
  const now = () => ({ html: root.innerHTML, caret: caretOf(root) });

  function record() {
    clearTimeout(timer);
    const snap = now();
    if (at >= 0 && stack[at].html === snap.html) {
      stack[at].caret = snap.caret;
      return;
    }
    stack = stack.slice(0, at + 1);
    stack.push(snap);
    let size = stack.reduce((sum, x) => sum + x.html.length, 0);
    while (stack.length > 1 && (stack.length > LIMIT || size > BUDGET)) size -= stack.shift().html.length;
    at = stack.length - 1;
  }

  function restore(snap) {
    // Parsed inertly, with no handlers or script links, before it goes back.
    const t = document.createElement("template");
    t.innerHTML = snap.html;
    for (const el of t.content.querySelectorAll("*")) {
      if (/^(SCRIPT|IFRAME|OBJECT|EMBED|STYLE)$/.test(el.tagName)) {
        el.remove();
        continue;
      }
      for (const a of [...el.attributes]) {
        if (/^on/i.test(a.name) || (/^(href|src|xlink:href)$/i.test(a.name) && /^\s*javascript:/i.test(a.value))) el.removeAttribute(a.name);
      }
    }
    root.replaceChildren(t.content);
    putCaret(root, snap.caret);
    onRestore();
  }

  return {
    record,
    /** Keeps the page a moment after typing stops. */
    soon() {
      clearTimeout(timer);
      timer = setTimeout(record, 600);
    },
    /** Forgets everything: a new document starts here. */
    reset() {
      clearTimeout(timer);
      stack = [];
      at = -1;
      record();
    },
    undo() {
      record();
      if (at <= 0) return false;
      at--;
      restore(stack[at]);
      return true;
    },
    redo() {
      clearTimeout(timer);
      if (at >= stack.length - 1) return false;
      at++;
      restore(stack[at]);
      return true;
    },
    canUndo: () => at > 0 || (at === 0 && stack[0].html !== root.innerHTML),
    canRedo: () => at < stack.length - 1,
  };
}
