// Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
// SPDX-License-Identifier: Apache-2.0
//
// The create page's documents: every document written here is kept in this
// browser (IndexedDB), with its pictures and attached files, so another one
// can be opened or started without losing it. Nothing leaves the device.
// A document locked with a password is never kept.

const NAME = "tmo-library";
// `list`: id → { id, title, updated }, to show the list without reading
// every document. `docs`: id → the document's text and settings. `media`:
// id → its pictures and attached files, written only when they change.
// `files`: id → the file on the device a document is saved in (a browser's
// file handle), so a save goes into the same file.
const STORES = ["list", "docs", "media", "files"];

function open() {
  return new Promise((resolve, reject) => {
    const req = indexedDB.open(NAME, 1);
    req.onupgradeneeded = () => {
      for (const s of STORES) if (!req.result.objectStoreNames.contains(s)) req.result.createObjectStore(s);
    };
    req.onsuccess = () => resolve(req.result);
    req.onerror = () => reject(req.error);
  });
}

/** Runs `fn(stores)` in one transaction and resolves with what it returns
 *  (requests resolve to their results). */
async function run(mode, fn) {
  const db = await open();
  try {
    const tx = db.transaction(STORES, mode);
    const stores = Object.fromEntries(STORES.map((s) => [s, tx.objectStore(s)]));
    const out = fn(stores);
    await new Promise((resolve, reject) => {
      tx.oncomplete = resolve;
      tx.onerror = () => reject(tx.error);
      tx.onabort = () => reject(tx.error);
    });
    return out instanceof IDBRequest ? out.result : out;
  } finally {
    db.close();
  }
}

/** The documents kept, newest first: [{ id, title, updated }]. */
export async function listDocs() {
  const all = await run("readonly", (s) => s.list.getAll());
  return all.sort((a, b) => b.updated - a.updated);
}

/** Keeps a document: `doc` is { id, title, updated, ... }; `media`
 *  ({ images, attachments }) is left as it was when not given. */
export function putDoc(doc, media) {
  return run("readwrite", (s) => {
    s.list.put({ id: doc.id, title: doc.title, updated: doc.updated }, doc.id);
    s.docs.put(doc, doc.id);
    if (media) s.media.put(media, doc.id);
  });
}

/** A document with its `media`, or undefined. */
export async function getDoc(id) {
  let doc;
  let media;
  await run("readonly", (s) => {
    s.docs.get(id).onsuccess = (e) => (doc = e.target.result);
    s.media.get(id).onsuccess = (e) => (media = e.target.result);
  });
  return doc && { ...doc, media: media || { images: [], attachments: [] } };
}

export function deleteDoc(id) {
  return run("readwrite", (s) => {
    for (const store of STORES) s[store].delete(id);
  });
}

/** The file a document is saved in (a FileSystemFileHandle), if any. */
export function getFile(id) {
  return run("readonly", (s) => s.files.get(id));
}

export function putFile(id, handle) {
  return run("readwrite", (s) => (handle ? s.files.put(handle, id) : s.files.delete(id)));
}

/** A new document's id. */
export function newId() {
  return Date.now().toString(36) + Math.random().toString(36).slice(2, 8);
}
