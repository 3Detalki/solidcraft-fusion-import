# Fusion corpus

Public projects that publish Fusion designs (`.f3d`, `.f3z`), each listed with its page and
licence:

- `universality-smoke.json`: twelve independent projects for repeatable packaged
  plugin checks, chosen before measuring success. Geometry and history coverage
  are counted separately by `tools/verify_fusion_corpus.py`; current limitations
  are in `docs/COMPATIBILITY.md`.

- `github.json`: the Fusion files of the projects' GitHub repositories, each repository pinned to a commit and each file checked by its git blob hash, or by
  its sha256 when the repository keeps it in Git LFS. Its `note` says what was left out
  (symbolic links, copies, most of the two part libraries); `without` lists the listed
  repositories that hold no Fusion file.
- `sources.json`: GitHub release assets (the newest version of each design) and files from
  other hosts, each checked by its sha256; and the sets that only a browser can fetch
  (`manual`: download them into `files/NAME/`; `got` holds the sha256 of the files fetched by
  hand, `status` why a set is missing). `catalogs` are sites to search for more.

`python3 tools/corpus.py fetch --system fusion [NAME...]` downloads them into `files/`
(git-ignored): `files/github/OWNER__REPO/PATH` and `files/NAME/`. Nothing checks them yet
(`docs/fusion/FORMAT.md`).

The files are third-party data and are not part of this repository. See `docs/PROVENANCE.md`.
