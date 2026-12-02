# Fusion to SolidCraft

The conversion rules for Fusion designs. The goal is Inventor's: the timeline as editable
history when it gives exactly the solids the file stores, otherwise those solids; first the
solids alone. None yet: a rule is written here once
[FORMAT.md](FORMAT.md) holds the bytes it needs. Until then `autodesk2sc` and the plugin refuse
a `.f3d` or `.f3z` by name (`fusion_core::NOT_YET`), and the plugin's manifest does not list the
two extensions (`autodesk_core::System::imports`).

For measuring only: `autodesk2sc FILE.f3d --emit step -o DIR` writes the closed bodies of each
`.smb` blob as one STEP file (lengths in mm, the stream's unit of 10 mm per unit as in
Inventor) and names every body that is none. It is not an import: which of those bodies are
the design is open ([FORMAT.md](FORMAT.md) "The solids").

The rules that hold for every system (the reference is the solid stored in the file, nothing is
dropped silently, the design SolidCraft gets) are in `CLAUDE.md` and
[the Inventor mapping](../inventor/MAPPING.md); what Fusion shares with them moves to a shared
doc when its first rule is written.
