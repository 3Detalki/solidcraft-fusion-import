# Status

Replaced after every full corpus run. The numbers of every run are in `docs/results.json` and,
for Fusion, `docs/results-fusion.json` (tables: [RESULTS.md](RESULTS.md)), the plan in `docs/roadmap.json` ([ROADMAP.md](ROADMAP.md)), lessons in
[WORKING-NOTES.md](WORKING-NOTES.md); a new task starts from [TASK-BRIEF.md](TASK-BRIEF.md).

Last update: 2026-12-04, run 67 on SolidCraft 0.54.1 (design document `solidcraft/77`), after its
timeout retries. Against run 66 on 0.52.0: 42 parts became exact and 18 no longer; the assemblies
lost 4 exact to time. Fusion: run 5 of its own, 2026-12-04 on 0.54.1, with the plugin stage,
after its timeout retries. Against run 4 on 0.52.0: 14 more designs are solids, 9 more files
open exact, 7 more are exact through the plugin; what SolidCraft did not finish in 300 s is
now TIMEOUT (it was NO REFERENCE or an incomplete design).

## Where it stands

| | Files | Result |
|---|---|---|
| Inventor parts (`.ipt`) | 17716 | 7224 exact, 72 within tolerance, 5135 import only, 3976 differ, 479 no reference, 768 no solid, 1 rebuild failed, 23 timeout, 38 error |
| The plugin would give | | 7288 history, 5123 import only, 3998 exact body, 1214 history unchecked, 30 sketches only, 63 not known |
| Inventor assemblies (`.iam`) | 8304 | 5840 exact, 1324 incomplete, 6 differ, 1034 no reference, 57 timeout, 43 error |

| Fusion designs (`.f3d`, `.f3z`) | 2383 in 691 files | 2155 solids, 37 incomplete, 78 no reference, 97 no solid, 15 timeout, 1 error |
| Fusion files opened as designs | 691 | 525 exact, 132 incomplete, 0 differ, 7 no reference, 7 no solid, 19 timeout, 1 error |
| Fusion files through the plugin | 691 | 514 exact, 133 incomplete, 0 differ, 12 no reference, 7 no solid, 17 refused, 8 timeout |

Fusion run 5 measures the solids the importer reads from each design as SolidCraft reads
them, then each file written as one design on the command line (`autodesk2sc FILE.f3d -o DIR`)
and opened, then what the installed plugin gives for it (`docs/fusion/MAPPING.md` "Writing a
design", "Checking a design", "Checking the plugin"). No file differs on either route. The
plugin refuses 16 files: 9 by the file's size, 6 by the size of the unpacked streams, one
broken archive. The 17th REFUSED is none: `PrintNC-V3.0.f3d` (30 MB, 632 bodies) imports
through the plugin in 171 s when SolidCraft may take 12.5 GB (measured alone); in the run its
process was ended at the memory cap. On 0.52.0 the same import fitted beside three others.
That run's plugin still limited itself (fuel, memory, time). Since 2026-12-04 it does not:
no file is refused for its size and no body left out for its work, at the cost that a very
large design runs many minutes and SolidCraft takes several GB (only Cancel ends it); the
next run with `--plugin` measures it. Not released yet.

Carried over for parts: parameters whose formula is a name or a number; sketches with lines,
circles, arcs, ellipses, splines, points, constraints and dimensions; curves projected from the
body; extrude, revolve, hole, fillet, chamfer, shell, sweep, plain loft, the Split that trims at
a plane, mirror, rectangular and circular pattern; imported and derived bodies as they were at
their feature; the iProperties. The stored solid of every release from 2008 on is the reference
and the plugin's fallback body.

Carried over for assemblies: every part once, placed where the file places it, nested through
sub-assemblies; constraints and joints that hold there (constraints on the command line only);
the solids that assembly features changed, the weld beads, the assembly's own work geometry.

## Now

The milestone "Fusion designs (.f3d, .f3z)" of `docs/roadmap.json` comes first (owner,
2026-12-02): the release of Fusion in the plugin as exact solids; beside it the top of "What blocks the most designs (opened)".

After it the milestone "Inventor parts: history that matches": the histories that differ.
Of the parts that differ where a hole is the first feature to depart from the stored history
(62 in run 64), 49 still differ: a centre inside the material (SolidCraft's through hole then
drills the whole body, both ways), counterbores, countersinks and drill points over the air
(loss `hole-start`), axes through a sphere, torus or spline face, and holes behind an earlier
loss (`docs/inventor/MAPPING.md` "Where a hole starts", open items). Among the 72 parts that differ
with only `sketch-face`, `projection` and losses that cannot change the solid, the other first
departures are an extrude 12, a fillet 10, a chamfer 7, a mirror 3. Next: holes with a centre
inside the material, then those groups.

## What blocks the most

Read the current lists at the top of `out/check-report.md`; the loss codes are run 58's, the rest run 65's:

- **Parts that are not exact** (loss codes by parts): `sketch-face` 3186, `projection` 3175,
  `constraint-kind` 3055, `param-formula` 2850, `feature-error` 2750, `feature-kind` 2634
  (sheet metal, surface features, loft kinds, emboss, coil, rib, face draft: stage 6),
  `feature-refused` 1227 (SolidCraft's limits on fillets and chamfers), `feature-aside` 1094,
  `constraint-mismatch` 970, `extrude-extent` 941.
- **No reference** (why the stored solid is not carried over): transform not identity 104;
  SolidCraft reads it as an open body 100, leaves faces out 91 or turns them over 33 (largest
  group left: "pcurves failed", about 42 parts, not examined; sphere faces whose loops are all
  holes; bands with no free ruling on a sphere or torus); solid body not in the stream 95;
  spline surface kinds (`cyl_spl_sur` 31, `VBL_SURF` 21, edge or vertex off the surface 28);
  malformed tvertex 25; lump with several shells 16.
- **Assemblies** (occurrences left out, by assemblies): `part-no-solid` 1022, `part-not-found`
  529, part not measured by SolidCraft 261 (not compared), `occurrence-no-document` 90,
  `part-solid-refused` 67.
- **Fusion files that do not open exact** (run 3, by files; run 5's counts are in `out/fusion/check-fusion.md`):
  a body SolidCraft reads as open 55 or with faces left out 43 (not confirmed, left out);
  structure not read 35 (older stream versions); the reader's refusals: lump with several
  shells 25, edge or vertex off a spline surface 35, `VBL_SURF` 16, vertex off an intcurve
  13, edge shared by more than two faces 12, body not closed 12, `cyl_spl_sur` 10;
  occurrences not read 22. The body reasons are Inventor's too: one fix in the shared reader
  moves both.
- **Time and memory** (run 67): 57 assemblies and 23 parts get no result in 300 s, twice (run 66:
  7 and 12); 19 Fusion files opened as designs and 8 through the plugin (run 5; a Fusion run
  with the plugin stage on 8 jobs reached the cap and doubled the timeouts: 4 jobs). On 0.54.1 one large assembly takes about 3 GB in SolidCraft:
  six jobs reached the run's cap twice, so the assemblies were measured with `--jobs 4`. The 6
  assemblies that differ are none of them a wrong model: 5 designs are larger than SolidCraft's
  256 MB limit for a design file, and `27in_v2_Harnessed.iam` got no answer because its
  SolidCraft process was killed at the cap (alone it runs out of time at 600 s). Open: an answer
  of a killed SolidCraft process must count as no result, never as "differs".
- **SolidCraft 0.54.1**: 18 parts exact on 0.52.0 are not now (`docs/WORKING-NOTES.md`
  "SolidCraft 0.54.1 against 0.52.0"; the fillet refusal is reported as tangency-labs/solidcraft
  #26081).

## Waiting for SolidCraft

- Feature request 22: an importer cannot ask whether it has the `input_folder` approval.
- Feature request 24: the tangent of two round faces as a constraint.
- Feature request 25 (#21712): `evaluate` runs five commands only, so the plugin writes no
  constraints.
- A joint limit with one end in use is never written (SolidCraft's limit is a pair).
- An importer reads below the opened file's folder only; a folder picker or access above it
  would lift the limit for assemblies whose parts lie elsewhere.

## Open from stage 2 (assemblies)

- Assemblies that run out of time in 300 s: the limit is not raised; the remedy is SolidCraft's
  speed or a longer `--timeout`.
- The assembly's features as editable features: stage 6.
- The grounded flag (presumed), suppression, flexible sub-assemblies and visibility need files
  saved for the purpose or the owner's look in Inventor.
- Patterns of occurrences as patterns (placing does not need them).
- Constraints: mate of a line and a plane, sides on work geometry, the directed angle (no bit
  found for its sense).
- Named, not fixed: item flag 0x400 unproved, kind code 11 by its look, 5 changed solids
  SolidCraft does not measure, 9 bodies no participant names, cosmetic welds kind 4.

## Open points and unverified assumptions

Parts:

- Work planes, axes, points, UCS and the annotations folder of a part are skipped with no loss
  item (owner to decide: report them, or carry them over as construction geometry).
- `dish-shaped.ipt` `max_losses` was raised 10 → 11 (honest order shows a hidden loss); owner
  may revert.
- Fixture files embed the save paths of the owner's machine; decide before publishing.
- Profile picks are fixed points in the plugin's document; they do not follow parameter edits.
- One-sided revolve below 360°: direction rests on 8 vertex cases, no exact part confirms it.
- A blind hole whose centre is not on a face may come out with another depth (check catches it).
- `Clutch Nut.ipt`: everything carried over, area +0.0027 %, unexplained.
- `bar.ipt` (owner's part) still differs: Fillet1 is refused as too large and Mirror3 mirrors it.
- Fillet picks after a through-all stand-in (extent kinds 4, 12) are trusted; a wrong body
  there is caught by the check only, not by a loss item of its own.
- Fillet and chamfer edges: carrying over a feature that used to be lost can make a part worse
  (later sketches go back to face picks and projections).
- Suppressed pattern instances not found in the bytes; pattern enum `8b2be62e` not understood.
- Imported bodies: which history step belongs to which feature is not decoded (the rule is "the
  step that made the body record"); bodies split or combined later were not studied; the 51
  second features on a body already brought in are set aside on the evidence that no step
  belongs to them. `Steel Pipe 1-2 in (4347K311).ipt` and `13-M3-Screw.ipt` differ with nothing
  dropped after an imported body; the imported body was not measured on its own.
- Shell: properties 6, 7, 8 (and 10 in release 2027) are not understood and not used; no 2027
  part with a shell comes out exact; on a part with several bodies the shell names no body.
- Sweep: orientation value 1 is taken as "parallel" on straight paths only; the taper property
  and the guide rail's bound are not decoded; no sweep was checked at its own history step.
- A join from a sketch on a face reaches only that face's body (`20-128 Mitre Connector`, 5).
- Two-sided extrudes: the cap kinds of the second side rest on statistics; taper with two
  sides is refused and untested (no corpus part has it).
- Extrude extents: 6 of 34 extrudes of kinds 4 and 12 looked at depart at their own step (cause
  not established, e.g. `VE-150 Cladding.ipt` Extrusion7 ends short on a cone); their loss is
  "degraded", which can hide the feature to blame. Property 30 of extent 12 is unknown. The
  face rule is not used on splines.

Stored solid:

- Which bodies of the stored solid count (kind byte 0) is inferred from statistics.
- Cone faces, self-cutting tori, the sphere pole rule: closed imports only, no hand-checked
  volume. New face types were never cross-checked against a lossless history (none exists).
- A reference without a matching history rests on "closed, every kernel face present, no
  remark". The thin-ring rule is empirical (inner radius above 0.9 of the outer).
- Edges where the solid touches itself: the radial order and the material rule rest on corpus
  statistics (694 of 694 rings), not on a geometric check; only rings of four are accepted.
