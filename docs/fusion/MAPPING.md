# Fusion to SolidCraft

## Native sketch rules

For stream-8 sketch v18, decode the explicit constraint and dimension lists.
Keep source point identity, source fixed points and construction lines. A graph
of v2 lines and v0 circles/arcs is transferred only when every listed rule and
every dimension is decoded with operands owned by that sketch. Supported rules
are coincidence, midpoint, horizontal/vertical, parallel/perpendicular, tangent,
equal and concentric; lengths/diameters bind their original source parameter.
Validate initial dimension values against exact source geometry. Unknown graphs
retain the fixed-geometry route and report why; no inferred constraint is added.
Arc centre/start/end references retain source point identities and orientation.
Extrusion profile picks use the source outer boundary's curve identities, so a
dimension edit can move the profile without leaving a fixed pick point behind.
For one complete outer loop without holes, a helper sketch projects only its
source curves, on the source sketch's same live plane. Its whole closed profile
is extruded; unrelated curves of the original sketch cannot subdivide that pick.
For partial source curves, prove in the analytic planar arrangement that every
bounded region of the projected curve subset lies inside the source outline,
with no unresolved slivers. Extra regions or holes refuse that projection.
Fixed sketches retain their
verified point picks; their geometry does not move with dimension expressions.
For divided outlines, retain the source's explicit constituent regions. Their
outer loops become native sided-curve selections. Determine left/right from the
source loop's signed area and traversal, and inside/outside of arcs from their
source orientation; no fixed pick or native fallback-union warning is needed.
Ambiguous boundaries fail native evaluation and keep the exact solid.
Source reference-dimension layouts remain open.
Planar sketch supports decoded by the source's `0x21` face selection bind to an
earlier body in the same component. Preserve the sketch's original in-plane
origin and axes, but attach its plane to the unique native supporting face.
The projected boundary helpers copy that live plane. Missing, external or
ambiguous supports retain the saved plane with a named loss.

The conversion rules for Fusion designs. The goal is Inventor's: the timeline as editable
history when it gives exactly the solids the file stores, otherwise those solids; first the
solids alone. In force: the command line writes a file as a design of its exact solids
("Writing a design"), the plugin opens a `.f3d` or `.f3z` as the same design
("The plugin's loop"), and the check opens both ("Checking the opened design",
"Checking the plugin"). A component whose design's timeline holds only sketches and
one-side distance extrudes comes in as that history when it gives the solids stored for it
("History"); every other component as its exact solids. A rule is written here once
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
`bodies_placed`, their `solids` and `solids_placed` (a body of several separate pieces is one
body in Fusion and a body for each piece in SolidCraft: `solids_placed` is the number of
bodies the opened design shows; `Schematic practice v1.f3d`: a copper layer of 8 pieces),
`not_solids`, `left_out` by code for the dropped items, `removed` by code
for what the timeline removed, `bodies_refused` and
`bodies_not_confirmed` by reason, `step_bytes`), `parts` (each body written: component,
blob, key, record, feature, `step`, solids, faces, tolerance, `alone`: SolidCraft's measure
of it alone), `bodies_left_out`, `instances` (each body placement as Inventor's report has
it: the path of occurrence names, the body, rotation by rows and translation in mm composed
down the tree), `loss`, `document` (file, bytes), `check`, `rebuild`.

Nothing is left out for size on the command line (a design over SolidCraft's 256 MiB open
limit is written as it is and named, `design-over-open-limit`; the command line's own
opening then ends with SolidCraft's refusal). The bodies' measures alone run one after the
other.

## The plugin's loop

`fusion_core::selfcheck::import`, the same code in the plugin
(`crates/autodesk-plugin/src/fusion.rs`: SolidCraft is the host's `evaluate`) and in
`autodesk2sc FILE.f3d|.f3z --as-plugin` (`solidcraft-cli` in its place;
`NAME.plugin.json` is the loss report the user would see). The design is the one
"Writing a design" describes, with the same losses; what differs is how SolidCraft is asked.
The plugin sets itself no limit of fuel, time or memory (owner, 2026-12-04): SolidCraft sets
an importer none but 4096 MiB of memory, and no body is left out for its size or its work.
The manifest's `runtime.limits` stay as they are: SolidCraft does not enforce them for an
importer, and other values add an approval step or fail `plugin check`.

1. **The file.** One read; nothing beside it (a `.f3z` holds its member designs, so no
   `input_folder` call is made). Only a file of 4096 MiB or more is refused for its
   size, with a message that says a plugin's memory ends there (`beyond_memory` in the
   plugin: it holds the file whole, and a 32-bit address reaches no further); below that,
   a design whose unpacked streams and STEP texts do not fit ends the import with
   SolidCraft's message, not ours (a design's two streams are unpacked whole to read the
   structure: `Panther.f3d`, 95 MB, has a `BulkStream.dat` of 0.5 MB that unpacks to
   75 MB). A design that refers to
   designs outside the file loses them by name, as on the command line.
2. **Reading** (`import::read_file`).
   The file's bytes are given up to the reader: a `.f3z` is freed once its member designs
   are unpacked, a design once its bodies are read. The solid blobs are unpacked one at a
   time and one body's model is held at a time; only the STEP texts stay.
3. **The check** (`selfcheck::check`). SolidCraft is asked once for many bodies: they are
   staged together as a flat design of import features, each body's STEP under a product
   name of its own (`body-K`, set in the text's header; SolidCraft names an imported body
   after the product and nothing else ties a body to its feature), and the design's features
   (`document.inspect`: the import's warning) and bodies (`inspect.measure`) are read. Each
   body is judged as on the command line (`selfcheck::confirmed`: `measure::unusable` and a
   volume); one that fails is left out as `body-not-confirmed`. A staged design holds at
   most 32 MiB of STEP and 500 bodies (`Batch::DESIGN`: SolidCraft's answer for them is held
   whole); a larger design is checked in several, every body in one of them.
4. **When SolidCraft does not answer.** A staged design that fails is staged again in
   halves; before the first answer the smallest body goes alone first. A body whose design
   fails alone while others answer is left out as `body-not-confirmed`. When no design was
   answered at all (two bodies alone, or `evaluate` not there), nothing is left out for it:
   the design is handed over with every body read, and the report's first item says that
   they are unchecked (`solids-unchecked`).
5. **The history** ("History"): each component whose history was read is staged alone,
   its features in place of the import features, and compared with its bodies of step 3;
   then the whole design with the histories that passed is staged once.
6. **The design** is written as on the command line and handed to the host in pieces.

**The loss report** (`selfcheck::told`), in Inventor's style: the summary (bodies, places,
and in brackets the solids when bodies of several pieces make them more: the number of
bodies SolidCraft shows; components, occurrences placed; whether SolidCraft confirmed them; how much is left out);
then the items: `solids-unchecked` first when it holds; `exact-solids` (what was imported,
and why the timeline's features are not: the reason of "History"), or in its place
`history-checked` with one item for each loss of the history; one item for each loss code
with its count and reasons; and one item, no loss, for what the timeline removed (`removed-by-timeline`).
`details` holds the totals, every loss, `history` (the outcome and its reason, as in the
command line's report), `check` (designs staged, bytes, the outcome),
`memory_mib` (the plugin's memory at its end, read) and the first 200 bodies
left out by name.

**What a large design costs.** Nothing ends the import but the user's Cancel, and a design
staged for the check cannot be interrupted. `PrintNC-V3.0.f3d` (30 MB, 632 bodies) took
171 s and SolidCraft 12.5 GB; `2602e-worlds-robot.f3z` (135 MB) was not finished after 20
minutes.

**Options.** The manifest has an importer entry for each system; Fusion's (`open-fusion`)
asks for `content` (Inventor's field without `exact`: `checked`, the default, gives the
history only when it gives the stored solids; `history` gives a history that was read all
the same, said in the report's first item `history-kept`, or `history-unchecked` when
SolidCraft was not asked) and `status_colors` ("Colours by import result"). `file_properties`
does not apply (a design's properties are not decoded). `autodesk2sc --keep-history` is
`content` = `history`.

**Colours by import result** (`status_colors`, off by default; `fusion_core::status_colors`):
each component in the design that holds or lost a solid body gets an appearance, written as
Inventor's (`autodesk_core::design::color_components`), in Inventor's colours: green
`Fusion import: solids confirmed` (every solid body of it written, the check confirmed them),
yellow `Fusion import: solids not checked` (every one written, `solids-unchecked`), red
`Fusion import: solids left out` (one or more of its solid bodies left out by the reader
or the check: `Read::short` and the bodies left out). Surfaces and wires
(`body-no-solid`) and what the timeline removed do not count. The report's item
`status-colors` (info, after `exact-solids`) gives the legend with how many components have
each colour. The command line (`--as-plugin` too) writes no colours.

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
clock, or a process ended by a signal, at every stage of the check, as for Inventor's
assemblies: [the Inventor mapping](../inventor/MAPPING.md) "Checking an assembly"; the bodies'
measures alone are kept, so a second run gets further), **ERROR**. `--only-timeouts` asks the
TIMEOUTs of the first two stages again, and with `--plugin` those of the third. The
report's "What blocks the most designs (opened)" counts files by loss code and by the
bodies' reasons.

### Checking the plugin

`tools/check_fusion.py --plugin` (`--plugin-zip FILE`, default `out/autodesk-import.zip`), a
third stage counted apart (`opened.plugin` in the row): the plugin is installed headless in a
plugins folder of the run's own, each file is imported through it (`file.import`), and every
body of the design SolidCraft then holds is measured where it stands. The bodies are
compared with those the command line places (the second stage's expectations), each used
once, by what a body is and where it stands (`check_assembly.judge`: volume, area, centre of
mass, the box as "bbox only"), never by name: the plugin's design names its bodies as the
command line's only while it places the same ones.

PLUGIN EXACT: every body the command line places, nothing else, and the report names nothing
left out. PLUGIN INCOMPLETE: every body in the design is one the command line places; bodies
are left out and named. PLUGIN UNCHECKED: the same, with `solids-unchecked` as the report's
first item. PLUGIN DIFFERS: a body that is none of the command line's, a body missing that
the report does not name, another number of bodies than the report says (its
`solids_placed`), or
`solids-unchecked` not first. REFUSED: the import ended with a message and no design. NO
REFERENCE: nothing placed though something is left out, or the command line gave no body to
compare with. The report puts the verdicts beside the command line's, says what the import
costs (memory, time, designs staged) and lists each file where the
plugin gives less than the command line, with the loss codes that make the difference. A
recorded run keeps the stage's counts (`plugin` of its row in `docs/results-fusion.json`);
`docs/RESULTS.md` and the progress page show them beside the opened designs', never added.

What it proves: the opened design holds each body the importer read, unchanged, where the
occurrences the reader read place it. It does not prove the reader's transforms or its
choice of bodies and occurrences against Fusion: no export from Fusion stands behind them
([FORMAT.md](FORMAT.md) "Open questions").

## History

`fusion_core::history` reads it, `fusion_core::selfcheck::history` decides, the same code on
both routes. The rule above all is Inventor's: a component is its history only when
SolidCraft builds from it exactly the solids the file stores for it; otherwise it is its
exact solids, and the report says why. Each component with solid bodies is decided alone,
as an Inventor assembly keeps a part's history only when the part alone would keep it.

**When a history is written** (`history::read`, once for each design of the file: the one
of a `.f3d`, each member of a `.f3z`; anything else is a `Refusal` with a code, and the
component stays its solids):

- Features are grouped by their exact owning component, including components of one
  design and members of an archive. Another component's unsupported feature does not
  remove this component's history.
- Every feature of the component is a supported sketch, extrude, chamfer,
  constant-radius fillet, rectangular pattern or offset plane, and one is an extrude
  (`feature-kind` with the kinds named, `no-extrude`, `no-features`, `feature-list`).
- Every sketch is found by its feature and holds only lines, circles and arcs that lie in
  its plane (`sketch-not-found`, `sketch-curve` with the curve's kind, `sketch-3d`). A curve
  without a length is left out (loss `sketch-curves-without-length`).
- Every extrude has the header that is read, operation new body, join or cut, one side or
  a decoded symmetric measure, no
  start offset, a distance, taper 0 and its direction along the sketch's normal
  (`extrude-header`, `extrude-operation`, `extrude-sides`, `extrude-start`, `extrude-extent`,
  `extrude-taper`, `extrude-direction`).
- Its profile is pieces of curves of one sketch that was read, every loop closes, and the
  loops give regions, or one exactly identified planar input face (`profile-faces`, `profile-sketch`, `profile-curve`, `profile-pieces`,
  `profile-open`, `profile-regions`).

**What is written**

- **Parameter** → a SolidCraft parameter: the user parameters, then the distance of each
  extrude. The expression as typed when it is made only of numbers with a unit SolidCraft
  reads as Fusion does (`mm`, `cm`, `m`, `in`, `ft`, `deg`, or none), names of parameters
  written, `+ - * /` and brackets; otherwise the stored value (cm × 10 = mm, radians as
  degrees) and the loss `parameter-value`. Each parameter is written after those its
  expression names. Not written, each a loss: a `Text` parameter (`parameter-text`), a unit
  that is neither a length nor an angle (`parameter-unit`), a name that is not letters,
  digits and `_`, stands for a unit or function, or is taken (`parameter-name`), a parameter
  object of a layout not read (`parameters-unread`), and the parameters of sketch
  dimensions and taper angles (`parameters-of-sketches`: nothing written follows them).
- **Sketch** → a sketch feature on the plane of its placement matrix (`origin`, `x_dir`,
  `y_dir`, lengths × 10; the identity: the origin's XY), with its lines, circles and arcs
  between points that are all fixed, no constraints or dimensions (loss `sketch-fixed`).
- **Extrude** → an extrude of its sketch: the profile as one point inside each region
  (the regions of the profile's loops, FORMAT.md "Profile", found by
  `autodesk_core::regions`; a point inside the outer loop and outside every hole), the
  distance as the parameter's name (`-name` for a negative value, a length in mm when the
  parameter is not written), `total_distance`, the direction `positive` when the header's
  direction times the distance's sign is along the sketch's normal, the operation
  `new_body`, `join` or `cut`. Which bodies a join or cut acts on is not read (`9716F783`):
  every body it meets, and the check decides.
- The features stand in place of the component's import features, in that component,
  under the names Fusion shows (made unique in the component). Its occurrences stay where
  they are placed.
- A parameter object used by several components of the same source design remains one
  SolidCraft parameter: all their feature inputs and dependent expressions name it. Sharing
  requires the same source design, object id and decoded definition. Parameters from
  different member designs of an F3Z remain independent even when their names, ids and
  values coincide. An independent parameter whose name is already used gets `_2`, `_3`,
  ... in its definition and all references (loss `parameter-renamed`).
- Equal-distance chamfer edge sets become native chamfer features, in source order,
  each using its own source `Distance` parameter. Edge picks are read from the selected
  tracked line/circular arc in the F3D, or from its exact FPM selection marker in the
  component's BREP history. A face selection supplies the edges of that input face;
  periodic seams used twice by the same face are not boundary edges. Other distance
  modes, ambiguous markers and unknown layouts refuse that component's history. Tangent-chain expansion
  is disabled: the source selection is already explicit. Reconstruction still has to
  pass the same stored-solid and placed-assembly checks as an extrude history.
  Before blending, the plugin stages the preceding native operations and queries
  `model.edges`. Analytic source curves must be covered exactly once by the native
  edge intervals, including periodic splits. The feature stores native interior
  picks and persistent names with relocated feature ids. A missing or ambiguous
  match refuses the history rather than using the nearest edge at a source vertex.
  Before the assembly check the bindings are repeated using the final component
  and feature ids: native split-face tie numbers can change after renumbering.
  Histories reference only their own earlier operations and are written before
  unrelated import features. In SolidCraft 0.57, naming depth is the maximum
  over all preceding bodies plus one, including independent imports; building
  those imports first can exhaust the host's depth limit before a later native
  component is built. The final mixed document, with its actual placements and
  fallback imports, must still pass the complete assembly check below.
  On later edits SolidCraft can report recovery by geometry when its own split-face
  names change; this warning is not suppressed by the importer.
- Rectangular feature patterns reference already decoded operations by source object
  id. Native Count+Spacing accepts signed spacing; Fusion extent D and count N use
  spacing `D / max(N - 1, 1)`, so both source parameters remain live, including at
  count 1, zero distance and sign changes. Two explicit directions, or the documented
  nonvertical default, are supported. Body patterns use explicit source body records
  and native body names pinned on the earlier single-body new-body extrude.
  Copies remain separate bodies, with live quantities and distances. Non-default flags and unknown input
  operations refuse the component rather than patterning its finished body.
- Component creation/placement features do not add modelling operations to a part:
  the assembly reader has already restored their components and occurrences. Their
  source timeline records remain archived and the absent chronological assembly-edit
  operation is reported as `timeline-assembly-features`.
- Distance extrudes of a whole planar face create an associative support sketch,
  not a fixed copy of the saved face outline. Source aliases identify the input
  face in its body's history. Before each native replay the complete source
  boundary must match one native face, whose persistent name drives both the
  sketch plane and its projected face link. The extrusion uses `linked_faces`
  and explicitly targets that source body for join/cut. Unknown curves, multiple
  source faces or ambiguous native boundaries refuse the component.
- Offset construction planes on an identified origin plane retain their offset
  parameter. The selected frame and offset must reproduce the saved placement.
  Sketches selecting the plane's exact geometry id are rebased into its 2D frame
  and reference the native construction feature. Changing its offset therefore
  moves the sketches and their extrudes. Unknown plane definitions refuse the
  component; a fixed saved matrix is not substituted for the plane's operation.
- Constant-radius fillet sets retain their radius expressions and exact source
  edge/body identities. Bind the full source curves against the native prefix;
  seam-split native edges each receive that set's radius. Emit all active sets
  as one native constant-radius fillet with `edge_radii`, exact fit, mitred
  corners and only the explicitly selected edges. A native edge selected with
  different radius expressions is ambiguous and refuses the component. Unknown
  set flags, non-unit tangency weight or unread edge geometry also refuse it.
  Automatic tangent-chain expansion and other fillet styles are not reconstructed.
- Orthogonal convex corners shared by multiple equal-distance chamfer sets retain
  Fusion's triangular corner face when the saved B-rep explicitly proves it.
  Attach three support sketches to exact original named vertices before the sets;
  their point coordinates follow the three set parameters. After the sets, cut
  only the corner beyond the plane of these points, using a live enclosing profile.
  Later sets bind the analytically shortened original lines at these proven
  corners. Native and source bounding corners, incident edges, and final triangles
  must agree; other corner types keep the usual refusal and stored-solid check.
- Exact native edge names join their distinct incident face names. A periodic
  seam with one incident face is named by that face alone (including a pattern
  suffix); it is not a profile boundary. Repeated native edge pieces append
  `~N` to the whole edge name, while face fragments use `#N`. Strip only the
  edge-piece suffix when reading adjacency, and retain the full edge name for
  persistent references. An unparsed name that is not a known single-face seam
  remains an error.
- One-sided To Object extrudes support one planar target on an identified earlier
  body of the same component. Keep its signed Side1Offset expression in
  `to_offset`, the native persistent target name in `face_names`, and a native
  interior pick in `extent.to`. Re-find the target on the native prefix by the
  unique oriented supporting plane in that exact body; later cuts may change
  the saved target's trim without changing the terminating plane. Reject several
  coplanar candidates. Cross-component targets need an assembly dependency and
  are refused; the saved target point is never converted to a fixed depth.

Two-distance edge chamfers retain both independent source parameter expressions,
even when their current evaluated values are equal. Read the source flip and
chain flags. Restore the marked input edge, require its reciprocal manifold
coedges, and put the unopposed coedge's support first (opposed when flipped).
For every matched native edge piece, match both incident source supports to the
native adjacent faces. Planes need the same oriented supporting plane; circular
cylinders need the same axis and radius. Evaluate the source outward normals at
the native analytic edge midpoint and choose native `flip` so distance one lies
on the source first support. Native +/-Z leans must differ by more than 1e-9.
All edges of one atomic set must agree on the native flip; tied leans, other
surfaces, face selections and conflicting orientations are explicit refusals.
Do not try dimensions or choose a flip by matching the final solid, and do not
collapse an initially equal two-distance set into an equal-distance feature.
Equal-set trihedral helper cuts are not applied to independent setbacks. The
usual complete stored-solid and assembly checks still decide whether to use the
history. A newly encountered later unsupported feature still rejects that
component's whole timeline.

**When the history is the component** (`selfcheck::history`; for each component with solid
bodies the first that fails is its reason in the report):

1. The history of its design was read (the reader's code above).
2. Every stored solid body of the component was carried over and measured by SolidCraft,
   and there is one (`solids-left-out`, `solids-not-checked`, `no-solid`): without them
   there is nothing to check against.
3. SolidCraft opens the history alone, as a design of that one component at the origin
   (`history-not-checked`: not asked or no answer), and builds every feature without an
   error or warning (`history-rebuild`).
4. Each parameter has the file's value in SolidCraft (`history-parameter`).
5. The bodies are the stored ones: as many, and each stored body equal to one built body in
   volume and area (1e-5 relative), bounding box and centre of mass (0.001 mm)
   (`history-differs`, with what differs).

Then the whole design, including the exact-solid imports of unsupported components,
is opened: every feature builds, and every confirmed stored body
stands at each placement of its component (volume and area 1e-5 relative, the centre of
mass moved by the placement within 0.001 mm). A failed native feature whose id
uniquely identifies a component rejects that component only; remaining histories are
rebound and checked again. When a failure cannot be attributed, every component keeps its
solids (`history-rebuild`, or `history-differs` with what `placed bodies`); without an
answer `history-not-checked`.

The already-confirmed exact-solid imports may retain healing notices (for
example added periodic seam edges). Such import warnings do not reject a native
history; import errors, native errors or warnings and parameter errors still do.

The report (`history` in `NAME.report.json` and in the plugin's `details`): `outcome`
(`history`: every component with solid bodies holds its own; `partly`: some do; `solids`),
`checked`, the `reason`, `what` and `message` of the first component that keeps its
solids, the sums of features, sketches, extrudes and parameters, the losses, the bodies
built and stored, `components` (each component with solid bodies: its name, outcome,
reason and counts), `components_history`, `components_solids` and
`timelines_without_solid` (components without a solid body whose design holds features:
nothing of them is written). The plugin's report names the components that keep their
solids, by reason (`exact-solids`). The command line writes `NAME.history.json` beside
`NAME.document.json` (always the exact solids, which the check's second stage opens) and
builds `NAME.sc` from the history when any component holds one. `tools/check_fusion.py`
counts the files that come in as checked history, those with the history of some
components and the components themselves, and lists the reasons of the others ("What
blocks the most designs (history)"); it changes no verdict.

**Not written yet** (FORMAT.md "The history" holds the bytes or the open question):
two different sides, cross-component/nonplanar To Object targets or through all, a start offset, a taper,
the operation `a` = 3, nonplanar or multiple-face profiles, mixed sketch/face profiles,
remaining sketch constraints and dimension variants, external pinned-point dependencies,
splines, ellipses and points of class version 10,
other feature kinds and cross-component feature dependencies.

For a decoded `8C780195` mode `0x4000` dimension whose original operands
are one owned sketch point and one owned straight line, the native rule is
`point_line_distance {p,l,value,param}`. Operand order is immaterial; identities
are retained, not replaced by nearby endpoints. Validate the source value in mm
against `abs(cross(b-a,p-a))/length(b-a)` and refuse a degenerate line or a
disagreement. The native distance is unsigned; the saved point selects its side.
This reads the local dimension, not the external dependency of a pinned endpoint.
Such endpoint states remain explicit losses until their body associations are read.
For two straight-line operands, use an original endpoint of the second line
with the same point/line distance only when parallelism follows from the decoded
parallel/perpendicular and horizontal/vertical constraints (including their
transitive closure), or pinned endpoints hold an axis-aligned line. Do not add
a parallel constraint based only on saved coordinates. If the graph does not
prove parallelism, retain the fixed sketch and name the refusal.

The rules that hold for every system (the reference is the solid stored in the file, nothing is
dropped silently, the design SolidCraft gets) are in `CLAUDE.md` and
[the Inventor mapping](../inventor/MAPPING.md); what Fusion shares with them moves to a shared
doc when its first rule is written.
