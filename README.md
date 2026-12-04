<p align="center">
  <img src="docs/img/icon.svg" alt="Autodesk Import icon: a blue 3D letter A" width="128">
</p>

<h1 align="center">Autodesk Import for SolidCraft</h1>

<p align="center">
  A <a href="https://github.com/tangency-labs/solidcraft">SolidCraft</a> plugin that opens Autodesk Inventor parts and assemblies<br>
  with their editable feature history, verified against the solid each file stores.<br>
  Autodesk Fusion designs open as their exact solids; their history is in work.
</p>

## What it does

- **Inventor parts (`.ipt`)** open with their parameters, sketches and features, ready to edit.
- **Inventor assemblies (`.iam`)** open with every part in its place.
- **Fusion designs (`.f3d`, `.f3z`)** open as their exact solids, every component and body in
  its place. Their timeline is not imported yet, so the bodies are not editable features.
  Nothing is left out of a large design for its size; a very large one can take many
  minutes and several GB of memory, and Cancel ends it.
- **Never a wrong model.** Every Inventor file stores its finished solid (a Fusion design does
  too). The plugin checks its
  rebuilt history against that solid; when the two differ, you get the exact solid (with the
  parameters and sketches) instead.
- **Nothing lost in silence.** An import report lists whatever could not be carried over.

## Install

1. Download `autodesk-import.zip` from the [latest release](https://github.com/patrickiel/solidcraft-autodesk-import/releases/latest).
2. In SolidCraft: **Preferences › Plugins › Install plugin…**, choose the zip, allow the
   permission it asks for (it reads the files in the folder of the file you open).
3. **File › Open** an `.ipt` or `.iam` file.

Options, the iProperties mapping, importing a whole folder at once and the full list of what is
supported: [user guide](docs/GUIDE.md).

## How well it works

Every change is measured on more than 25,000 real Inventor files. Fusion designs have a
measurement of their own, on real designs. The latest run
([all runs](docs/RESULTS.md)):

<p align="center">
  <img src="docs/img/status.svg" alt="Latest test run: share of real Inventor parts, Inventor assemblies and Fusion designs that open correctly" width="760">
</p>

Against other Inventor readers: over 3× more parts open with editable history than with the next
best, and 99.5 % with the exact shape. Fusion designs are not compared with other readers yet.

<p align="center">
  <img src="docs/img/compare.svg" alt="Inventor parts compared with other Inventor readers on all 17,716 parts of the test corpus, checked 28 November 2026. Editable history: Autodesk Import 0.1.0 64 %, Dutchman Convert 0.3.0 19 %, cadmpeg 0.6.12 and inventor-kit 0.11.4 none. Exact shape: 99.5 %, 97.2 %, 97.7 %, 23.2 %. Fusion designs: no comparison yet, measured once designs open." width="760">
</p>

## Roadmap

<!-- roadmap: written by tools/progress.py from docs/roadmap.json -->
<p align="center">
  <a href="docs/ROADMAP.md"><img src="docs/img/roadmap.svg" alt="Roadmap: 1 Inventor parts: done; 2 Inventor assemblies: done; 3 Release pipeline: done; 4 Fusion designs: 7 of 8 steps; 5 Inventor parts: more exact history: 2 of 7 steps; 6 Inventor parts: more features: next; 7 Inventor assemblies: linked parts: later; 8 Inventor drawings: later" width="760"></a>
</p>

Every milestone with its steps: [detailed roadmap](docs/ROADMAP.md).
<!-- /roadmap -->

## Support

The missing pieces (sweeps, lofts, sheet metal, drawings) take many more hours of agent work,
and that work costs money. If your designs live in Inventor files, your support on Ko-fi pays
for the next milestone:

<p align="center">
  <a href="https://ko-fi.com/patrickiel"><img src="https://ko-fi.com/img/githubbutton_sm.svg" alt="Support this project on Ko-fi" height="36"></a>
</p>

A part that does not import well, sent through an [issue](CONTRIBUTING.md), shows the agents
what to fix next.

## How it is made

The file formats of Inventor and Fusion are closed and undocumented. This project decodes them
from the bytes of sample files, with no Autodesk software installed and no Autodesk code or SDK.
Autonomous AI agents study the files, write down what they find in a format description
([Inventor](docs/inventor/FORMAT.md), [Fusion](docs/fusion/FORMAT.md)), and build the importer
from it.

## More

[User guide](docs/GUIDE.md) · [Test results](docs/RESULTS.md) · [Development](docs/DEVELOPMENT.md) ·
[Contributing](CONTRIBUTING.md) · [Provenance](docs/PROVENANCE.md)

Code, tools and tests: [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option. The
documents in `docs/`: [CC-BY-4.0](docs/LICENSE.md). The test parts in `tests/fixtures/nist/` are
NIST's, in the public domain ([details](tests/fixtures/nist/README.md)). Copyright (c) 2026
Patrick Demichiel.

Not affiliated with or endorsed by Autodesk. Autodesk, Inventor and Fusion are trademarks of Autodesk, Inc.
