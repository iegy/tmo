#!/usr/bin/env sh
# Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
# SPDX-License-Identifier: Apache-2.0
# Builds the JavaScript package into packages/js/dist: one module for
# Node.js and one for browsers and bundlers, from the same WebAssembly.
# Needs: rustup target add wasm32-unknown-unknown
#        cargo install wasm-bindgen-cli --version <the wasm-bindgen version in Cargo.lock>
set -eu
cd "$(dirname "$0")/../.."
cargo build --target wasm32-unknown-unknown -p tmo-wasm --profile wasm --features create,import
wasm=target/wasm32-unknown-unknown/wasm/tmo_wasm.wasm
out=packages/js/dist
rm -rf "$out"
wasm-bindgen --target nodejs --remove-name-section --remove-producers-section --out-dir "$out/node" "$wasm"
wasm-bindgen --target web --remove-name-section --remove-producers-section --out-dir "$out/web" "$wasm"
# The Node.js module is CommonJS inside an ES module package.
echo '{ "type": "commonjs" }' > "$out/node/package.json"
mkdir -p "$out/fonts"
cp fonts/NotoNaskhArabic-Regular.ttf fonts/OFL.txt "$out/fonts/"
cp LICENSE NOTICE packages/js/
echo "Built $out"
