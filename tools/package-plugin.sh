#!/bin/sh
# Builds the SolidCraft importer plugin and packs it as out/inventor-import.zip.
# Needs: cargo with the wasm32-unknown-unknown target, wasm-tools, zip.
set -eu
root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"
cargo build --release --target wasm32-unknown-unknown -p inventor-plugin
stage=out/plugin/inventor-import
rm -rf out/plugin out/inventor-import.zip
mkdir -p "$stage"
wasm-tools component new target/wasm32-unknown-unknown/release/inventor_plugin.wasm -o "$stage/inventor-import.wasm"
cp inventor-import/plugin.json "$stage/plugin.json"
cp -r inventor-import/icons "$stage/icons"
cp LICENSE-MIT LICENSE-APACHE "$stage/"
(cd out/plugin && zip -q -r -X ../inventor-import.zip inventor-import)
ls -l out/inventor-import.zip "$stage/inventor-import.wasm"
