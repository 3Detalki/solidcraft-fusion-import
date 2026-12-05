<p align="center">
  <img src="docs/img/icon.svg" alt="Autodesk Import icon: a blue 3D letter A" width="128">
</p>

<h1 align="center">Autodesk Import for SolidCraft</h1>

<p align="center">
  Open Autodesk <b><a href="#fusion">Fusion</a></b> and <b><a href="#inventor">Inventor</a></b> files in <a href="https://github.com/tangency-labs/solidcraft">SolidCraft</a>.
</p>

<p align="center">
  <img src="docs/img/systems.svg" alt="Fusion designs (.f3d, .f3z): exact solids and components in place, yes; editable feature history, next step. Inventor parts and assemblies (.ipt, .iam): exact solids, parts in place and editable feature history, yes." width="760">
</p>

Never a wrong model: every file stores its finished solid, and the plugin checks what it builds
against it. Anything it cannot carry over is listed in the import report.

## Install

1. Download `autodesk-import.zip` from the [latest release](https://github.com/patrickiel/solidcraft-autodesk-import/releases/latest).
2. SolidCraft: **Preferences › Plugins › Install plugin…**, choose the zip, allow reading the
   folder of the file you open.
3. **File › Open** the file.

More in the [user guide](docs/GUIDE.md).

## Fusion

Designs open as their exact solids, every component and body in its place. A design of one
component made only of sketches and plain extrudes opens with that history, editable, when it
rebuilds the stored solids exactly; the rest of the timeline is not imported yet.

<p align="center">
  <img src="docs/img/status-fusion.svg" alt="Latest Fusion run: share of real Fusion designs that open correctly through the plugin" width="760">
</p>

Measured on 691 real designs ([all runs](docs/RESULTS.md#fusion-designs-f3d-f3z)).

## Inventor

Parts open with their parameters, sketches and features, ready to edit; assemblies with every
part in its place. When a rebuilt part differs from the solid the file stores, you get that exact
solid instead.

<p align="center">
  <img src="docs/img/status-inventor.svg" alt="Latest Inventor run: share of real Inventor files, parts and assemblies together, that open correctly" width="760">
</p>

Measured on more than 25,000 real parts and assemblies ([all runs](docs/RESULTS.md)). Compared with
other Inventor readers, over 3× more parts open with editable history:

<p align="center">
  <img src="docs/img/compare-inventor.svg" alt="Inventor parts compared with other Inventor readers on all 17,716 parts of the test corpus, checked 28 November 2026. Editable history: Autodesk Import 0.1.0 64 %, Dutchman Convert 0.3.0 19 %, cadmpeg 0.6.12 and inventor-kit 0.11.4 none. Exact shape: 99.5 %, 97.2 %, 97.7 %, 23.2 %." width="760">
</p>

## Roadmap

<!-- roadmap: written by tools/progress.py from docs/roadmap.json -->
<p align="center">
  <a href="docs/ROADMAP.md"><img src="docs/img/roadmap.svg" alt="Roadmap: 1 Inventor parts: done; 2 Inventor assemblies: done; 3 Release pipeline: done; 4 Fusion designs: 7 of 8 steps; 5 Inventor parts: more exact history: 2 of 7 steps; 6 Inventor parts: more features: next; 7 Inventor assemblies: linked parts: later; 8 Inventor drawings: later" width="760"></a>
</p>

Every milestone with its steps: [detailed roadmap](docs/ROADMAP.md).
<!-- /roadmap -->

## Support

The missing pieces (Fusion's timeline; Inventor's sweeps, lofts, sheet metal and drawings) take
many hours of paid agent work. Support on Ko-fi pays for the next milestone:

<p align="center">
  <a href="https://ko-fi.com/patrickiel"><img src="https://ko-fi.com/img/githubbutton_sm.svg" alt="Support this project on Ko-fi" height="36"></a>
</p>

A file that does not import well, sent through an [issue](CONTRIBUTING.md), shows what to fix next.

## How it is made

Both formats are closed and undocumented. AI agents decode them from the bytes of sample files,
with no Autodesk software, code or SDK, write down what they find
([Fusion](docs/fusion/FORMAT.md), [Inventor](docs/inventor/FORMAT.md)) and build the importer from it.

## More

[User guide](docs/GUIDE.md) · [Test results](docs/RESULTS.md) · [Development](docs/DEVELOPMENT.md) ·
[Contributing](CONTRIBUTING.md) · [Provenance](docs/PROVENANCE.md)

Code, tools and tests: [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option. The
documents in `docs/`: [CC-BY-4.0](docs/LICENSE.md). The test parts in `tests/fixtures/nist/` are
NIST's, in the public domain ([details](tests/fixtures/nist/README.md)). Copyright (c) 2026
Patrick Demichiel.

Not affiliated with or endorsed by Autodesk. Autodesk, Fusion and Inventor are trademarks of Autodesk, Inc.
