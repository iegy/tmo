// Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
// SPDX-License-Identifier: Apache-2.0
//
// Makes the site an installable app that works offline (see sw.js). The
// TMO Studio app (desktop/) has its files on the device and needs none of it.

if ("serviceWorker" in navigator && location.protocol !== "file:" && !window.__TAURI__) {
  window.addEventListener("load", () => {
    navigator.serviceWorker.register("sw.js").catch(() => {
      // Without it the site works as before, online only.
    });
  });
}
