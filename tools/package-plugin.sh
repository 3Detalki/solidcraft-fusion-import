#!/bin/sh
# Builds the SolidCraft importer plugin and packs it as out/autodesk-import.zip.
# Needs: cargo with the wasm32-unknown-unknown target, wasm-tools, zip.
# CARGO_TARGET_DIR: where cargo builds (default target); PLUGIN_OUT: the folder the zip is
# written to in place of out (a build beside the released one: a worktree, a measurement).
set -eu
root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"
target=${CARGO_TARGET_DIR:-target}
out=${PLUGIN_OUT:-out}
cargo build --release --target wasm32-unknown-unknown -p autodesk-plugin
stage=$out/plugin/autodesk-import
rm -rf "$out/plugin" "$out/autodesk-import.zip"
mkdir -p "$stage"
wasm-tools component new "$target/wasm32-unknown-unknown/release/autodesk_plugin.wasm" -o "$stage/autodesk-import.wasm"
cp autodesk-import/plugin.json "$stage/plugin.json"
cp -r autodesk-import/icons "$stage/icons"
cp LICENSE-MIT LICENSE-APACHE "$stage/"
(cd "$out/plugin" && zip -q -r -X ../autodesk-import.zip autodesk-import)
ls -l "$out/autodesk-import.zip" "$stage/autodesk-import.wasm"
