# Status

Replaced after every full corpus run. The numbers of every run are in `docs/results.json` (table:
[RESULTS.md](RESULTS.md)), the plan in `docs/roadmap.json` ([ROADMAP.md](ROADMAP.md)), lessons in
[WORKING-NOTES.md](WORKING-NOTES.md); a new task starts from [TASK-BRIEF.md](TASK-BRIEF.md).

Last update: 2026-11-28, run 57 on SolidCraft 0.50.0, after its timeout retries.

## Where it stands

| | Files | Result |
|---|---|---|
| Parts (`.ipt`) | 17716 | 7069 exact, 72 within tolerance, 4941 import only, 3973 differ, 829 no reference, 768 no solid, 1 rebuild failed, 25 timeout, 38 error |
| The plugin would give | | 7135 history, 4930 import only, 4005 exact body, 1547 history unchecked, 33 sketches only, 66 not known |
| Assemblies (`.iam`) | 8304 | 5562 exact, 1651 incomplete, 5 differ, 1038 no reference, 5 timeout, 43 error |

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

The milestone "Release pipeline" of `docs/roadmap.json`: `python3 tools/release.py verify` on run
57, the steps before the repository goes public, release 0.1.0
(`docs/RELEASING.md`). After it, the milestones in the roadmap's order.

## What blocks the most

Read the current lists at the top of `out/check-report.md`; in run 57:

- **Parts that are not exact** (loss codes by parts): `sketch-face` 3195, `projection` 3175,
  `constraint-kind` 3056, `param-formula` 2858, `feature-error` 2749, `feature-kind` 2627
  (sheet metal, surface features, loft kinds, emboss, coil, rib, face draft: stage 6),
  `feature-refused` 1238 (SolidCraft's limits on fillets and chamfers), `feature-aside` 1102,
  `constraint-mismatch` 964, `extrude-extent` 952.
- **No reference** (why the stored solid is not carried over): SolidCraft reads it as an open
  body 182, leaves faces out 177 or turns them over 55 (SolidCraft's defects; repro files
  exist); face without edge loop 144; transform not identity 104; solid body not in the stream
  95; elliptical cone 70; spline surface kinds (`cyl_spl_sur` 31, `VBL_SURF` 21, edge or vertex
  off the surface 28); malformed tvertex 25; lump with several shells 16.
- **Assemblies** (occurrences left out, by assemblies): `part-no-solid` 1284, `part-not-found`
  529, part not measured by SolidCraft 456 (not compared), `part-solid-refused` 102,
  `occurrence-no-document` 90.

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
