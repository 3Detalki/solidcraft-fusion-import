# Fusion to SolidCraft

The conversion rules for Fusion designs. The goal is Inventor's: the timeline as editable
history when it gives exactly the solids the file stores, otherwise those solids; first the
solids alone. None yet: a rule is written here once
[FORMAT.md](FORMAT.md) holds the bytes it needs. Until then `autodesk2sc` and the plugin refuse
a `.f3d` or `.f3z` by name (`fusion_core::NOT_YET`), and the plugin's manifest does not list the
two extensions (`autodesk_core::System::imports`).

For measuring only: `autodesk2sc FILE --emit step -o DIR` writes, for each design of the file
(one in a `.f3d`, several in a `.f3z`: their files carry the design's number in front), the
closed bodies of each blob that holds the design's bodies as one STEP file (lengths in mm, 10
mm per unit as in Inventor) and names every body that is none. The blobs are those with a
history (`.smbh`, their current model) when the design has any, else its `.smb` blobs
([FORMAT.md](FORMAT.md) "The solids"). It is not an import: the rule is measured in
SolidCraft on one design so far, and how the bodies belong to components is not read.

## Checking a design

`autodesk2sc FILE --check -o DIR` (`fusion_core::check`; `tools/check_fusion.py` runs it on the
corpus, design by design, a `.f3z` unpacked once with `autodesk2sc FILE.f3z --designs`). For each
blob that holds the design's bodies the closed bodies are written as STEP and SolidCraft measures
the STEP; its reading is the reference only when it is what was written, by the rule Inventor's
stored solid is held to (`autodesk_core::measure::unusable`: closed, the same number of bodies,
no face left out, none turned over). The design's verdict is its worst blob's:

- **SOLIDS**: every solid body is carried over and read as written.
- **INCOMPLETE**: what is carried over is read as written; the reader left solid bodies out
  (its reasons are the design's). A body whose every reason says it is no solid body (`solid
  body is not closed`, `wire`, `shell without face`, `body without lump`: a surface, a sketch's
  wire, an empty body) is left out and counted, and does not make the design incomplete. That
  such a body is never a solid the reader failed to close is assumed, not shown.
- **NO REFERENCE**: SolidCraft does not read a blob's solids as written, or a blob cannot be
  read at all.
- **NO SOLID**: no blob, or no solid body in any.

SOLIDS says the exact solids are there to import. It does not say they are the bodies the user
sees (hidden bodies, the bodies of other workspaces: [FORMAT.md](FORMAT.md) "Open questions"),
and no volume from Fusion itself stands behind them: the reader is the one validated on
Inventor's parts, and SolidCraft's reading is the second look.

The rules that hold for every system (the reference is the solid stored in the file, nothing is
dropped silently, the design SolidCraft gets) are in `CLAUDE.md` and
[the Inventor mapping](../inventor/MAPPING.md); what Fusion shares with them moves to a shared
doc when its first rule is written.
