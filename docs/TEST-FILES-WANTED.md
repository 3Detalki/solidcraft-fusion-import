# Test files wanted

Some questions about the file formats cannot be settled from files found in the wild: they need
files saved for the purpose, usually a pair that differs in one thing only. Each entry says
what to make, step by step, and what it settles. Terms and how to send files are in
[CONTRIBUTING.md](../CONTRIBUTING.md) "Giving test files"; a file that must stay private is
never attached to an issue.

For every entry:

- Make the files from scratch, small (a few boxes are enough), and change **only** what the
  entry names between the saves. Use Save As for the second file, do not rebuild it.
- Give all files of an assembly (its folder), zipped, and say which Inventor or Fusion
  release saved them.
- A screenshot of each state helps: it is the proof of what the program shows.

An entry is deleted when its question is answered.

## Inventor

### 1. A part hidden in a sub-assembly's own view

Settles whether a parent assembly shows a part that only the sub-assembly's view hides
(`docs/inventor/FORMAT.md` "Which occurrences a view hides"; issue 7). Until then such a part
comes in shown and the report names it.

1. Make three parts `a.ipt`, `b.ipt`, `c.ipt` (boxes of different size).
2. Make `sub.iam` with `a` and `b`. In its design view `View1` turn the visibility of `b`
   off. Make a second view `AllShown` with both shown, then activate `View1` again. Save.
3. Make `parent-as-placed.iam`: place `sub.iam` and `c.ipt`, touch nothing else, save.
4. Save As `parent-other-view.iam`; there set the occurrence of `sub` to its view
   representation `AllShown` (right-click the occurrence > Representation), save.
5. Say for each parent whether `b` is visible on screen.

### 2. A work plane shown and hidden in a part

Settles what a part's active design view and the switch Object Visibility do to work
geometry (`docs/inventor/FORMAT.md` "Shown or hidden in a part").

1. Make `plane-on.ipt`: one box, one user work plane, one work axis, one work point, all
   visible. Save.
2. Save As `plane-off.ipt`: turn the visibility of the work plane off (right-click >
   Visibility), nothing else. Save.
3. Save As `all-off.ipt` from `plane-on.ipt`: View > Object Visibility > User Work Planes
   off (the plane's own Visibility stays on). Save.

### 3. Grounded, suppressed and flexible occurrences

Settles three flags of an occurrence that are presumed or not read (`docs/STATUS.md`,
assemblies). One base file and three copies:

1. `base.iam`: two parts `a` and `b`, none grounded, and one sub-assembly `sub.iam` (two
   parts joined by one constraint that leaves a motion free). Save.
2. Save As `grounded.iam`: ground `a` only.
3. Save As `suppressed.iam` from `base.iam`: suppress `b` only.
4. Save As `flexible.iam` from `base.iam`: set the occurrence of `sub` to Flexible only.

## Fusion

### 4. A design with a known volume

The reference to check the solid reader against a number calculated by hand
(`docs/fusion/FORMAT.md` "Open questions", 2).

1. One sketch, one extrude: a box 40 × 30 × 20 mm with one through hole of 10 mm diameter
   along the 20 mm side. Export as `known-volume.f3d`.
2. Give the volume Fusion shows in the body's Properties.

### 5. A moved body with known coordinates

Settles where a moved body stands ("Open questions", 1).

1. A box 10 × 10 × 10 mm with one corner at the origin. Export as `body-at-origin.f3d`.
2. Move the body (Modify > Move/Copy, a body, not a component) by 100 mm in X and turn it
   30° about Z. Export as `body-moved.f3d`.
3. The same once more with the box in a component that is moved by an occurrence instead:
   `component-moved.f3d`.

### 6. A hidden body and a rolled-back timeline

Settles which bodies are in the design as the user sees it ("Open questions", 1 and 3).

1. Two boxes as two bodies, one fillet as the last feature. Export as `shown.f3d`.
2. Hide the second body (the eye in the browser). Export as `body-hidden.f3d`.
3. From `shown.f3d`: drag the timeline's marker before the fillet. Export as
   `rolled-back.f3d`.
4. From `shown.f3d`: suppress the fillet. Export as `suppressed.f3d`.

### 7. The four operations of an extrude

Settles what an extrude's `a` = 3 is and confirms join and cut on a design made for it
(`docs/fusion/FORMAT.md` "Extrude").

1. A box 40 × 40 × 10 mm from a sketch on XY (new body). Export as `op-new.f3d`.
2. A second sketch on XY: a circle of 20 mm diameter at the box's centre. Extrude it 25 mm
   upwards with the operation Join. Export as `op-join.f3d`.
3. From `op-new.f3d`: the same circle, extruded 25 mm with Cut: `op-cut.f3d`; with
   Intersect: `op-intersect.f3d`; with New Body: `op-new-body.f3d`.
4. Give the volume Fusion shows for each.

### 8. Profiles of one sketch

Settles how a profile names its regions where lines overlap and where the sketch changes
after the extrude ("Extrude", "Profile" and "Checked by volume").

1. One sketch on XY: a rectangle 40 × 20 mm from the origin and a second rectangle 30 × 20
   mm that starts at x = 20 mm, so their long sides overlap in part. Extrude only the
   region where both overlap by 5 mm. Export as `profile-overlap.f3d`.
2. From the same sketch: extrude the two outer regions (not the overlap) in one extrude,
   5 mm. Export as `profile-two-regions.f3d`.
3. From `profile-overlap.f3d`: edit the sketch, delete one line of the first rectangle and
   draw it again; let the extrude recompute. Export as `profile-redrawn.f3d`.
4. Give the volume Fusion shows for each.
