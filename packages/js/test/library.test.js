// Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
// SPDX-License-Identifier: Apache-2.0

import { test } from "node:test";
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { open, build, isEncrypted, encryptTmo, importTmo, version } from "../index.js";

const example = (name) => readFile(new URL(`../../../examples/${name}`, import.meta.url));

test("opens the example: pages, text, drawing, PDF", async () => {
  const doc = open(await example("report-ar.tmo"));
  const info = JSON.parse(doc.info());
  assert.equal(info.verified, true);
  assert.equal(info.rtl, true);
  assert.equal(doc.pageCount(), info.pages);
  assert.ok(doc.plainText().startsWith("تقرير مشروع TMO"));
  assert.ok(doc.pageSvg(0).startsWith("<svg"));
  const [w, h] = doc.pageSize(0);
  assert.ok(Math.abs(w - 595.28) < 0.01 && Math.abs(h - 841.89) < 0.01);
  const pdf = doc.toPdf("report-ar.tmo");
  assert.equal(new TextDecoder().decode(pdf.subarray(0, 5)), "%PDF-");
  doc.free();
});

test("checks signatures", async () => {
  const doc = open(await example("report-ar-signed.tmo"));
  const [sig] = JSON.parse(doc.info()).signatures;
  assert.equal(sig.status.kind, "valid");
  assert.equal(sig.signer, "مثال للتجربة");
  doc.free();
});

test("opens a locked file only with its password", async () => {
  const bytes = await example("report-ar-locked.tmo");
  assert.equal(isEncrypted(bytes), true);
  assert.throws(() => open(bytes));
  assert.throws(() => open(bytes, "wrong"));
  const doc = open(bytes, "tmo-2026");
  assert.equal(JSON.parse(doc.info()).encrypted, true);
  doc.free();
});

test("builds, encrypts and reads back a document", async () => {
  const bytes = await build("# عنوان\n\nفقرة فيها **English** و `.tmo`.", { paper: "a5", author: "اختبار" });
  const doc = open(bytes);
  assert.equal(JSON.parse(doc.info()).title, "عنوان");
  assert.match(doc.plainText(), /فقرة فيها English/);
  doc.free();
  const locked = encryptTmo(bytes, "سر");
  assert.equal(isEncrypted(locked), true);
  assert.equal(open(locked, "سر").plainText(), open(bytes).plainText());
});

test("gives a .tmo file back as Markdown for editing", async () => {
  const back = JSON.parse(importTmo(await example("report-ar.tmo")));
  assert.equal(back.source, "tmo-file");
  assert.ok(back.markdown.startsWith("# تقرير مشروع TMO"));
  assert.equal(version(), JSON.parse(await readFile(new URL("../package.json", import.meta.url))).version);
});
