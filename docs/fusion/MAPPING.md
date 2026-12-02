# Fusion to SolidCraft

The conversion rules for Fusion designs. The goal is Inventor's: the timeline as editable
history when it gives exactly the solids the file stores, otherwise those solids; first the
solids alone. Nothing is imported yet: a rule is written here once
[FORMAT.md](FORMAT.md) holds the bytes it needs. Until then `autodesk2sc` and the plugin refuse
a `.f3d` or `.f3z` by name (`fusion_core::NOT_YET`), and the plugin's manifest does not list the
two extensions (`autodesk_core::System::imports`).

For measuring only: `autodesk2sc FILE --emit step -o DIR` writes, for each design of the file
(one in a `.f3d`, several in a `.f3z`: their files carry the design's number in front), the
closed bodies of each blob that holds bodies of the design as one STEP file (lengths in mm, 10
mm per unit as in Inventor) and names every body that is none. Which blobs and which bodies is
"A design's structure". It is not an import: no design is written, and the bodies are not
placed by their occurrences.

## A design's structure

`fusion_core::structure` reads it from the two streams of the design's segment
([FORMAT.md](FORMAT.md) "The design streams"); `autodesk2sc FILE --structure [-o DIR]` prints
it, a line for each component, occurrence, other design and loss (`structure.json` with `-o`).

- **Components**: every component object, with its name. The root component is the one the
  root occurrence places.
- **Occurrences**: each with what it places (a component of the design, or the root component
  of another design), the component it is placed in (none: the root occurrence), its name
  when it has one of its own, and its transform as a 4x4 matrix by rows in mm (the file's
  translation times 10; the identity when the file flags it). The tree follows from the
  components: an occurrence is stored once, not for each path.
- **Other designs** (a `.f3z`): the design an occurrence places is looked up among the
  members of the archive by its URN ([FORMAT.md](FORMAT.md) "Other designs"); the archive's
  root design is the one `Manifest.json` names.
- **Bodies** (`fusion_core::design_blobs`): for each component the bodies its blob with a
  history (`.smbh`) lists when it has one, else those its `.smb` lists; the blobs are those
  of the asset folder the design's segment lies in. A body a blob holds and no component
  lists is not a body of the design: it is not read and not counted as left out. In a
  `.smbh` a listed key is the body's identifier, in a `.smb` the keys count the blob's last
  bodies. A body lies where the blob's current model has it; no motion is applied to it.
  The box and the matrix its body object keeps are read (`Structure::boxes`, `box` in
  `structure.json`) and used for nothing: the matrix is a motion the blob's body already
  has, and the box is that of the moved body for one `.smbh` body in seven, so it is no
  check of a body's place ([FORMAT.md](FORMAT.md) "Bodies").

Losses, each with a count (`structure::Loss`); nothing of them is left out in silence:

| Code | What |
|---|---|
| `structure-unread` | no design segment in an active `FusionAssetName` folder, or its streams are not read: no structure |
| `bodies-not-chosen` | the structure, a blob object or a blob's component is not read: the bodies are every body of the blobs with a history when the design has any, else of all its blobs (of every folder) |
| `blob-object-unread`, `blob-without-component` | why the bodies are not chosen |
| `blob-missing` | a blob that lists bodies of a component is not in the file (the check: a blob that cannot be read) |
| `blob-unnamed` | a blob of the design's folder that no component names: left out |
| `component-unnamed` | the name is not found; the component is kept |
| `occurrence-unread` | the occurrence is left out (most: the older forms of a reference into another design) |
| `occurrence-parent-unknown` | the component it is placed in is not found: left out |
| `occurrence-unlisted` | kept and marked: the list of the component it is placed in does not name it, so whether it is in the design the user sees is open |
| `occurrence-several-components` | it refers to several components: the last is taken |
| `other-design-unknown`, `other-design-unresolved` | the design an occurrence places is not in the stream's list, or not found in the file (every such occurrence of a lone `.f3d`) |
| `root-occurrence` | the design has not exactly one root occurrence |
| `listed body is not in the blob` | a reason of the check: the blob has no body for a listed key |

## Checking a design

`autodesk2sc FILE --check -o DIR` (`fusion_core::check`; `tools/check_fusion.py` runs it on the
corpus, design by design, a `.f3z` unpacked once with `autodesk2sc FILE.f3z --designs`). For each
blob that holds bodies of the design ("A design's structure") the closed bodies among those the
design lists are written as STEP and SolidCraft measures
the STEP; its reading is the reference only when it is what was written, by the rule Inventor's
stored solid is held to (`autodesk_core::measure::unusable`: closed, the same number of bodies,
no face left out, none turned over). The design's verdict is its worst blob's:

- **SOLIDS**: every solid body is carried over and read as written.
- **INCOMPLETE**: what is carried over is read as written; the reader left solid bodies out
  (its reasons are the design's). A body whose every reason says it is no solid body (`solid
  body is not closed`, `wire`, `shell without face`, `body without lump`: a surface, a sketch's
  wire, an empty body) is left out and counted, and does not make the design incomplete. That
  such a body is never a solid the reader failed to close is assumed, not shown. A listed body
  the blob does not hold makes it incomplete.
- **NO REFERENCE**: SolidCraft does not read a blob's solids as written, or a blob cannot be
  read at all.
- **NO SOLID**: no blob, or no solid body in any.

The losses of the choice are in the design's row of `fusion.report.json` (`losses`) and counted
in the run's report ("What the choice of the bodies lost"); they do not change the verdict.

SOLIDS says the exact solids are there to import. It does not say they are the bodies the user
sees (hidden bodies, components no occurrence places: [FORMAT.md](FORMAT.md) "Open questions"),
and no volume from Fusion itself stands behind them: the reader is the one validated on
Inventor's parts, and SolidCraft's reading is the second look.

The rules that hold for every system (the reference is the solid stored in the file, nothing is
dropped silently, the design SolidCraft gets) are in `CLAUDE.md` and
[the Inventor mapping](../inventor/MAPPING.md); what Fusion shares with them moves to a shared
doc when its first rule is written.
