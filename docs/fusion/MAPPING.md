# Fusion to SolidCraft

The conversion rules for Fusion designs. The goal is Inventor's: the timeline as editable
history when it gives exactly the solids the file stores, otherwise those solids; first the
solids alone. In force: the command line writes a file as a design of its exact solids
("Writing a design"), and the check opens that design ("Checking the opened design"). The
plugin refuses a `.f3d` or `.f3z` by name (`fusion_core::NOT_YET`) and its manifest does not
list the two extensions (`autodesk_core::System::imports`), until a design opened through it
is checked the same way. No history is read: a rule is written here once
[FORMAT.md](FORMAT.md) holds the bytes it needs.

For measuring only: `autodesk2sc FILE --emit step -o DIR` writes, for each design of the file
(one in a `.f3d`, several in a `.f3z`: their files carry the design's number in front), the
closed bodies of each blob that holds bodies of the design as one STEP file (lengths in mm, 10
mm per unit as in Inventor) and names every body that is none. Which blobs and which bodies is
"A design's structure". It is not the import: the bodies of a blob are one file, and they are
not placed by their occurrences.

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
- **Which occurrences are in the design**: those the list of their parent component names.
  One it does not name was removed by the timeline and is not in the design; the reader
  says so (`removed`) when the timeline's items prove it ([FORMAT.md](FORMAT.md) "The
  timeline": no creation item of the occurrence that a timeline lists with clear flags is
  left after the Removes and put-backs that count). Unlisted and not proven so, it is
  `listed` false alone: 4 of 874 in the corpus.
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
| `occurrence-removed` | no loss: the list of the component it is placed in does not name it and the timeline removed it; kept and marked |
| `occurrence-unlisted` | kept and marked: its parent's list does not name it and the timeline does not say that it was removed (or a timeline is not read) |
| `occurrence-several-components` | it refers to several components: the last is taken |
| `other-design-unknown`, `other-design-unresolved` | the design an occurrence places is not in the stream's list, or not found in the file (every such occurrence of a lone `.f3d`) |
| `root-occurrence` | the design has not exactly one root occurrence |
| `listed body is not in the blob` | a reason of the check: the blob has no body for a listed key |

## Writing a design

`autodesk2sc FILE.f3d|.f3z -o DIR [--no-run | --check-only] [--cache DIR]`
(`fusion_core::import`: `plan` makes the tree from the structures, `read` adds the bodies,
`Read::write` the document and the report through `autodesk_core::design::write`). Written:
`NAME.document.json`, one STEP file for each body, `NAME.report.json`, and `NAME.sc` when
SolidCraft opens the design.

- **The design** is the file's one design, or of a `.f3z` the design its `Manifest.json`
  names, with the member designs its occurrences place, as deep as they nest. A member
  nothing places is not read (`design-not-placed`, info).
- **Components**: one for each component object that a placed occurrence reaches from the
  root component, named as the file names it (`Component` without a name); the root
  component is the design's own, placed once at the identity, grounded. A member design's
  root component is the component its occurrence in the other design places.
- **Bodies**: for each placed component the bodies "A design's structure" gives it, each
  read on its own (`fusion_core::bodies_of`) and written as one STEP file (10 mm per unit)
  and one import feature of its component, named after the component (a body's own name is
  not read; SolidCraft numbers equal names: `Cube`, `Cube (2)`). A body is where its blob
  has it.
- **What the timeline removed is not in the design and is no loss** (owner's rule: nothing
  lost in silence, so it is counted, as `info`, and the report's `totals.removed` has it by
  code): an occurrence the reader marks `removed`; and what only such occurrences would
  place from the design's own component: components that hold bodies
  (`component-removed`), their bodies (`body-removed`) and the listed occurrences inside
  them (`occurrence-removed-with-component`). A component that would not be reached even
  with the removed occurrences placed stays a loss.
- **Occurrences**: one for each occurrence of a placed design that its parent's list names,
  in the component it is placed in, with its transform (by rows in the file, mm; the
  shared writer turns it into SolidCraft's and makes the rotation exactly orthonormal).
  Its name is its own, or `COMPONENT:N` with N counting the occurrences of that component
  in the file's order (the browser's number is not read). All of them are held by one rigid
  group, as in an Inventor assembly.
- **Whether SolidCraft reads a body as written** cannot be decided by the reader, and a
  body it reads otherwise would be a wrong model. So the caller has SolidCraft measure each
  body's STEP alone and leaves out, by name (`Read::leave_out`), what
  `autodesk_core::measure::unusable` refuses, what has no volume and what SolidCraft does
  not import (`body-not-confirmed`, with its reasons). The command line does that unless
  `--no-run` (the report's `check.outcome` is then `not asked`); `--check-only` stops before
  `NAME.sc`. The answers are kept with `--cache` (`eval timed`: the reply and its seconds).
  The plugin will do the same through `evaluate`.
- **A design whose components and bodies are not read** (no design segment, a blob object
  not read, not one root occurrence) is one component with every solid `design_blobs`
  chooses for the whole design, each where its blob has it, and no occurrence
  (`structure-unread`, `bodies-not-chosen` or `root-occurrence`; `occurrence-not-placed`).
  It is never DESIGN EXACT: a body of a placed component may stand elsewhere in Fusion. A
  member design in that state is not placed (`other-design-unread`).

Left out, each a loss item with its count (`import::Loss`; `dropped` makes the design
incomplete, `info` and `degraded` do not):

| Code | What |
|---|---|
| the structure's codes | "A design's structure"; an `occurrence-unlisted` occurrence is **not placed** and a loss: nothing proves that it was removed, and a body too many is a wrong model. `occurrence-removed`, `blob-unnamed`, `component-unnamed`: info |
| `occurrence-no-component`, `occurrence-parent-unknown` | the component an occurrence places or stands in is not found |
| `other-design-unread` | an occurrence of a member design whose components and bodies are not read |
| `component-not-placed`, `body-not-placed`, `occurrence-not-reached` | components that hold bodies and that no placed occurrence reaches, their bodies and the occurrences inside them, unless the timeline removed them (`component-removed`, `body-removed`, `occurrence-removed-with-component`: info); `component-without-body-not-placed`: info |
| `root-occurrence-moved` | degraded: a root occurrence with a transform of its own, not applied |
| `body-not-read`, `blob-unread`, `body-not-in-blob`, `blob-missing` | solid bodies the reader does not carry over (its reasons: the report's `totals.bodies_refused`), listed bodies a blob does not hold, a blob that is missing |
| `body-no-solid` | info: surfaces, wires, empty bodies ("Checking a design") |
| `body-not-confirmed` | SolidCraft does not read the body's STEP as written (`totals.bodies_not_confirmed`) |
| `design-over-open-limit` | degraded: the design is written whole and is larger than SolidCraft opens by default (256 MiB, `design::OPEN_LIMIT_BYTES`); the item says where the user raises the limit. Named by the command line, which knows the size written |
| the writer's | `occurrence-not-rigid` (a mirrored or scaled occurrence: SolidCraft refuses the transform), `occurrence-inside-itself`, `occurrence-over-placements`, `occurrence-no-component`, with the components and bodies only they place |

**The report**: `root` (the root design's name in the file), `totals` (`designs` placed,
`components`, `occurrences` in the placed designs and `placed`, `bodies` written and
`bodies_placed`, `not_solids`, `left_out` by code for the dropped items, `removed` by code
for what the timeline removed, `bodies_refused` and
`bodies_not_confirmed` by reason, `step_bytes`), `parts` (each body written: component,
blob, key, record, feature, `step`, solids, faces, tolerance, `alone`: SolidCraft's measure
of it alone), `bodies_left_out`, `instances` (each body placement as Inventor's report has
it: the path of occurrence names, the body, rotation by rows and translation in mm composed
down the tree), `loss`, `document` (file, bytes), `check`, `rebuild`.

Open: the plugin's limits are not reckoned. The import holds the file, every design of a
`.f3z` unpacked, the blobs of one design and every STEP text at once; the report gives
`step_bytes` and `document.bytes`, nothing is left out for size (a design over SolidCraft's
256 MiB open limit is written as it is and named, `design-over-open-limit`; the command line's
own opening then ends with SolidCraft's refusal). The bodies' measures alone run one after the
other.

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
sees (hidden bodies, components the timeline removed: [FORMAT.md](FORMAT.md) "Open questions"),
and no volume from Fusion itself stands behind them: the reader is the one validated on
Inventor's parts, and SolidCraft's reading is the second look.

A blob of which no body is carried over counts as holding no solid body here, whatever the
reader's reasons were (`solid_of` then says `no solid body`): a design whose only refused
bodies are alone in their blobs is SOLIDS (`quadruped-v1-urdf-source.f3d`: four bodies with
`spline-surface (VBL_SURF)`). The second stage reads body by body and names them.

### Checking the opened design

The second stage of `tools/check_fusion.py` (`--no-design` leaves it out), for each file: a
`.f3d`, or a `.f3z` as a whole. Its verdicts are counted by files, apart from the first
stage's, and stand in the row of the file's root design as `opened`. It is Inventor's check
of an assembly ([its mapping](../inventor/MAPPING.md) "Checking an assembly", steps 3 to 5,
with the code of `tools/check_assembly.py`: `expect`, `choose`, `judge`, `Checker`):

1. `autodesk2sc FILE -o DIR --check-only` writes the design; each body was measured alone by
   the importer and is in the design only when SolidCraft reads it as written.
2. The expectation of each placed body (the report's `instances`): volume and area of the
   body alone (relative 1e-6), its centre of mass at R·c + t (1e-3 mm), and the box as "bbox
   only" (1e-3 mm; for a body with spline faces 1e-4 of its diagonal, counted in
   `bodies.box_slack`: Inventor's step 3); within the limits of an approximated solid where the body's `tolerance_mm` is
   above 0. The document's transforms, composed down the tree, must give the report's
   placement for every body (placement only).
3. The design is opened once, headless (`solidcraft-cli run --in`): every body is counted
   by name, and as many placed bodies are measured as the time limit pays for, the cheapest
   first. The answers are kept in `out/cache/BUILD/fusion-designs/`. A design named
   `design-over-open-limit` is not opened: SolidCraft refuses the file for its size, which
   shows nothing right or wrong in it (NO REFERENCE, counted by that code; its placements
   are still compared with the report's).

Verdicts: **DESIGN EXACT** (nothing left out, every body where expected), **DESIGN
INCOMPLETE** (what is placed is right; a `dropped` loss, or placed bodies not compared),
**DESIGN DIFFERS** (a body missing, extra, elsewhere, of another volume or area, or the
design did not open), **NO REFERENCE** (nothing placed although something is left out, or no
body compared: also a design over the open limit), **NO SOLID** (nothing placed, nothing left out), **TIMEOUT** (the wall
clock; the bodies' measures alone are kept, so a second run gets further), **ERROR**. The
report's "What blocks the most designs (opened)" counts files by loss code and by the
bodies' reasons.

What it proves: the opened design holds each body the importer read, unchanged, where the
occurrences the reader read place it. It does not prove the reader's transforms or its
choice of bodies and occurrences against Fusion: no export from Fusion stands behind them
([FORMAT.md](FORMAT.md) "Open questions").

The rules that hold for every system (the reference is the solid stored in the file, nothing is
dropped silently, the design SolidCraft gets) are in `CLAUDE.md` and
[the Inventor mapping](../inventor/MAPPING.md); what Fusion shares with them moves to a shared
doc when its first rule is written.
