#!/usr/bin/env sh
# Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
# SPDX-License-Identifier: Apache-2.0
# Builds the WebAssembly core of the viewer into viewer/pkg.
# Needs: rustup target add wasm32-unknown-unknown
#        cargo install wasm-bindgen-cli --version <the wasm-bindgen version in Cargo.lock>
set -eu
cd "$(dirname "$0")/.."
bindgen() {
  wasm-bindgen --target web --no-typescript \
    --remove-name-section --remove-producers-section \
    --out-dir "$1" target/wasm32-unknown-unknown/wasm/tmo_wasm.wasm
}
# The viewer's module: read, verify, draw, decrypt, export PDF.
cargo build --target wasm32-unknown-unknown -p tmo-wasm --profile wasm
bindgen viewer/pkg
# The create page's module adds typesetting and encryption.
cargo build --target wasm32-unknown-unknown -p tmo-wasm --profile wasm --features create
bindgen viewer/pkg-create
# Importing Word and PDF files is a module of its own, loaded only when used.
cargo build --target wasm32-unknown-unknown -p tmo-wasm --profile wasm --features import
bindgen viewer/pkg-import
cp fonts/NotoNaskhArabic-Regular.ttf fonts/Amiri-Regular.ttf fonts/NotoKufiArabic-Regular.ttf fonts/NotoSansArabic-Regular.ttf viewer/
cp examples/report-ar.tmo examples/report-ar-signed.tmo examples/report-ar-locked.tmo viewer/
echo "Built viewer/pkg. Serve it with: python3 -m http.server -d viewer"
