#!/usr/bin/env bash
# Build the browser version into dist/ (a static site: index.html + JS + wasm).
# The site root shows the game menu; each game also gets its own page
# (dist/klondike/index.html, ...) so it can be bookmarked. All pages load the
# same JS and wasm, and the game reads the address to pick what to show.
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
for game in klondike:Klondike freecell:FreeCell spider:Spider yukon:Yukon; do
  slug=${game%%:*} name=${game#*:}
  mkdir -p "dist/$slug"
  sed -e "s|<title>Good Old Cards</title>|<title>$name Solitaire</title>|" \
      -e 's|"./good-old-cards.js"|"../good-old-cards.js"|' \
      web/index.html > "dist/$slug/index.html"
done
ls -lR dist
