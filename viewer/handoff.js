// Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
// SPDX-License-Identifier: Apache-2.0
//
// Hands a file from the viewer to the create page ("Edit"). The bytes wait
// in this browser's IndexedDB for the next page to take them; nothing leaves
// the device.

const DB = "tmo-handoff";
const STORE = "files";
const KEY = "edit";
// A file left behind (the page never opened) is ignored after this long.
const FRESH_MS = 10 * 60 * 1000;

function open() {
  return new Promise((resolve, reject) => {
    const req = indexedDB.open(DB, 1);
    req.onupgradeneeded = () => req.result.createObjectStore(STORE);
    req.onsuccess = () => resolve(req.result);
    req.onerror = () => reject(req.error);
  });
}

function done(tx) {
  return new Promise((resolve, reject) => {
    tx.oncomplete = resolve;
    tx.onerror = () => reject(tx.error);
    tx.onabort = () => reject(tx.error);
  });
}

/** Keeps the file for the create page. */
export async function handOff(name, bytes) {
  const db = await open();
  const tx = db.transaction(STORE, "readwrite");
  tx.objectStore(STORE).put({ name, bytes, at: Date.now() }, KEY);
  await done(tx);
  db.close();
}

/** Takes the file the viewer left, once: a File, or null. */
export async function takeHandOff() {
  const db = await open();
  const tx = db.transaction(STORE, "readwrite");
  const store = tx.objectStore(STORE);
  const req = store.get(KEY);
  store.delete(KEY);
  await done(tx);
  db.close();
  const item = req.result;
  if (!item || Date.now() - item.at > FRESH_MS) return null;
  return new File([item.bytes], item.name, { type: "application/octet-stream" });
}
