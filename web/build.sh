#!/usr/bin/env bash
# Build the browser version into dist/ (a static site: index.html + JS + wasm).
# Needs: rustup target add wasm32-unknown-unknown
#        cargo install wasm-bindgen-cli --version <same as wasm-bindgen in Cargo.lock>
# Optional: wasm-opt (from binaryen) to shrink the .wasm further.
set -euo pipefail
cd "$(dirname "$0")/.."

# Keep the wasm feature section for wasm-bindgen (the native profile strips).
CARGO_PROFILE_RELEASE_STRIP=false cargo build --release --target wasm32-unknown-unknown
rm -rf dist
wasm-bindgen --target web --no-typescript --out-dir dist \
  target/wasm32-unknown-unknown/release/good-old-cards.wasm
if command -v wasm-opt >/dev/null; then
  if wasm-opt -Oz --all-features --strip-debug -o dist/opt.wasm dist/good-old-cards_bg.wasm; then
    mv dist/opt.wasm dist/good-old-cards_bg.wasm
  else
    echo "wasm-opt failed; keeping the unoptimized module" >&2
    rm -f dist/opt.wasm
  fi
fi
cp web/index.html dist/
ls -l dist
