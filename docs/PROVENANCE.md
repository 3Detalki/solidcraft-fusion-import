# Provenance and licensing

This project reads a proprietary, undocumented format. This file states where the knowledge comes
from and what may be distributed, so that users and contributors can judge it for themselves.

## Format knowledge

- `docs/inventor/FORMAT.md` is this project's description of the file format, compiled from analysis of sample
  files: unpacking the container, hex dumps,
  and checking decoded values against known dimensions and against the solid stored in each file.
- The code in `crates/` is written from `docs/inventor/FORMAT.md`, `docs/inventor/MAPPING.md` and sample files only.
  It contains no code from any other project.
- No Autodesk source code, SDK, header, or leaked material was used. No Inventor binary was
  disassembled.

## Licence of this project

`MIT OR Apache-2.0` (see `LICENSE-MIT` and `LICENSE-APACHE`) for the code, the tools, the tests
and the fixtures in `tests/fixtures/`; `CC-BY-4.0` (see `docs/LICENSE.md`) for the documents in
`docs/`.

## Test data

- Sample files from Autodesk's support site are Autodesk's property. `corpus/inventor/sources.json` lists
  each set with its page. They are downloaded by `tools/corpus.py fetch` into `corpus/inventor/files`, which
  is git-ignored. They are never committed or redistributed. The documentation and the tests
  name files of these sets and say what was found in them (which records, which features, which
  numbers); they hold none of a file's content.
- Any other third-party model follows the same rule unless its licence allows redistribution, in
  which case that licence is recorded next to it.
- Published hardware projects added on 2026-11-23 as whole projects (parts, assemblies,
  drawings): NHTSA's THOR-50M and THOR-05F crash-test dummies (US government work, no licence
  stated; parts of the design are under a third party's patent), Benchtop mesoSPIM, 4Pi-SMS
  and BetaBots (GPL-3.0), TIGERs Mannheim v2025 (own licence: educational, research and
  non-commercial use, no sale), Altair (UT Southwestern: non-profit or academic research use
  only), openUC2 and the Opentrons microscope (CERN OHL v1.2 for the hardware), ScarfingTool,
  the TU Dortmund screw-compressor rig and Twinkle (CC BY 4.0), the gas-leak inspection robot
  (CERN-OHL-P-2.0), and RoboFEI SSL 2023, ShapeOko, AX-01 and NICO (no licence stated; NICO
  asks for a citation). Two more are fetched by hand (meSPIM from CDC Stacks, a community
  Inventor conversion of Citrus Circuits' 2026 robot). Each licence is recorded with its
  source in `corpus/inventor/sources.json` or `corpus/inventor/github.json`. Whatever the licence allows, they
  stay in `corpus/inventor/files` like the rest and are never committed.
- Fusion designs (`corpus/fusion/sources.json`, `corpus/fusion/github.json`, drawn from
  `corpus/fusion/curated_seed.md`): public GitHub repositories and release assets, and files
  that FIRST, NXP, hackaday.io and a course page offer for download; each licence (GPL, MIT,
  Apache, CC BY, CERN OHL, own or none stated) is recorded with its source. Sets that only a
  browser can fetch are marked `manual`. They stay in `corpus/fusion/files` like the Inventor
  sets and are never committed.
- `tests/fixtures/` holds parts made by the project's author, published under the project's
  licence.
- `tests/fixtures/nist/` holds the Inventor parts of NIST's PMI test cases, unchanged. They are
  US government work in the public domain (17 U.S.C. 105, as their README states), so they may
  be redistributed; they are not under the project's licence. Source and the disclaimer are in
  `tests/fixtures/nist/README.md`.
- Parts given by users (see `CONTRIBUTING.md`) are for testing only, kept in the git-ignored
  `corpus/inventor/files/` and treated like the Autodesk samples, unless the giver allowed them as
  fixtures. Only then are they committed to `tests/fixtures/`, under the project's licence,
  with the giver's permission recorded in `tests/fixtures/README.md`.

## Trademarks

Autodesk and Inventor are trademarks of Autodesk, Inc., used here only to say what the software
reads. This project is not affiliated with or endorsed by Autodesk.

## Contributing

The project takes no code contributions; all code is written with AI coding agents under the
maintainer's direction and the rules
above. New format knowledge goes into `docs/inventor/FORMAT.md` first, as facts about the bytes, and code
is written from that. Nothing is copied from other importers, and nothing is derived from
Autodesk source code, SDK headers under licence terms that forbid it, or decompiled binaries.
