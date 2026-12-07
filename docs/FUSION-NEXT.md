# Next general Fusion history blocker

Priority: keep the independent packaged-plugin corpus in
`COMPATIBILITY.md` as the coverage baseline. Pegboard is one large regression
model, not evidence of universal history support. First refusals across that
corpus include Hole, Revolve, Shell, Box, moves and other feature families;
more pegboard histories alone do not close those gaps.

The two-distance chamfer rule is in the plugin (`chamfer_sides.rs`,
`history.rs`, `selfcheck.rs`). Both expressions, source flip/chain, source
coedge support ordering and persistent native references are preserved.
New rules must remain independent of model or component names.

Development 0.1.10-dev now reads point/line offsets and two-line offsets when
parallelism is proved by the decoded graph. Some remaining local graphs are
still refused when that proof is absent. It also reports pinned-point intent
as an unresolved dependency instead of assuming every pin is user Fix.
These changes pass native edit tests and the independent packaged corpus;
they have not had a complete packaged pegboard run. The verified full-assembly
baseline below remains 0.1.9.

The next edit-equivalence blocker is the downstream sketch graph, not the
chamfer setback. Native probes restore eight further pegboard histories and
match their stored solids. Fusion API reference edits of all 12 two-distance
sets in these histories give 24 independent parameter edits: 16 agree; the
other eight are the earlier chamfer's second distance. Each exposes the same
unread downstream point/line offset graph. These are native histories with
explicit fixed-sketch losses, not completely editable equivalents.

## Evidence and conversion work

- `docs/fusion/FORMAT.md`: `8C780195` v3 mode `0x4000` can name a line and a
  point. Example 516738 names line 516724 and point 311868 in sketch 311026.
  Do not apply the existing two-point distance rule to this operand pair.
- SolidCraft supports `point_line_distance` (Sketch `PointLineDistance`). Read
  its actual distance/side convention before mapping the source dimension.
  Preserve operand identities and original parameter expressions, including
  transitive references; validate the saved perpendicular distance in mm.
- Trace the point/curve's source associations to the earlier body. In a
  controlled Fusion edit 5 -> 5.05 mm, Sketch8's frame stays unchanged but its
  outline endpoint and dependent hole profiles move by 0.05 mm in local Y.
  Native fixed geometry stays still. Do not synthesize a translation from that
  observed delta or infer a dimensional dependency from coincident coordinates.
- Do not equate source point byte 6 with user Fix. Points 311868/311905 have
  this bit set but API `isFixed` and `isReference` are false. Their earlier
  outline lines have common byte 4 = 1 and `EntityGenesis = 0`; manual hole
  lines have byte 4 = 0 and genesis 2. These are source-state clues, not a
  decoded projection identity. Common curve fields and origin/dependent point
  variants need calibration before calling a local graph completely editable.
- Keep graph conversion atomic. An unread association must remain a named
  loss; decoding only some dimensions does not establish edit equivalence.
- Preserve exact profile boundaries when construction diagonals become live.
  Ordinary component and assembly stored-solid checks remain mandatory.

Local evidence (private, intentionally ignored):
`out/fusion-two-distance-edits/results.json`,
`out/two-distance-native/fusion-edit-comparison/verification.json`,
`out/fusion-chamfer-dependencies/baseline.json` and
`out/fusion-chamfer-dependencies/distance2-edited.json`.
The point/line measurements came from Fusion's API, without saving the source.
The STEP exports in that diagnostic directory contain no solids because the
source components were hidden; do not use them as geometric references.

## Further chamfer gaps

SolidCraft 0.57's native naming depth is global (`naming::depth_after`, limit
400), including unrelated bodies. The plugin writes independent native
histories before fallback imports and checks the actual mixed document.
This prevents imports consuming provenance depth before those histories;
it does not remove the host's limit for a much larger native timeline.

A native two-sided chamfer chooses the first support with +/-Z. Equal leans
cannot select the source first side reliably; mixed flip requirements within
one atomic set are refused. Do not silently split interacting sets or collapse
an initially equal two-distance feature to a single distance. Unmarked input
edges need a proved generic naming/creation-state reader; a guessed alias
order is not a substitute for the source coedge orientation.

## Required verification

Use the real packaged plugin and its saved `.sc`. Preserve every previously
accepted component, the 231 placed closed bodies, and the existing volume/area
relative tolerance 1e-5 and centre tolerance 0.001 mm. Recheck each independent
chamfer edit against the corresponding Fusion result; an openable closed body
alone does not pass the eight known failures. Keep baseline shape validation
and edit-equivalence results separate. See `VALIDATION.md` for the current
package's measured results.
