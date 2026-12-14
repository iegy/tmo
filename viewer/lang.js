// Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
// SPDX-License-Identifier: Apache-2.0
//
// Picks the page language before anything is drawn. A page written in one
// language (the home pages) says so with data-fixed-lang and makes it the
// visitor's choice; the apps follow ?lang=en or ?lang=ar, then that choice.
// English pages are hidden until their text is swapped (i18n.js), with a
// time limit so a failed script never leaves a blank page.
(function () {
  var d = document.documentElement;
  var fixed = d.getAttribute("data-fixed-lang");
  var l = null;
  try {
    var q = new URLSearchParams(location.search).get("lang");
    if (q === "en" || q === "ar") l = q;
    if (fixed) l = fixed;
    if (l) localStorage.setItem("tmo-lang", l);
    else l = localStorage.getItem("tmo-lang");
  } catch (e) {}
  if (l === "en" && !fixed) {
    d.lang = "en";
    d.dir = "ltr";
    d.classList.add("i18n-wait");
    setTimeout(function () {
      d.classList.remove("i18n-wait");
    }, 2000);
  }
})();
