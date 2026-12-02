# Fusion to SolidCraft

The conversion rules for Fusion designs. None yet: a rule is written here once
[FORMAT.md](FORMAT.md) holds the bytes it needs. Until then `autodesk2sc` and the plugin refuse
a `.f3d` or `.f3z` by name (`fusion_core::NOT_YET`), and the plugin's manifest does not list the
two extensions (`autodesk_core::System::imports`).

The rules that hold for every system (the reference is the solid stored in the file, nothing is
dropped silently, the design SolidCraft gets) are in `CLAUDE.md` and
[the Inventor mapping](../inventor/MAPPING.md); what Fusion shares with them moves to a shared
doc when its first rule is written.
