// Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
// SPDX-License-Identifier: Apache-2.0

// Home page: points the download button at the right file for this
// computer, from the latest GitHub release. Without network or API access
// the button keeps linking to the releases page.

const PLATFORMS = [
  { key: "windows-x64", label: "ويندوز" },
  { key: "macos-arm64", label: "ماك (M1 وأحدث)" },
  { key: "macos-x64", label: "ماك (Intel)" },
  { key: "linux-x64", label: "لينكس" },
  { key: "linux-arm64", label: "لينكس (Arm)" },
];

function guessPlatform() {
  const ua = navigator.userAgent;
  const platform = (navigator.userAgentData && navigator.userAgentData.platform) || navigator.platform || "";
  if (/Win/i.test(platform) || /Windows/.test(ua)) return "windows-x64";
  if (/Mac/i.test(platform) || /Mac OS X/.test(ua)) {
    // Browsers on Apple silicon still report Intel; most Macs sold since
    // 2021 are Arm, and the Intel build is offered next to it.
    return "macos-arm64";
  }
  if (/Linux/i.test(platform) && !/Android/i.test(ua)) return /aarch64|arm64/i.test(ua + platform) ? "linux-arm64" : "linux-x64";
  return null;
}

async function wireDownloads() {
  let release;
  try {
    const res = await fetch("https://api.github.com/repos/iegy/Mega/releases/latest", {
      headers: { Accept: "application/vnd.github+json" },
    });
    if (!res.ok) return;
    release = await res.json();
  } catch {
    return;
  }
  const assets = new Map();
  for (const a of release.assets || []) {
    const p = PLATFORMS.find((x) => a.name.includes(`-${x.key}.`));
    if (p) assets.set(p.key, a.browser_download_url);
  }
  if (!assets.size) return;

  const mine = guessPlatform();
  const main = document.getElementById("dlMain");
  const others = document.getElementById("dlOthers");
  if (mine && assets.has(mine)) {
    main.href = assets.get(mine);
    main.textContent = `نزّل لـ${PLATFORMS.find((p) => p.key === mine).label}`;
  }
  others.textContent = mine ? "أو لنظام آخر: " : `الإصدار ${release.tag_name}: `;
  for (const p of PLATFORMS) {
    if (p.key === mine || !assets.has(p.key)) continue;
    const a = document.createElement("a");
    a.href = assets.get(p.key);
    a.textContent = p.label;
    others.append(a);
  }
}

wireDownloads();
