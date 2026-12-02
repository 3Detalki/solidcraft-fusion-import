# Test corpus

One folder for each system, each with the list of where its sample files come from and a
`files/` folder (git-ignored) they are fetched into. The files are third-party data and are not
part of this repository; see `docs/PROVENANCE.md`.

- [`inventor/`](inventor/README.md): `sources.json` and `github.json`, fetched and checked by
  `tools/corpus.py`.
- [`fusion/`](fusion/README.md): `sources.json` and `github.json`, drawn from `curated_seed.md`,
  fetched by `tools/corpus.py fetch --system fusion`; nothing checks them yet.
