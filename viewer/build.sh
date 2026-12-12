#!/usr/bin/env sh
# Builds the WebAssembly core of the viewer into viewer/pkg.
# Needs: rustup target add wasm32-unknown-unknown
#        cargo install wasm-bindgen-cli --version <the wasm-bindgen version in Cargo.lock>
set -eu
cd "$(dirname "$0")/.."
cargo build --target wasm32-unknown-unknown -p tmo-wasm --profile wasm
wasm-bindgen --target web --no-typescript \
  --remove-name-section --remove-producers-section \
  --out-dir viewer/pkg \
  target/wasm32-unknown-unknown/wasm/tmo_wasm.wasm
cp examples/report-ar.tmo viewer/report-ar.tmo
echo "Built viewer/pkg. Serve it with: python3 -m http.server -d viewer"
