<!--
Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
SPDX-License-Identifier: CC-BY-4.0
-->

# TMO Studio for the desktop

The viewer and the editor in a window of their own, from disk: no internet,
nothing leaves the computer. It is what `.tmo` files open with (double click,
or "Open with"), saves through the system's save dialog, and opens links in
your own browser, only after you confirm.

It is a thin [Tauri](https://tauri.app) shell around [`viewer/`](../viewer/):
[`src-tauri/src/main.rs`](src-tauri/src/main.rs) is all of it. The pages can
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
