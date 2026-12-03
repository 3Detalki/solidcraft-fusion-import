# Development

Requirements: Rust with the `wasm32-unknown-unknown` target, [`wasm-tools`](https://github.com/bytecodealliance/wasm-tools),
Python 3.10+, and `solidcraft-cli` on the `PATH`.

```sh
tools/package-plugin.sh              # build the plugin: out/autodesk-import.zip
cargo build --release                # build the command-line converter
python3 -m autodesk2sc part.ipt -o out    # convert and check one part
```

`autodesk2sc` writes the SolidCraft design, the stored solid as STEP, and a report with the check
result and every loss.

## Tests

```sh
cargo test                                # unit tests
python3 tools/run_tests.py                # the Python tests, six at a time; they hold each starter part to its best result so far
python3 tools/corpus.py fetch             # download the test corpus (not part of this repository)
python3 tools/corpus.py run               # check all of it: out/check-report.md
python3 tools/record_run.py "what changed"  # record the run: docs/RESULTS.md and the README chart
python3 tools/progress.py --open          # how far a run is and the open GitHub issues; the page out/progress.html
python3 tools/check_fusion.py --plugin --percent 10   # Fusion files through the built plugin, beside the command line
```

`AUTODESK2SC` names another built `autodesk2sc` for the tools and tests, `PLUGIN_ZIP` another
plugin for `tests/test_fusion_plugin.py`; `tools/package-plugin.sh` builds from
`CARGO_TARGET_DIR` into `PLUGIN_OUT` (default `target`, `out`).

## Repository layout

| Path | Contents |
|---|---|
| `crates/autodesk-core` | what the systems share: the list of systems, the stored-solid reader, the STEP writer and their geometry, the writer of a design of components, exact solids and placed occurrences (`design`) |
| `crates/inventor-core` | Inventor: file reader, converter, where the stored solid lies, the check |
| `crates/fusion-core` | Fusion: the archive, the designs in it, a design's structure (components, occurrences, which bodies of which blob are whose: `structure`), their solid blobs, the check of their solids, a file written as a design of its exact solids (`import`), and the plugin's route for it (`selfcheck`: read within the limits, the bodies confirmed staged together) |
| `crates/autodesk-plugin` | the SolidCraft plugin (WebAssembly component), all systems |
| `crates/autodesk2sc-cli` | the `autodesk2sc` command-line tool, all systems |
| `batch/` | the batch import scripts for users |
| `mapping/` | the iProperties mapping editor for users (one offline HTML file) |
| `tools/` | corpus download, checks, packaging, results |
| `docs/` | per system the file format and the mapping to SolidCraft ([Inventor](inventor/FORMAT.md), [its mapping](inventor/MAPPING.md); [Fusion](fusion/FORMAT.md), [its mapping](fusion/MAPPING.md)), [releases](VERSIONS.md), [provenance](PROVENANCE.md) |

## Systems

A system is one Autodesk program whose files are imported. To add one: a case of
`autodesk_core::System` (name, extensions), a crate `crates/NAME-core`, a folder `docs/NAME/`
with `FORMAT.md` and `MAPPING.md`, and the choice by extension in `autodesk2sc` and the plugin.
A system's extensions go into `autodesk-import/plugin.json` when `System::imports` turns true
(a test of the plugin holds the two together).

All code is written by AI coding agents under the maintainer's direction; see
[CONTRIBUTING.md](../CONTRIBUTING.md) for what help is taken.
