<p align="center">
  <img src="docs/img/icon.svg" alt="Autodesk Import icon: a blue 3D letter A" width="128">
</p>

<h1 align="center">Autodesk Import for SolidCraft</h1>

<p align="center">
  A <a href="https://github.com/tangency-labs/solidcraft">SolidCraft</a> plugin that opens the files of two Autodesk CAD systems:<br>
  <b><a href="#fusion">Fusion</a></b> designs as their exact solids, and
  <b><a href="#inventor">Inventor</a></b> parts and assemblies with their editable feature history.
</p>

| System | Files | Opens as | Feature history |
|---|---|---|---|
| [**Fusion**](#fusion) | designs `.f3d`, `.f3z` | exact solids, every component and body in its place | in work |
| [**Inventor**](#inventor) | parts `.ipt`, assemblies `.iam` | editable features, every part in its place | yes, checked against the stored solid |

Both systems, the same promises:

- **Never a wrong model.** Every Fusion and Inventor file stores its finished solid. What the
  plugin builds is checked against it; whatever does not match is replaced by that exact solid.
- **Nothing lost in silence.** An import report lists whatever could not be carried over.

## Install

1. Download `autodesk-import.zip` from the [latest release](https://github.com/patrickiel/solidcraft-autodesk-import/releases/latest).
   One plugin for both systems.
2. In SolidCraft: **Preferences › Plugins › Install plugin…**, choose the zip, allow the
   permission it asks for (it reads the files in the folder of the file you open).
3. **File › Open** an `.f3d`, `.f3z`, `.ipt` or `.iam` file.

Options, the iProperties mapping, importing a whole folder at once and the full list of what is
supported: [user guide](docs/GUIDE.md).

## Fusion

**Designs (`.f3d`, `.f3z`)** open as their exact solids, every component and body in its place.

- Each body is the solid the design stores, read by SolidCraft and confirmed body by body.
- The timeline is not imported yet, so the bodies are not editable features. It is the next step
  of the [roadmap](docs/ROADMAP.md).
- Nothing is left out of a large design for its size; a very large one can take many minutes and
  several GB of memory, and Cancel ends it.

### How well it works

Every change is measured on 691 real Fusion files, through the plugin itself
([all runs](docs/RESULTS.md#fusion-designs-f3d-f3z)):

<p align="center">
  <img src="docs/img/status-fusion.svg" alt="Latest Fusion run: share of real Fusion designs that open correctly through the plugin" width="760">
</p>

Fusion designs are not compared with other readers yet.

## Inventor

**Parts (`.ipt`)** open with their parameters, sketches and features, ready to edit.
**Assemblies (`.iam`)** open with every part in its place.

- The rebuilt history of each part is checked against the solid the file stores. When the two
  differ, you get the exact solid instead, with the parameters and sketches kept.
- Assemblies keep every part fixed where the file places it; the joints that hold there are
  carried over and act once you release a part.
- iProperties become design properties, through a [mapping file](docs/GUIDE.md#which-iproperty-fills-what).

### How well it works

Every change is measured on more than 25,000 real Inventor files, parts and assemblies in one bar
([all runs](docs/RESULTS.md), each kind apart):

<p align="center">
  <img src="docs/img/status-inventor.svg" alt="Latest Inventor run: share of real Inventor files, parts and assemblies together, that open correctly" width="760">
</p>

Against other Inventor readers: over 3× more parts open with editable history than with the next
best, and 99.5 % with the exact shape.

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
many more hours of agent work, and that work costs money. If your designs live in Fusion or
Inventor files, your support on Ko-fi pays for the next milestone:

<p align="center">
  <a href="https://ko-fi.com/patrickiel"><img src="https://ko-fi.com/img/githubbutton_sm.svg" alt="Support this project on Ko-fi" height="36"></a>
</p>

A design or part that does not import well, sent through an [issue](CONTRIBUTING.md), shows the agents
what to fix next.

## How it is made

The file formats of Fusion and Inventor are closed and undocumented. This project decodes them
from the bytes of sample files, with no Autodesk software installed and no Autodesk code or SDK.
Autonomous AI agents study the files, write down what they find in a format description
([Fusion](docs/fusion/FORMAT.md), [Inventor](docs/inventor/FORMAT.md)), and build the importer
from it.

## More

[User guide](docs/GUIDE.md) · [Test results](docs/RESULTS.md) · [Development](docs/DEVELOPMENT.md) ·
[Contributing](CONTRIBUTING.md) · [Provenance](docs/PROVENANCE.md)

Code, tools and tests: [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option. The
documents in `docs/`: [CC-BY-4.0](docs/LICENSE.md). The test parts in `tests/fixtures/nist/` are
NIST's, in the public domain ([details](tests/fixtures/nist/README.md)). Copyright (c) 2026
Patrick Demichiel.

Not affiliated with or endorsed by Autodesk. Autodesk, Fusion and Inventor are trademarks of Autodesk, Inc.
