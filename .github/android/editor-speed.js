// Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
// SPDX-License-Identifier: Apache-2.0
//
// How quick the editor is with a long document, inside the app's own web
// view on the emulator. It needs a debug build of the app (its web view can
// be inspected) and the Playwright package:
//
//   node .github/android/editor-speed.js            the app on the emulator
//   node .github/android/editor-speed.js <url>      a browser, for trying it
//
// It writes about 100 pages into the editor's draft, opens the editor,
// types like a person, and says how long the page could not answer
// (the longest stall), how long until the pages showed what was typed,
// and how long a far page takes to show. It fails when the page stalls
// for more than STALL_LIMIT ms.

const STALL_LIMIT = 4000;
const PARAGRAPHS = 600;

function longDocument() {
  const s = "هذا نص تجريبي طويل لقياس سرعة المحرر، فيه كلام عربي وبعض English words كمان علشان نشوف الأداء على مستند كبير. ";
  let md = "# مستند طويل\n\n";
  for (let i = 0; i < PARAGRAPHS; i++) {
    if (i % 20 === 0) md += `## الفصل ${i / 20 + 1}\n\n`;
    if (i % 50 === 25) md += "| أ | ب | ج |\n|---|---|---|\n| 1 | 2 | 3 |\n| 4 | 5 | 6 |\n\n";
    md += s.repeat(4) + "\n\n";
  }
  return md;
}

const pagesShown = () => /صفح|page/.test(document.getElementById("status").textContent);

async function measure(page, open) {
  // The draft is the long document; the editor opens on it.
  await page.evaluate((src) => {
    localStorage.setItem("tmo-create-draft", JSON.stringify({ src }));
    localStorage.setItem("tmo-studio-editor", "visual");
  }, longDocument());
  const t0 = Date.now();
  await open();
  await page.waitForFunction(pagesShown, null, { timeout: 180000 });
  const ready = Date.now() - t0;
  const status = await page.textContent("#status");

  // On a phone the editor and the pages take turns; start writing.
  if (await page.isVisible("#modeWrite")) await page.click("#modeWrite");
  await page.evaluate(() => {
    window.__stalls = [];
    window.__updates = [];
    new PerformanceObserver((l) => l.getEntries().forEach((e) => __stalls.push(e.duration))).observe({ type: "longtask" });
    new MutationObserver(() => __updates.push(performance.now())).observe(document.getElementById("status"), { childList: true });
    const p = document.querySelectorAll("#wys > p")[3];
    const r = document.createRange();
    r.selectNodeContents(p);
    r.collapse(false);
    document.getElementById("wys").focus();
    getSelection().removeAllRanges();
    getSelection().addRange(r);
  });
  // Forty letters at about eight a second, with a pause halfway.
  let lastKey = 0;
  for (let i = 0; i < 40; i++) {
    await page.keyboard.type("ب");
    lastKey = await page.evaluate(() => performance.now());
    await page.waitForTimeout(i === 20 ? 1500 : 120);
  }
  await page.waitForFunction((t) => __updates.some((x) => x > t), lastKey, { timeout: 180000 }).catch(() => {});
  const typing = await page.evaluate((t) => ({
    stalls: __stalls.map(Math.round),
    pagesAfter: Math.round((__updates.find((x) => x > t) ?? NaN) - t),
  }), lastKey);
  const typed = await page.evaluate(() => document.querySelectorAll("#wys > p")[3].textContent.endsWith("ب".repeat(19)));

  // The pages: page 60 is scrolled to and must show.
  if (await page.isVisible("#modePreview")) await page.click("#modePreview");
  const far = await page.evaluate(async () => {
    const sheet = document.querySelectorAll(".sheet")[59];
    if (!sheet) return null;
    const t = performance.now();
    sheet.scrollIntoView();
    for (;;) {
      const shown = sheet.querySelector("svg, img:not([hidden])");
      if (shown && (shown.tagName !== "IMG" || (shown.complete && shown.naturalWidth))) return Math.round(performance.now() - t);
      if (performance.now() - t > 60000) return -1;
      await new Promise((r) => setTimeout(r, 20));
    }
  });
  const stalls = await page.evaluate(() => __stalls.map(Math.round));
  return { status, ready, typing, typed, far, stalls, dom: await page.evaluate(() => document.getElementsByTagName("*").length) };
}

function report(r) {
  const longest = Math.max(0, ...r.stalls);
  const total = r.stalls.reduce((a, b) => a + b, 0);
  console.log(`document: ${r.status}`);
  console.log(`editor ready with it: ${r.ready} ms`);
  console.log(`while typing: ${r.typing.stalls.length} stalls, longest ${Math.max(0, ...r.typing.stalls)} ms`);
  console.log(`pages showed the typing ${r.typing.pagesAfter} ms after the last letter`);
  console.log(`page 60 showed ${r.far} ms after scrolling to it`);
  console.log(`in all: ${r.stalls.length} stalls, ${total} ms, longest ${longest} ms; ${r.dom} elements on the page`);
  let ok = true;
  if (!r.typed) {
    console.log("::error::the letters typed are not all in the editor");
    ok = false;
  }
  if (r.far < 0) {
    console.log("::error::page 60 did not show");
    ok = false;
  }
  if (longest > STALL_LIMIT) {
    console.log(`::error::the editor stopped answering for ${longest} ms`);
    ok = false;
  }
  return ok;
}

async function onEmulator() {
  const { _android } = require("playwright-core");
  const [device] = await _android.devices();
  if (!device) throw new Error("no Android device");
  await device.shell("am force-stop net.iegy.tmo");
  await device.shell("monkey -p net.iegy.tmo -c android.intent.category.LAUNCHER 1");
  const webview = await device.webView({ pkg: "net.iegy.tmo" }, { timeout: 60000 });
  const page = await webview.page();
  await page.waitForLoadState();
  const open = () => Promise.all([
    page.waitForURL(/create\.html/, { timeout: 60000 }),
    page.evaluate(() => setTimeout(() => location.assign("create.html"))),
  ]);
  const ok = report(await measure(page, open));
  await device.close();
  return ok;
}

async function inBrowser(url) {
  const { chromium, devices } = require("playwright");
  const browser = await chromium.launch();
  const context = await browser.newContext({ ...devices["Pixel 7"] });
  const page = await context.newPage();
  await page.goto(new URL("view.html", url).href);
  const ok = report(await measure(page, () => page.goto(new URL("create.html", url).href)));
  await browser.close();
  return ok;
}

(process.argv[2] ? inBrowser(process.argv[2]) : onEmulator())
  .then((ok) => process.exit(ok ? 0 : 1))
  .catch((e) => {
    console.log(`::error::${e.message || e}`);
    process.exit(1);
  });
