// Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
// SPDX-License-Identifier: Apache-2.0
//
// Lets the installed app work offline. Every request goes to the network
// first, so a new version is used as soon as it is online, and the copy
// kept here answers only when the network does not. The viewer is kept at
// install; the create page and the importers are kept once they are used.
// Documents themselves never pass through here: they are opened from the
// device, inside the page.

const CACHE = "tmo-app-2";
const SHELL = [
  "./",
  "index.html",
  "view.html",
  "viewer.css",
  "viewer.js",
  "lang.js",
  "i18n.js",
  "content.js",
  "print.js",
  "handoff.js",
  "app.js",
  "pkg/tmo_wasm.js",
  "pkg/tmo_wasm_bg.wasm",
  "NotoNaskhArabic-Regular.ttf",
  "mark.svg",
  "logo.svg",
  "icon-192.png",
  "manifest.webmanifest",
];

self.addEventListener("install", (event) => {
  event.waitUntil(
    caches.open(CACHE)
      .then((cache) => cache.addAll(SHELL))
      .then(() => self.skipWaiting()),
  );
});

self.addEventListener("activate", (event) => {
  event.waitUntil(
    caches.keys()
      .then((keys) => Promise.all(keys.filter((k) => k !== CACHE).map((k) => caches.delete(k))))
      .then(() => self.clients.claim()),
  );
});

self.addEventListener("fetch", (event) => {
  const { request } = event;
  const url = new URL(request.url);
  if (request.method !== "GET" || url.origin !== self.location.origin || request.headers.has("range")) {
    return;
  }
  event.respondWith(networkFirst(request));
});

async function networkFirst(request) {
  const cache = await caches.open(CACHE);
  try {
    const response = await fetch(request);
    if (response.ok && response.type === "basic") {
      // Pages are kept without their query (view.html?file=… is view.html).
      const key = request.mode === "navigate" ? stripQuery(request.url) : request;
      cache.put(key, response.clone());
    }
    return response;
  } catch (error) {
    const kept = await cache.match(request, { ignoreSearch: request.mode === "navigate" });
    if (kept) return kept;
    throw error;
  }
}

function stripQuery(href) {
  const url = new URL(href);
  url.search = "";
  url.hash = "";
  return url.href;
}
