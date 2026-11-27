# Development

Requirements: Rust with the `wasm32-unknown-unknown` target, [`wasm-tools`](https://github.com/bytecodealliance/wasm-tools),
Python 3.10+, and `solidcraft-cli` on the `PATH`.

```sh
tools/package-plugin.sh              # build the plugin: out/inventor-import.zip
cargo build --release                # build the command-line converter
python3 -m inventor2sc part.ipt -o out    # convert and check one part
```

`inventor2sc` writes the SolidCraft design, the stored solid as STEP, and a report with the check
result and every loss.

## Tests

```sh
cargo test                                # unit tests
python3 -m unittest discover tests        # holds each starter part to its best result so far
python3 tools/corpus.py fetch             # download the test corpus (not part of this repository)
python3 tools/corpus.py run               # check all of it: out/check-report.md
python3 tools/record_run.py "what changed"  # record the run: docs/RESULTS.md and the README chart
python3 tools/progress.py --open          # how far a run is; the page out/progress.html
```

## Repository layout

| Path | Contents |
|---|---|
| `crates/inventor-core` | file reader, converter, stored-solid reader and STEP writer, the check |
| `crates/inventor-plugin` | the SolidCraft plugin (WebAssembly component) |
| `crates/inventor2sc-cli` | the `inventor2sc` command-line tool |
| `batch/` | the batch import scripts for users |
| `mapping/` | the iProperties mapping editor for users (one offline HTML file) |
| `tools/` | corpus download, checks, packaging, results |
| `docs/` | [file format](FORMAT.md), [mapping to SolidCraft](MAPPING.md), [releases](VERSIONS.md), [provenance](PROVENANCE.md) |

All code is written by AI coding agents under the maintainer's direction; see
[CONTRIBUTING.md](../CONTRIBUTING.md) for what help is taken.
