// Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
// SPDX-License-Identifier: Apache-2.0
//
// What the app (desktop/, for the desktop and Android) adds to the pages:
// files the system opens with it, saving through the system's dialog, and
// links in the user's own browser. In a browser none of this exists and every
// function says so, so the pages fall back to what browsers do.

const tauri = typeof window !== "undefined" ? window.__TAURI__ : null;

export const isDesktop = Boolean(tauri && tauri.core);

/** Saves `bytes` through the save dialog. Resolves to a number to save into
 *  the same file again with `saveAgain`, or null when the user cancelled. */
export async function saveFile(bytes, name) {
  return tauri.core.invoke("save_file", bytes, {
    headers: { "x-file-name": encodeURIComponent(name) },
  });
}

/** Saves `bytes` into the file `saveFile` gave `number` for, without asking. */
export async function saveAgain(bytes, number) {
  return tauri.core.invoke("save_again", bytes, {
    headers: { "x-file": String(number) },
  });
}

/** Opens a web or mail link in the user's own browser. */
export function openLink(url) {
  return tauri.core.invoke("open_link", { url });
}

/** The name to show for a path, or for an Android content:// link, which
 *  often ends in a number rather than the file's name. */
function fileName(path) {
  let last = path.split(/[\\/]/).pop();
  if (path.startsWith("content://")) {
    try {
      last = decodeURIComponent(last).split(/[/:]/).pop();
    } catch {
      last = "";
    }
    if (!/\.tmo$/i.test(last)) last = "document.tmo";
  }
  return last;
}

/** Calls `open(bytes, name)` for each file the system opens with the app,
 *  now and later. */
export async function watchOpened(open) {
  if (!isDesktop) return;
  const pull = async () => {
    for (const path of await tauri.core.invoke("take_pending")) {
      const data = await tauri.core.invoke("read_file", { path });
      open(new Uint8Array(data), fileName(path));
    }
  };
  await tauri.event.listen("tmo-open", () => pull().catch(() => {}));
  await pull().catch(() => {});
}
