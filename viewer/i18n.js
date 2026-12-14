// Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
// SPDX-License-Identifier: Apache-2.0
//
// The interface in Arabic or English. Each piece of text keeps its English
// beside the Arabic: L("كتابة", "Write") in scripts, and data-en (the
// element's content) or data-en-title, data-en-aria-label, ... (one
// attribute) in pages. lang.js has already set <html lang> by now.

export const EN = document.documentElement.lang === "en";

/** The Arabic or the English, whichever the page is in. */
export const L = (ar, en) => (EN ? en : ar);

/** Formats numbers: Arabic-Indic digits in Arabic, Western in English. */
export const LOCALE = EN ? "en-US" : "ar-EG";

const ATTRS = ["title", "aria-label", "placeholder", "alt", "content", "label"];

/** Swaps the page's own text to English; shows the page. */
export function translatePage(root = document) {
  if (EN) {
    // data-en comes from the page's own source, never from a document;
    // markup in it is only for a <bdi> or <code> inside a sentence.
    for (const el of root.querySelectorAll("[data-en]")) {
      if (el.dataset.en.includes("<")) el.innerHTML = el.dataset.en;
      else el.textContent = el.dataset.en;
    }
    for (const attr of ATTRS) {
      for (const el of root.querySelectorAll(`[data-en-${attr}]`)) el.setAttribute(attr, el.getAttribute(`data-en-${attr}`));
    }
  }
  document.documentElement.classList.remove("i18n-wait");
}

/** This page's address in the other language. */
export function otherLanguage() {
  const url = new URL(location.href);
  url.searchParams.set("lang", EN ? "ar" : "en");
  return url.pathname.split("/").pop() + url.search + url.hash;
}

/** A link to the other language, for a page's header or footer. */
export function languageLink() {
  const a = document.createElement("a");
  a.href = otherLanguage();
  a.className = "lang-switch";
  a.lang = EN ? "ar" : "en";
  a.textContent = EN ? "العربية" : "English";
  return a;
}
