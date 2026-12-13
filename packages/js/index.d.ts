// Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
// SPDX-License-Identifier: Apache-2.0

import { TmoDocument } from "./dist/node/tmo_wasm.js";

export {
  TmoDocument,
  TmoBuilder,
  isEncrypted,
  encryptTmo,
  importTmo,
  importWord,
  importPdf,
  importHtml,
  version,
} from "./dist/node/tmo_wasm.js";

/** The Noto Naskh Arabic font that comes with the package (OFL 1.1). */
export function defaultFont(): Promise<Uint8Array>;

/**
 * Opens a .tmo file from bytes. Every checksum is checked and the document
 * validated; signatures are verified. A locked file needs its password.
 */
export function open(bytes: Uint8Array | ArrayBuffer, password?: string): TmoDocument;

export interface BuildOptions {
  /** a3, a4, a5, b5, letter or legal, with -landscape for landscape. Default a4. */
  paper?: string;
  /** auto (default), rtl or ltr. */
  dir?: "auto" | "rtl" | "ltr";
  /** Default: the first heading. */
  title?: string;
  author?: string;
  /** A font tried before the built-in Noto Naskh Arabic. */
  font?: Uint8Array;
  /** Pictures the Markdown shows as ![alt](name): PNG, JPEG or WebP. */
  images?: Record<string, Uint8Array>;
}

/** Typesets Markdown into a .tmo file with fixed pages. */
export function build(markdown: string, options?: BuildOptions): Promise<Uint8Array>;
