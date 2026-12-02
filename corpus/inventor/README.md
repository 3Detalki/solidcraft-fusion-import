# Test corpus

`sources.json` lists where test files come from. `tools/corpus.py fetch` downloads them into
`files/` (git-ignored), and the GitHub projects listed in `github.json` into `files/github/` (each
pinned to a commit and checked by its blob hash); `tools/corpus.py run` imports every part and
writes `out/check-report.md`.

Each GitHub repository is fetched as a whole project (parts, assemblies `.iam`, drawings `.idw`
and `.dwg`, presentations `.ipn`, project files `.ipj`), so that assemblies and drawings find the
files they refer to at their paths. `files` lists the parts the check measures (one per shape,
see the note in `github.json`); `project` lists the rest of the project, which the check does
not measure (`tools/check.py` skips the `.ipt` files listed only there).

An archive in `sources.json` is checked against its `sha256` when one is recorded and refused
when a member would land outside its folder or is a link; it is unpacked into `files/NAME/` and
kept there (`archive` names the saved file when the URL does not). A set offered only as single
files lists them under `files` (path, url, sha256 each). `tools/corpus.py fetch NAME...` fetches
only the named sets (`github` for the GitHub projects).

Sets that only a browser can download (the host refuses scripted downloads) are marked `manual`
in `sources.json`: fetch them by hand and unpack each into `files/NAME/`.

The files are third-party data and are not part of this repository. See `docs/PROVENANCE.md`.
