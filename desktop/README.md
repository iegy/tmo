<!--
Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
SPDX-License-Identifier: CC-BY-4.0
-->

# TMO Studio for the desktop and Android

The viewer and the editor in a window of their own, from disk: no internet,
nothing leaves the computer. It is what `.tmo` files open with (double click,
or "Open with"), saves through the system's save dialog, and opens links in
your own browser, only after you confirm.

It is a thin [Tauri](https://tauri.app) shell around [`viewer/`](../viewer/):
[`src-tauri/src/lib.rs`](src-tauri/src/lib.rs) is all of it, for the desktop
and for Android. The pages can
read only files you opened, and the window's content security policy allows
no outside scripts or connections.

## Build

```sh
sh viewer/build.sh                 # the pages and the WebAssembly core
cd desktop
npx @tauri-apps/cli@2 build        # installers for this system
```

Needs Rust and, on Linux, `libwebkit2gtk-4.1-dev`, `libgtk-3-dev`,
`libayatana-appindicator3-dev`, `librsvg2-dev` and `patchelf`. Installers for
Windows, macOS and Linux are built by the release workflow and attached to each
release. They are not code-signed yet, so Windows SmartScreen and macOS
Gatekeeper ask you to confirm the first time you open the app.

## Android

The same app, built as an APK. On Android it opens `.tmo` files from a file
manager or from "Share", and saves through Android's own save screen. The
Android project is made at build time (`tauri android init`) and is not kept
in the repository; [`tauri.android.conf.json`](src-tauri/tauri.android.conf.json)
holds what differs on Android.

```sh
cargo install tauri-cli --version "^2" --locked
sh viewer/build.sh
cd desktop/src-tauri
cargo tauri android init
cargo tauri icon icons/icon.png
cargo tauri android build --apk
```

Needs Rust with the Android targets, JDK 17, the Android SDK and NDK
(`ANDROID_HOME`, `NDK_HOME`). The [Android workflow](../.github/workflows/android.yml)
builds the APK on every change to the app and tries it on an emulator; the
release workflow signs it with the project's key (the `ANDROID_KEYSTORE`,
`ANDROID_KEYSTORE_PASSWORD` and `ANDROID_KEY_ALIAS` secrets) and attaches it
to the release.
