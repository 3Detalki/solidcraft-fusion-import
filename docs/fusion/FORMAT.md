# Fusion format notes

What this project knows about Autodesk Fusion design files (`.f3d`, and `.f3z`, which projects
publish for designs made of several), stated as facts about the bytes found by studying sample
files. `crates/fusion-core` is written from this document and `MAPPING.md`, and from nothing else.

Studied so far: two files in detail, every file of the corpus at the level of the archive and
of the tags of its solid blobs ("The corpus at a glance"), and the design streams of every
design as far as components, occurrences and the ownership of bodies go (section 3).
`crates/fusion-core` reads the archive, the solid blobs and a design's structure
(`fusion_core::structure`: components, occurrences, the bodies each component lists) and
writes a file as a design of its exact solids (`MAPPING.md` "Writing a design").

## Sample files

| File | Written by | Solid blobs |
|---|---|---|
| `Lego.f3d` | ASM 230.4.0.65535 OSX, May 2024 | 1 `.smb`, 1 `.smbh` |
| `quadruped-v1-urdf-source.f3d` | ASM 231.6.3.65535 NT, April 2026 | 15 `.smb`, 14 `.smbh` |

Both are corpus files (`corpus/fusion/README.md`): `Lego.f3d` from `seanvelasco/fusion`,
`quadruped-v1-urdf-source.f3d` from `danielzhang122/quadruped-robot` (folder `cad/`), under
`corpus/fusion/files/github/`.

For the design streams (section 3), the smallest file of each case:

| File | Shows |
|---|---|
| `M3 8mm Socket head.f3d` (`github/VzBoT3D__VzBoT-Vz330`) | one component, one body, no history: 161 objects |
| `Lego.f3d` | two components, one occurrence at the identity, a body with history |
| design 118 of `out/fusion-extracted/9edd175c9209f8c6817a` | three components, five occurrences with transforms (one part four times) |
| `quadruped-v1-urdf-source.f3d` | 15 components, each with its `.smbh` and `.smb`; bodies with names |
| `Engine Assembly .f3z` | a root design whose occurrences are other designs of the archive |
| `Basic_Arduino v1.f3d` | occurrences with a name of their own (`Board:1`) |

## The corpus at a glance

All 723 files of the corpus (611 `.f3d`, 112 `.f3z`) walked on 2026-12-02 with a script like
`tools/fusion_solids.py` (archive members; each `.smb`/`.smbh` by its tags up to the end marker).

- **Not designs:** 32 files are macOS resource forks (`._NAME.f3d`, most under `__MACOSX/`), as
  in the Inventor corpus. One `.f3z` (`OpenEarable ExG Earpiece.f3z`, 67 MB) starts as a ZIP but
  has no end record where one is looked for (cut off, or a ZIP64 archive: not examined).
- **A `.f3z` is a ZIP of designs:** its members are `.f3d` files named by a GUID (2 to 11 in
  most, 1801 in all 111), `.json` files, a `RedirectionsStream.dat`, and no solid blobs of its
  own. A few hold a further `.zip` or an `.f2d`. With them the corpus holds 2491 designs.
- **Archive members** are stored and deflated (1261 designs), stored and Zstandard (1121) or
  all deflated (109).
- **Solid blobs:** 32609, of which 32579 end exactly at their end marker with no tag outside
  Inventor's table (seen: `04 06 07 08 0A 0B 0C 0D 0E 0F 10 11 13 14 15 17`). The other 30
  stop at a tag byte `09`, which Inventor's table does not have ("The tag `09`" in section 2).
- **The width follows the platform that wrote the blob**, not the release: every blob whose
  second text ends in `NT` is narrow (27853), every one ending in `OSX` is wide (4691), and
  35 old ones (version 22100, platform `Unknown`) are wide. Both widths occur in every version
  from 22300 to 23200.
- **Versions** 22100 to 23200. 23200 (7577 narrow, 747 wide blobs) is beyond what Inventor's
  reader was worked out on (`autodesk_core::layouts`, up to 23100).
- **The first text** is `Autodesk Neutron` in every blob; the two tolerances 1e-6 and 1e-10.
- **`.smb` against `.smbh`:** all 20303 `.smb` have 10 as the first f64, no history, and 2, 4
  or 6 as the fourth header number; all 12276 `.smbh` hold a history and have 3, 5 or 7 there.
  The first f64 of a `.smbh` is a multiple of 10 from 0 to 230 (50 most often) and the same in
  every `.smbh` of a design (1820 of 1821 designs): a number of the design, not a unit.
- **Designs and blobs:** 1825 designs hold both kinds, 503 only `.smb`, 162 no blob at all,
  1 only `.smbh`. Blobs also lie in folders other than `FusionAssetName[Active]`:
  `FusionAssetName`, `AggregationAsset`, `MfgWorkingModel`.
- **Design streams:** the folder with `MetaStream.dat` and `BulkStream.dat` is `Design1` in
  most designs, else `FusionDesignSegmentType1`, often with `FusionACTSegmentType1` and
  `FusionBrowserSegmentType1`; `Animation…`, `SimCase…`, `SimStudies…`, `SimModel…` and `CAM…`
  segments, `Toolpath` and `Simulation Model` folders occur in designs that use those workspaces.
- **Record names:** 112. Beyond those of the two files studied: `t_spl_sur` (T-spline, with
  `t_spl_subtrans_object`), `loft_spl_sur`, `cl_loft_spl_sur`, `sweep_sur`, `rot_spl_sur`,
  `sum_spl_sur`, `off_spl_sur`, `ortho_spl_sur`, `defm_spl_sur`, `sss_blend_spl_sur`,
  `srf_srf_v_bl_spl_sur`, `helix_spl_circ`, `helix_spl_line`, `helix_int_cur`, `proj_int_cur`,
  `surf_int_cur`, `spring_int_cur`, `sss_int_cur`, `offset_int_cur`, `off_surf_int_cur`,
  `defm_int_cur`, `degenerate_curve`, `wire`, and attributes (`NMx_…-NamingMatching-attrib`,
  `rgb_color-st-attrib`, `name_attrib-gen-attrib` kinds, `DXID-attrib`). Which of them the
  shared reader carries over is not measured.

## 1. The container

A `.f3d` is a ZIP archive. Its members are stored, deflated (method 8, `Lego.f3d`) or Zstandard
(method 93, the 2026 file). Members seen:

| Member | Holds |
|---|---|
| `Manifest.dat` | texts with a u32 count (`FusionDocType`, `.f3d`, GUIDs, the asset folders); not decoded further |
| `Properties.dat` | a u32 byte count and JSON: `{}`, or `{"OldVersionUris":["urn:adsk.wipprod:fs.file:vf.<id>?version=N", ...]}` in a design of a `.f3z` |
| `ComponentReferenceData.json` | `{}` in every file looked at; absent in `Lego.f3d` |
| `RedirectionsStream.dat` | in a design of a `.f3z`: JSON, `designs` with `targetFileName` (the member), `displayName`, `lineageUrn`, `versionUrn`, `file-version` for the designs of the archive (section 3, "Other designs") |
| `FusionAssetName[Active]/Manifest.dat` | not studied |
| `FusionAssetName[Active]/Breps.BlobParts/BREP.<guid>.smb`, `.smbh` | the solids (section 2) |
| `FusionAssetName[Active]/Design1/MetaStream.dat`, `BulkStream.dat` | the design (section 3); the folder is `FusionDesignSegmentType1` in the 2026 file, which also has `FusionBrowserSegmentType1` and `FusionACTSegmentType1` with the same two streams |
| `FusionAssetName[Active]/ProteinAssets.BlobParts/ProteinAsset.<guid>.protein` | not studied (the bulk stream names it beside a material name) |
| `FusionAssetName[Active]/DesignConfigurationTable.BlobParts/*.dsgcfg`, `*.dsgcfgrule` | 2 bytes each |
| `FusionAssetName[Active]/Previews/small.png` | a preview picture |

## 2. The solids

Each `.smb` and `.smbh` member is the tagged stream Inventor keeps in `PmBRepSegment`
(`docs/inventor/FORMAT.md` section 6, "The tagged stream"), read by the same code
(`autodesk_core::brep`). What differs:

- No bytes in front: the member starts with the text.
- **Two widths.** A blob written on macOS (`Lego.f3d`) starts with `ASM BinaryFile8`: the four
  numbers after the text and the tags `04` (integer), `0C` (reference) and `15` (enumeration)
  carry 8 bytes. A blob written on Windows (the 2026 file) starts with `ASM BinaryFile4` and
  is as wide as Inventor's (4 bytes). The reader rewrites a wide stream into the narrow form
  first (`brep::narrowed`).
- The four numbers: the version (23000 in the 2024 file, 23100 in the 2026 one, the numbers
  Inventor uses), 0, a count, and 2 in every `.smb`, 3 in every `.smbh`.
- The first text is `Autodesk Neutron` (Inventor: `Inventor`).
- The three f64 after the texts are 10, 1e-6, 1e-10 in every `.smb`. In a `.smbh` the first
  is a multiple of 10 that all `.smbh` of a design share (40 in `Lego.f3d`, 60 in the 2026
  file), so it is not the millimetres per unit it is in Inventor and in a `.smb`. What it
  counts is not known; the lengths of a `.smbh` are 10 mm per unit all the same ("Open",
  below), so the reader does not ask it of a `.smbh` (`brep::Parsed::of_history_blob`).
- A `.smb` holds the current model alone: `End-of-ASM-data` follows its records, with no
  history marker (`brep::Parsed::of_model`). Every `.smbh` holds a `history_stream` record
  (15 of 15 in the two files, no `.smb`).
- Nothing follows the end marker.
- A `body` record's identifier (its second field; Inventor: the number its body descriptor
  names) is -1 in most `.smb` blobs, so bodies are told apart by their record numbers
  (`brep::read_bodies`). In a `.smbh` the bodies the design names carry a number of their
  own there, which is how the design streams point at them (section 3, "Bodies").

**The tag `09`** is a text with a u32 byte count in front, as the tag `12` is: with it the 30
blobs that hold it end exactly at their end marker. All 143 values stand in a
`t_spl_subtrans_object` record (the T-spline a `t_spl_sur` surface was made from): 139 start
with `#TS0200` and go on as lines of text (`degree 3`, `cap-type G1CAPS`, `star-smooth`), 4
start with numbers (`0 73`, `0 115`). The longest seen are over 100 KB. First file:
`Reciprocating Motion.f3d` (all 46 of its `.smbh` read with it). The reader takes it as a
text and skips it; whether a `t_spl_sur` face is carried over is not measured.

The records have Inventor's names and fields: `autodesk2sc FILE.f3d --emit step -o DIR` reads
every body of every `.smb` with Inventor's record readers. Of the 16 `.smb` of the two files,
12 hold closed bodies (1 to 17 each; one of 17 solids with 2918 faces), written as one STEP
for each blob; SolidCraft opens all 12 with the body counts the reader gave. 113 bodies are
not closed (faces without a partner edge: sketch profiles or surfaces, most of one face), and
4 blobs hold only such bodies. No record was refused as malformed; the one kind not carried
over is `spline-surface (VBL_SURF)`, as in Inventor.

The tags alone: `python3 -I tools/fusion_solids.py FILE.f3d` walks every blob (both widths, the
`.smbh` too); all 31 end exactly at their end marker with no tag outside Inventor's table.

Open:

- **Which bodies are the design: the current model of the `.smbh` blobs** (two files by
  their shape; the corpus by what the reader gives, "The rule on the corpus" below). Read as a model (the records before the history
  marker) with 10 mm per unit, whatever its first f64 says:
  - `Lego.f3d`, its one `.smbh`: one closed body of 67 faces, 31.8 x 15.8 x 11.3 mm,
    2453.19 mm3 in SolidCraft: the 2 x 4 brick of the preview (a real one is 31.8 x 15.8 mm
    and 9.6 + 1.7 mm high). So the unit is 10 mm there too, and the 40 is no scale.
  - the 2026 file, its 14 `.smbh`: ten hold closed bodies and nothing else (eight of one body
    with 138 or 150 faces, the two shapes four times each: the upper and lower legs of a
    four-legged robot; one of 34 faces; one of five bodies with 2909 faces), four hold no
    closed body. No body of any of them was refused as not closed.
  The closed bodies of a `.smb` are something else: in `Lego.f3d` three small cylinders with
  a hole (6.3 x 6.3 x 8.1 mm, 4992 mm3 together: the three tubes under the brick, bodies a
  feature of the timeline used), beside 11 bodies that are not closed. What a `.smb` is for
  (tool bodies, sketch profiles) is not decoded.
  `fusion_core::design_blobs` applies this for each component, to the bodies it lists
  (section 3, "Bodies"), and for the whole design (the blobs with a history when the design
  has any, else all of them) only where the design streams are not read. `autodesk2sc FILE
  --emit step` writes those, for each design of a `.f3z` (`fusion_core::designs`).
- **The rule on the corpus** (2026-12-02; every `.smbh` of the 2491 designs, the f64 set to
  10 in a copy, read by `autodesk2sc --emit step`; not measured in SolidCraft):
  - 12290 blobs in 1826 designs. 11720 give closed bodies and no body is refused (9014 one
    body, 1033 two, up to more than five); 376 give closed bodies and refuse others; 194 give
    none (180 hold no closed body, 14 stop at the tag `09`). 2738 hold approximated faces
    (tolerance above 0).
  - By design: 1566 read clean in every blob, 248 have something refused, 12 give no solid.
    665 designs have no `.smbh`: 503 only `.smb`, 162 no blob at all (next point).
  - **Designs with only `.smb` blobs** (503; every `.smb` read as it is): 7233 blobs, 7060
    give closed bodies with nothing refused (6027 one body), 85 give closed bodies and refuse
    others, 88 hold no closed body. By design: 435 clean, 34 with something refused, 34 no
    solid. 320 of them have one blob, 123 five or more. So a design without a history blob
    keeps closed bodies in its `.smb`; the design streams list them as its components'
    bodies (section 3, "Bodies").
  - **No blob at all** (162): 109 are the `.f3z` archives themselves (`Manifest.json`,
    `DesignDescription.json`, the designs as members); 53 are designs with an empty
    `Breps.BlobParts`, most with a `RedirectionsStream.dat` (assemblies of other designs,
    presumably). So of 2382 designs 2283 give closed bodies one way or the other.
  - Why a body is refused, by blobs: not closed 260 (surface bodies, most likely); lump with
    several shells 55; shell without face 31 and `wire` 31 (sketch or wire bodies); spline
    surface `cyl_spl_sur` 21; body without lump 15; an edge shared by more than two faces 15;
    edge or vertex off its spline surface 21; coedge partners running the same way 9;
    `VBL_SURF` 5; malformed `tvertex-vertex` 4; vertex off an `intcurve-curve` 3. All are
    reasons Inventor's corpus knows too; none of the record names new with Fusion
    (`t_spl_sur`, `loft_spl_sur` ...) is among them, so those did not occur on a face of a
    closed body's current model or are read.
  - The outcome does not follow the first f64 (every value from 0 to 230 reads).
  - Blobs outside `FusionAssetName[Active]` (`AggregationAsset` 200, `FusionAssetName` 150,
    `MfgWorkingModel…`, `FlatPatternAssetSubType`) were read alike; whether they are the
    design, a copy for another workspace or an older version is open.
- **Which blob holds a component's bodies** is answered by the design streams (section 3,
  "Bodies"): a component's `.smbh` when it has one, else its `.smb`, and in either only the
  bodies the stream lists (`fusion_core::design_blobs`). The corpus numbers above are of
  the choice for the whole design, which differs in the 15 designs that mix components with
  and without a history, and wherever a blob holds bodies the stream does not list.
- No volume from Fusion itself was at hand, so the numbers SolidCraft measures on the STEP
  files are not compared with anything yet.

## 3. The design streams

A segment folder (`Design1`, `FusionDesignSegmentType1`, ...) holds two members that belong
together: `BulkStream.dat` is one object after the other, `MetaStream.dat` is their directory
(classes, object ids, offsets). They are not Inventor's segment streams: no text
`RSe Meta Stream Version`, no compressed block. Everything is little-endian; a text is a u32
count and that many bytes (ASCII, "s8" below) or that many UTF-16 units ("s16").

`python3 -I tools/fusion_design.py FILE [--objects]` prints what this section describes (the
study tool; `--objects` lists every object with its class); `autodesk2sc FILE --structure` is
the reader's own print. On every third design (786, stream versions 2 to 8) the two give
the same components, blob lists and occurrences (16768) with their transforms; the reader
finds 88 component names the printer does not (stream version 3, where the root component
ends with a reference that names its class).

Counted on 2026-12-02 over the 2382 designs of the corpus (the `.f3d` files and the designs
unpacked from every `.f3z`). 2346 have a design segment in a folder `FusionAssetName...[Active]`
and are the base of the counts below; the other 36 have theirs in `FusionAssetName` without
`[Active]` (another workspace's folder is the active one: `Toolpath[Active]`,
`Animation[Active]`) and were not read. Counts "of 2336" leave out ten designs whose folder
is `FusionAssetName_2[Active]`.

### MetaStream.dat

In this order; all 2346 parse to the last byte this way.

1. s8 the segment's name (`Design`, `FusionDesignSegmentType`), u32 (0 or 1), s16 a GUID of
   zeros.
2. The stream's version, in one of two forms: 4 bytes (two that differ from file to file,
   then `00 08`) and a u32 version; or u32 1234, u32 version, two u32 not decoded. Versions
   seen: 2 (2 designs), 3 (255), 4 (310), 5 (922), 7 (16), 8 (841). The version decides how a
   reference is written ("References").
3. s8 the name again, s8 a module name (empty or `Fusion`), u32 1, u32 0.
4. **The classes**: u32 count, then for each class s8 its GUID as text (36 characters, upper
   or lower case), s8 the GUID of its base class (empty for a root), u32 the class's version,
   s8 a module name (`Component`, `Body`, `Fusion`, `CommonData`, `Geometry`, `Scene`,
   `MSketch`, ...; no class name is stored), u32 count and that many u64: the ids of the
   objects of exactly this class. 90 classes in the smallest design, over 400 in large ones.
   The class versions rise with the release (the component's 10 to 23), the GUIDs stay.
5. u32 count and u64 ids: the root objects (`AssetSettings`, `ComponentsRoot`,
   `ComponentInstancesRoot`, `UnitSystems`, `BodiesRoot`, `SketchesRoot`, ...).
6. **The index**: u32 count, then (u64 object id, u64 offset in `BulkStream.dat`), in rising
   offsets; an object ends where the next begins.
7. A second index of the same shape: for the objects that have a second part (a component
   has), the offset of that part, which starts with a header of its own (`03 00 00 00`, the
   base class's number, the id).
8. u64: the next free object id.
9. **The other designs** this one refers to: u32 count, then for each a u64 key, s16 GUID,
   s16 GUID, s16 a URN (`urn:adsk.wipprod:fs.file:vf.<id>?version=N`), s16 GUID, u32 (0 or
   1). Absent in 557 designs (the member ends after 8), present and empty in most others.
10. In 841 designs a rest of 37 or 53 bytes: u32 count and (s8, u32) pairs (`Application` 2,
    `Server` 6).

### An object in BulkStream.dat

- u32 3; three ASCII digits: 256 + the index of the object's class in the class table (all
  10.6 million objects of 2336 designs); u64 the object's id, as the index has it; s8 a name,
  empty except for roots (`ComponentsRoot`, `rootInstance`, `BodiesRoot`).
- Then the fields of the class, one after the other with no tags and no lengths: u8 flags,
  u32, u64, f32, f64, s16 texts, lists (u32 count and the elements), references. Which
  fields there are follows the version of the class and of its base classes, so a reader has
  to know each layout; below, only the parts that were worked out are given, the rest of an
  object is not decoded.
- Some classes carry named attributes inline: u32 count, then s8 name, s8 type
  (`IntrinsicMetaTypebool`, `IntrinsicMetaTypeuint64`, `IntrinsicMetaTypeHString`,
  `StrongRefMetaType`) and the value (occurrences from base version 10 on: `GatedByParent`,
  `ResolutionTime`, `SelfGated`).

**References.** A null reference is one byte `00`. Otherwise, by the stream's version:

| Form | Bytes | Seen |
|---|---|---|
| plain | `01`, u64 id, `00 00` | versions 2 and 4 to 8 |
| with class | `01`, u64 id, s8 the target's class GUID, `00 00` | version 3, every reference |
| into another design | `01`, u64 id, `01`, u64 key, `00`, s8 class GUID, `00` | versions 5 to 8 |

The key of the third form is a key of the MetaStream's list of other designs; the id is an
object id of that design (3, its root component, in 3565 of 3885 occurrences). Versions 2 to
4 write a reference into another design differently (`01`, id, `01`, `00 00 00 00`, an s16
GUID, ... in version 4): not decoded; these are the occurrences not read below.

Lengths in the streams are centimetres, as in the blobs (10 mm per unit): the box stored for
the body of `Lego.f3d` is 3.18 x 1.58 x 1.13, and the translations of `Engine Assembly .f3z`
are inch values in centimetres (2.54, 3.302, 4.318, 4.826, 6.858).

### Components

| Class | GUID | Module |
|---|---|---|
| component | `E03784ED-5E19-4E14-B9F2-3B07017018CD` (base `42054630-20A0-40E1-B969-CFE9E742F5C9`) | Fusion (base: Component) |
| a component's occurrences | `904F885E-D859-4755-A7EF-6EBED8732FAD` | Component |
| root `ComponentsRoot` | `BC84911E-A581-4E51-ABE4-B0F681CFED06` | CommonData |

- Every component of the design, the root included, is one component object (26343 in 2346
  designs; 1364 designs have one). `ComponentsRoot` lists them: s8 name twice, u32 count,
  references.
- **Name**: the last text of the object, an s16, followed by `00` and a reference to the
  root occurrence (root component) or `00` (any other). The root component's name is the
  document's with its version (`Lego v1`, `(Unsaved)`), the others are the browser's (`Cube`,
  `HIPLEG_real(Mirror)`). Searching backwards from the end finds it in 25896 of 26343; the
  other 447 were not looked at. In front of it: two GUIDs as s16, each after a reference; a
  material name (`PrismMaterial-018`) with two GUIDs; in recent class versions (23) a
  `Part Number` text and a date. The first part holds references to the component's
  one-of-each objects (origin planes and axes `XY`, `X`, `O` of module Geometry, the sketch
  and feature containers), the second part to its body containers.
- **Children**: one object of the class "a component's occurrences" (class version 1
  everywhere) for each component. It ends with a reference to its component (26303 of
  26343) and holds references to the occurrences placed in it, each once or twice (4465
  and 3549 of the lists that hold any; 18329 hold none). The fields around them differ
  from file to file within one class version and one stream version, so they follow
  something else (a base class's version, most likely) and are not pinned down. Seen after
  the header:
  - `00`, u32 (0 or 1), `00 00`, u32 count, references, then when the u32 is 1 a u32 count
    and (reference, u32 1) pairs, then the component (stream versions 5 to 8; the pairs
    name the same occurrences in most, others in 1602 lists); empty: 15 zero bytes;
  - the same without the count and the lists when the u32 is 0 (stream versions 3 to 5;
    empty: 11 zero bytes), and with a list and no pairs when it is 1;
  - `00 00 00`, u32 count, references, u32 count, pairs (no u32 in front);
  - two more references (to objects 4 and 1) in front of the component.
  The reader therefore takes every well-formed reference to an occurrence object in the
  list as "names it" (`structure::references_to`).

### Occurrences

| Class | GUID | Module |
|---|---|---|
| occurrence | `CE2913AA-CFE0-4F04-9102-24424ED3BCFA`, version 2 everywhere (base `D4CBC599-0FFB-4D32-BF14-A7F0AFA25013`, versions 5 to 11) | Component |
| root `ComponentInstancesRoot` | `D50DCC35-42CC-4E7D-9B81-4EB8252712D0` | CommonData |

`ComponentInstancesRoot` lists every occurrence of the design, of every level (the root
occurrence first in the files looked at). An occurrence is of one component and is placed in one component; a nested
occurrence is not stored for each path, the tree follows from the components (as in
Inventor). Layout, the parts that hold in every version:

1. Header; the name is `rootInstance` for the one root occurrence, else empty.
2. `01`, u32 count (1; 2 in 18 occurrences, the second reference the same component
   of another design: not understood), the reference(s) to **the component**.
3. A middle that changed with the base class's version: u32 an index among the occurrences
   of the same component (from 7 on); flags; from 8 on a list of six s8 names (`Appearance`,
   `Geometry`, `PhysicalMaterial`, `Properties`, `StructureChange`, `Transform`) and a text
   `1_<id>`, from 10 on the three named attributes instead; **the number** the browser shows
   after the colon (u32: 1, 2, 3 ... for `Name:1`, `Name:2`; 0 for the root); two s16 GUIDs
   (the second is another text in parts that came from an electronics design:
   `SparkFun-Clocks|511|HC49US|...`); from 10 on `01`, u64, `00 01`, u32, `00`; in version 11
   a copy of the transform in front of the GUIDs. Not needed for the structure; the number's
   place differs by version and is not pinned down for all.
4. The reference to the component again (found by searching backwards for it), then:
   - u8: 1 = the transform is the identity and no matrix follows; 0 = **16 f64 follow, a
     4x4 matrix by rows**, the translation in the fourth column (centimetres), the last row
     0 0 0 1 (all 39968). The 3x3 part has determinant +1 in 39947 and -1 in 21 (mirrored).
     It is the placement in the parent component.
   - s16: **a name of the occurrence's own** (`Board:1`, `HC49US:Y1`), empty in 51482 of
     53521; when empty the browser's name is the component's name, a colon and the number.
   - s16: for an occurrence of another design the first GUID of that design's entry in the
     MetaStream (in occurrences of the older reference forms, which are not read, that GUID, `_`
     and the URN); else empty.
   - `00`, then a reference to **the parent**: the "a component's occurrences" object of the
     component it is placed in (all 51254), null for the root occurrence.

Read this way: 53521 of 54318 occurrences, to the last byte in all but two (84 bytes left);
every occurrence of 2214 designs, each of which has exactly one root. Not read: 797, by
stream version 2: 89, 3: 393, 4: 281, 5: 6, 8: 28 (the older forms of a reference into
another design, mostly; the 89 of stream version 2 are every occurrence of its two designs:
their layout is another, not looked at).

**An occurrence its parent's list does not name is not in the design: the timeline removed
it.** 874 occurrences (107 designs; `Reciprocating Motion.f3d` 14 of 68) name a parent whose
list holds no reference to them, though `ComponentInstancesRoot` does. The object stays in
the file because the timeline still needs it; "The timeline" below has the rule and its
counts (870 of the 874 follow from the timeline's items), "The display scene" the second
witness (the scene has the placement of 1705 of 1768 listed occurrences and of none of 43
unlisted ones). The list is not cut short by its layout: an emptied list keeps its count
field with 0 (`Shifter_Cover v6.f3d`, list 1843: `00`, u32 1, `00 00`, u32 0, the
component). Visibility (the light bulb) and grounding were not looked for.

### The timeline

| Class | GUID | Base |
|---|---|---|
| timeline | `B65B5682-9355-44C7-8AFC-823058C4A36B` | `98542EB9-A4F2-4137-A808-DBB5B3CD6159` |
| a component's items | `3A6D1E62-99F8-4E32-BAAA-DBA0A2CFB27C` | |
| owner of the two, one for each component | `C3423E04-7E85-4B44-8E31-A5FA9C100052` | |
| creation item of an occurrence | `2D6E13A1-BBEF-4FB3-9277-00D99F634136` | `D0D7E795-ECF7-48A8-A7A3-F983C5A29F8B` |
| state of an item | `6CCF41D5-40BE-48ED-A834-18F3EAED6C57` | |
| feature that makes a component | `54F9ACE8-B5B8-4A6E-B582-64F629511DE4` | `BADF6309-013D-48F0-9AB0-0C05FB086CF4` |
| feature Remove | `D3DC9613-9714-4DBE-99C4-0A76DB3327F1` | `BADF6309-...` |
| feature that puts an occurrence back | `D57B1A22-9D5A-4D7D-A909-E08C579612CA` | `54F9ACE8-...` |
| an occurrence path with its history | `549FBB80-B890-473E-A5C0-415D3D9BF4E6` | |
| the features, without their parts | `2F4C1849-1A5A-4F6C-A086-8DD445CBF94B` | |

All of module `Fusion`. Only what decides which occurrences exist is decoded; 1867 of the
2346 designs have a timeline that holds items.

- **Timeline**: header; `00 00`; a reference to its owner; a byte (1; 0 when empty); u32
  count; that many references, the items in order (features, and their parts: a sketch's
  and an extrude's own objects are items too). All 2151 that hold items read to the last
  byte. Each component has one (37 bytes when empty); the items of the whole design are in
  the root component's, or in that of a component with a history of its own
  (`PrintNC-V3.0.f3d` has two that hold items).
- **Owner**: holds u32 count and (s8 name, u64 count), the component's features by kind:
  `DcCreateComponentMetaType`, `DcPlaceComponentInstanceMetaType`,
  `DcPasteInstanceMetaType`, `DcDerivedPlaceComponentInstancesMetaType`,
  `DcMirrorComponentMetaType`, `DcDeleteInstanceMetaType` (the Remove feature),
  `DcDeleteBodyMetaType`, `DcSketchMetaType`, `DcExtrudeFeatureMetaType`, ...; then a u64, the counter of parameter
  names ("The history"), a list of references to the
  occurrence paths, and at the end its timeline, its item list and its component.
- **Creation item** (87 bytes, 88 with three flag bytes, 247 in stream version 3): header;
  `00 00`; a reference to **the occurrence**; **the flags**; a reference to its state
  object; `00`; a reference to the feature that made the occurrence; a second header (u32 3,
  three digits, its id, an empty s8); a reference to the item list of the component the
  occurrence was made in. 35482 in the corpus; an occurrence has one for each time a
  feature brought it into a component (two or more for 1650 occurrences).
- **Flags** of an item, in front of the reference to its state object: `00 00` (87-byte
  items, stream versions 3 to 5) or `01 00 00`. Not clear on 54 creation items (`01 01` 12,
  `01 01 00` 26, `01 01 01` 16), none of whose occurrences is listed, and on 4 Remove
  features, whose occurrences are listed: the item is not in effect (suppressed, by the
  look of it; what the third byte tells apart is not known). Samples:
  `out/fusion-extracted/946b88961450785ccaed/9.f3d` (occurrences 7995, 8176, 8182 beside
  their listed successors 25216, 25415, 25421), design 49 of `fc149a5a7d76ad524c1d` (a
  Remove with `01 01 01`, its occurrence 210 listed).
- **Remove** (270 bytes and up): header; `00 00` (`00 01 00 00 00 00` in two class
  versions); u32 count and references to the features that go with it (joints); two u32
  (the second counts a list seen with one entry: an occurrence, a matrix, a component); **a
  reference to the creation item it removes**, which ends where an s16 GUID starts (zeros
  in most); `ff ff ff ff`; s16 the name `RemoveInstance` (`Exemplar entfernen` in two); u32
  its number; then an item's end (a reference, the flags, the state object). 2726 in the
  corpus; the reference in front of the GUID is a creation item in every one.
- **Put back**: the feature made when an occurrence is dragged into another component. It
  refers to the Remove that took the occurrence out of the old one (1904 of 3171; the others
  to none) and twice to the creation item it stands for, a new one in the new component's
  item list. Dragged back, it names the old creation item again (design 5 of
  `ee21fb41775594f51cd7`, occurrence 28437: creation items 28438 and 30380, Removes 30382
  and 38277, put-backs 30386 and 38281, the last naming 28438; the occurrence is listed).
- **Occurrence path**: u32 count and references to the occurrences from the root down, the
  root component, then for each feature that touched the path: a byte (1 = there, 0 = not
  there), a byte, a reference to the feature, and `01` or `00` with 16 f64 (the placement
  after it). The entry of a Remove has 0 (`Shifter_Cover v6.f3d`, object 2932, path 400,
  1893, 2925). Read on three designs only, not surveyed.

**Which occurrences the timeline leaves.** A creation item counts when a timeline lists it
and its flags are clear; a Remove and a put-back likewise. An occurrence is in the design
when one of its creation items counts and was put back, by features other than the one
that made it, at least as often as it was removed (`structure::left_by_timeline`). Against
the lists, over the 33242 occurrences of the corpus that have a creation item:

| | the timeline leaves it | the timeline removed it |
|---|---|---|
| listed by its parent | 32364 | 4 |
| not listed | 4 | 870 |

Of the 870: 801 by a Remove, 54 by flags, 15 by a creation item no timeline lists (the
feature was deleted: `PrintNC-V3.0.f3d` 9, designs 5 and 7 of `ee21fb41775594f51cd7`). The
20279 occurrences without a creation item (each design's root occurrence, designs without
a history) are all listed. The exceptions, both open: design 5 of
`out/fusion-extracted/968bf7af111cbf3b6328` (occurrences 25544 to 25550, of another design,
in the root: clear creation items in the timeline, no Remove, not listed) and
`VZ330-AluZ-BedWago.f3d` of `VzBoT3D__VzBoT-UserMods` (occurrences 4458 to 4473, listed,
their creation items in no timeline). No design was found whose lists differ from the end
of its timeline, so where a rolled-back timeline keeps its marker is not known.

Of the 797 occurrences that are not read, a list names 700 and none names 97; these 97
are not told apart yet.

**A component with bodies that nothing places** is one the timeline removed with its
occurrences: in the 73 files of the corpus that left such components out (317, with 1392
bodies), 271 are placed by removed occurrences alone, directly or through removed
components, and the other 46 by mirrored occurrences, which the importer does not write;
none is left that no occurrence places.

### The history: features, parameters, sketches, extrude

Read with `tools/fusion_history.py FILE` (features in order, parameters, each sketch's
placement and entities, each extrude's header). `fusion_core::history` reads the part that
is imported ([MAPPING.md](MAPPING.md) "History"). Class
versions are those of `MetaStream.dat`; "stream" is the stream version. Short GUIDs are
the first group; the classes are of the modules `Fusion`, `MSketch` and `Geometry`.

| Class | GUID (first group) | Base |
|---|---|---|
| the features in order | `2F4C1849` | |
| parameter | `7A6A3D31` | |
| parameter item (a feature's or dimension's slot for one parameter) | `D91D429C`; `A085449A` (counts and distances of a sketch pattern), `E5460B7B` | |
| a component's parameters by name | `E276745D` | |
| container of the parameters | `B0556F58` | |
| sketch feature | `8DA771B7` | |
| sketch (`MSketch`) | `44A64366`, listed by `3A7E4411` (`SketchesRoot`) | |
| a sketch's placement | `7B6C3C2D` | |
| plane selection of a sketch | `5A1BF548` → frame `CC54ECAD` → `CB4F4CC2` → `90055C05` (u64 at 21: the plane's object id) | |
| origin plane | `8D424E29` (s16 `XY`, `XZ`, `YZ`) | |
| sketch point | `C2CEDAE7`; subclass `00D157C2` | |
| what meets at a point | `362B7EC3` | |
| sketch line | `DCA267ED`; subclasses `16DEFC4D`, `F279874A`, `AE42BAB6`, `EA3B930A`, `58751243` | |
| sketch circle and arc | `F0130424` | |
| sketch spline | `D82E012F` | `EE518F9E` |
| sketch ellipse and elliptic arc | `FF23079A` | |
| sketch constraint | `60403D47`; subclass `40800FB9` | |
| sketch dimension | `8C780195` (linear), `664AD49F` (diameter) | |
| extrude | `DD405BC2` | `3FED63D9` |
| an extrude's profile | `2CA5A1CD` → selection `4BD53E5A` → pieces `0D57BD2F`; `5662F619` (a profile that is not sketch curves) | |
| record of a body a feature makes | `D26351F0` | |
| timeline group | `A917FE80` | `CB844AB6` |
| base feature | `D7015B81` | `2FCB0587` |

#### The features in order

- **Feature list** `2F4C1849`: header; `00 00`; a reference to the owner (`C3423E04`,
  "The timeline"); u32 count; that many references, the features in the order of the
  timeline, without their parts. Each component has one; exactly one of a design holds
  entries (1864 designs; 480 of the 2344 surveyed have none) and it covers every
  component. 99016 features in all. The timeline's list holds the same features with their
  parts between them (parameter items, selections, placements); its count is at least the
  feature list's in 1837 of 1838 designs.
- **The owner's table of kinds** (s8 `Dc<Kind>MetaType`, u64) counts names given, not
  features alive: at least the list's count in every design (extrudes: 20254 in the
  tables, 15179 in the lists). The u64 after the table is the counter of parameter names
  (11 in a design whose parameters are `d1` to `d11`).
- **A feature's name**, near its end: `ff ff ff ff` in a sketch feature (a u32 in an
  extrude: meaning open), s16 the kind's name in the language it was made in (`Sketch`,
  `Extrude`, `Esboço`, `Extrusão`), u64 its number (1, 2, ...: `Sketch1`), s16 the user's
  name (empty when not renamed: `extrude base`, `Link`), then flag bytes and the state
  objects. Read by search in the tool, not by layout.
- **Kinds in the feature lists** (features, designs), named by their s16 name:
  `54F9ACE8` component made or placed 24955/661; `DD405BC2` Extrude 15179/1079;
  `8DA771B7` Sketch 10112/1133; `D7015B81` BaseFeature 7352/999; `8DFDD543` Joint 4823/304;
  `A07D5F17` Fillet 4340/673; `D57B1A22` PasteInstance 3169/217; `F757D611` Chamfer
  2617/541; `428B5C6E` component inserted from another design 2504/269; `8EE00B00` Position
  snapshot 2301/284; `64E40C8E` Move 2275/251; `29EF07D3` DeleteFace 2207/160; `D869265F`
  WorkPlane 1612/367; `2A94257F` Combine 1341/262; `AA8B3D40` As-built joint 1313/230;
  `66E375EA` DerivedInstance 1244/78; `D087EFE5` OffsetFaces 1173/222; `A917FE80` timeline
  group 1061/344; `D3DC9613` RemoveInstance 822/105; `BA3059E4` PasteBodies 731/115;
  `AE12AD3F` RectangularPattern 675/71; `1C037A07` Hole 667/194; `56225BC7`
  ComponentFromBodies 663/158; `4A782808` RemoveBody 593/120; `65CA3206` Split 485/180;
  `D1728651` Mirror 467/191; `584D9526` Thread 416/124; `21B67709` MoveFace 397/96;
  `E3849A15` Revolve 388/152; `11F1A5CE` CircularPattern 326/135; `21E03EC1` Ground
  305/162; `71BBEDD5` MirrorComponent 163/58; `F4163A07` Draft 137/54; `E8063467` Shell
  125/72; `FCBB1707` Sweep 97/46; `99F6967E` base mesh feature 93/23; `02E8AA49`
  JointOrigin 93/40; `D45FD6C4` Scale 90/39; `0EE4A83E` Canvas 88/44; `C3A9ECCE` Emboss
  85/59; `F193B033` Box 85/35; `B6678572` Loft 83/53; `8ACBA2E5` ExternalDerived 81/42;
  `2C122D9F` SurfaceDeleteFace 80/7; `E8816367` RectangularComponentPattern 78/17;
  `6AA4C36C` Cylinder 76/32; `1339A425` Decal 75/14; `B1E5B971` DerivedBaseFeature 69/30;
  `73615646` Pipe 69/24; `6C90740C` Form 66/32; `359F7902` Align 65/22; `803DEC43` WorkAxis
  54/31; `5F40832C` WorkPoint 47/15; `D0F69AAA` GeometricRelationship 44/10; `B0EEF272` PCB
  40/36; `7C5886AE` SplitFace 37/8; `85B1FC69` CircularComponentPattern 36/13; `29098FE8`
  MotionLink 30/16. Rarer (26 and fewer), by their name text: `1589BC73` SurfaceOffset,
  `D2BCAE08` SurfaceExtend, `FF1741AE` SurfaceTrim, `BB4EDD5D` SurfaceRuled, `82824A10`
  CopyPasteMeshes, `1CF7B9E3` sheet-metal bend, `E9290048` SnapFit, `13BE0EF0` Torus,
  `49004167` BoundaryFill, `68691143` MeshRepair, `74479086` MoveBody, `04CA8901` Lip,
  `BE693D4C` MeshReduce, `99F375B3` unfold group, `827B3935` a package's custom feature,
  `8DBAF917` (no name, 11).
- **Within reach**: the feature list holds only Sketch and Extrude in 49 designs (all of
  one component; streams 3: 9, 4: 10, 5: 9, 8: 21; 13 are one sketch and one extrude);
  in 34 of them every extrude is one side by a distance with a profile that is read
  ("Extrude", "Checked by volume");
  with Fillet and Chamfer 128; with WorkPlane, Hole, Revolve, Shell, the patterns, Mirror
  and Combine 191. 1079 designs have an extrude; 380 of them also a BaseFeature. Smallest
  samples: stream 3 design 15 of `out/fusion-extracted/641992bb91ff0366c027` (230 objects)
  and 16 of `a26a26d5165a618d0db8`; stream 4 `BooleanAdjacent.f3d` of
  `AutodeskAILab__Fusion360GalleryDataset/tools/testdata/common` (13 `Boolean*` files
  there); stream 5 design 21 of `09a07846423dc09621de`; stream 8 design 1 of
  `c548c7cd1103f0e1a0e4` (351 objects) and 13 of `43c180f4a9531a95f395`.
- **Timeline group** `A917FE80`: `00 00`, u32 its number, `00`, u32 count and references
  to its features (which the feature list also holds, so the list is flat), a byte and a
  u32, its name. Seen on `Lego.f3d` and `PrintNC-V3.0.f3d` only; the byte may say
  collapsed.
- **State of an item** `6CCF41D5`: after a reference, pairs of (reference to an item or
  part, u64); the u64 are times in microseconds since 1970 (`78 b5 3b c0 c4 3b 06 00` =
  August 2025), by the look of it when each was last computed.
- **Open: suppression and the marker.** Leads: of the 19 bytes after a sketch feature's
  name (u64 number, u32 0 of the empty name, 7 bytes) the bytes 16 and 17 are 0 in nearly
  all and 1 in a few (byte 16: objects 8888, 191446 of design 1 of `1ee532c776f0d6cff8ab`;
  byte 17: 7639 of design 7 of `946b88961450785ccaed`, the folder whose creation items
  showed "not in effect" flags; `kbd67-case-minimalist-v7.f3d` 372137); the item flags of
  "The timeline" (`01 01`). The object `12D00AC0` of the owner (40 bytes: `00 00`, a u64,
  a reference to the owner) holds 0 in 1259 designs and a large value in 579
  (154618822666 = u32 10 and u32 36 in `Roof+Mounted+Solar+Panel+Array+IND.f3d` with 48
  features): not a plain position. No design known to be rolled back is in the corpus;
  one made on purpose (a feature suppressed, the marker moved) would settle both.
- **Base feature** `D7015B81` (7352): not read. It is what a body that no feature
  computes hangs on (imports, direct edits); a design with one cannot be all history.

#### Parameters

Parameter identity is the `7A6A3D31` object's id in its own design's MetaStream index.
A component history selects parameters from that same design-wide object table; it does
not create another parameter object for a shared dependency. The namespace is the member
design, so ids and names alone cannot identify parameters across the members of an F3Z.

One object `7A6A3D31` for each parameter, user or model: 128,993 read, 25 not (samples of
the misses: design 54 of `641992bb91ff0366c027` object 703, `Afterburner_Assembly.f3d`
30338). 1334 designs have parameters, 317 have user parameters.

After the header (19 bytes): `lead` bytes; s16 the comment; u32 the number N; a reference
to its parameter item (**null = a user parameter**, 4272); s16 **the expression** as typed
(`6 mm`, `35 °`, `0.5 * d21`, `Panel_Width - ( 50 mm + 50.8 mm )`, `0.10 "`, `'text'`);
`mid` bytes; s16 the role; from class version 7 one more s16 (empty in all but 365); s16
**the unit** (`mm` 87592, `deg` 27481, empty 9076, `in` 3849, `cm` 551, `Text` 365, `m`
51, `rad` 10); s16 **the name**; f64 **the value**; `00`; a reference to the container
`B0556F58`. The object ends there.

| Class version | `lead` | `mid` |
|---|---|---|
| 5 | 3 | 5 |
| 6 | 7 | 5 |
| 7 | 8 | 9 |
| 8 | 8 | 10 |
| 9 | 12 | 10 |
| 10 | 12 | 11 |

- **Value**: in cm for a length and in radians for an angle, whatever the unit text
  (`35 °` → 0.6108...); a `Text` parameter has 0. Checked: value = number × the unit's
  factor for every expression that is a plain number with its unit (mm 78667, deg 26885,
  in 3342, cm 551, m 51, none 8624: all). 10,809 expressions are not plain numbers (567
  designs); the value is still the evaluated one.
- **Name**: a model parameter is `dN` with N the number field (115368) unless renamed
  (9348); a user parameter has its name and the role `User Parameter` (in the language of
  the design: `Benutzerparameter`, `Parámetro de usuario`).
- **Role** says what the parameter drives, with a counter at its end in sketches
  (`Linear Dimension-2`): Linear Dimension 23324, TaperAngle 16281, AlongDistance 15672,
  Diameter Dimension 8152, alignAngle and alignOffsetX/Y/Z about 4814 each, Radius 4754,
  TangencyWeight 4236, Distance 2345, Radial Dimension 1649, countU 1647, Side1Offset
  1626, Angular Dimension 1283, ProfileOffset 1274, AngleZ 1258, HoleDiameter 743,
  TipAngle 743, HoleDepth 676, AgainstDistance 572, Side2TaperAngle 470, AlongAngle 393,
  TotalAngle 363.
- `lead` and `mid` are zeros in nearly all; `lead` holds a small number (0 to 6) from
  class version 6 and `mid` a 1 in its last or second-last byte on user parameters. Not
  understood (favourite, or shown in the list, would fit).
- **Parameter item** `D91D429C` (120648; `A085449A` 3829, `E5460B7B` 235): a reference to
  the feature that owns it, f64 the value again, a reference to the parameter, u64 the
  number, then references to feature, state and item list. **A feature or a sketch
  dimension names its parameter through its item**: the feature's object holds references
  to its items, each item one to its parameter, and the parameter's role says which input
  it is. A sketch feature lists the items of its dimensions.
- **Table** `E276745D`, one for each component: after a list of references, (s16 name,
  reference to the parameter) for each. Samples with user parameters and expressions:
  `Wallet_Exercise Challenge_CAD.f3d` (object 178), `PrintNC V4 Metalcutter
  V4.0.39-B1.f3d` (190, 2758), `Roof+Mounted+Solar+Panel+Array+IND.f3d` (197, 202, 203).

#### Sketches

- **Current sketch frame** `F47A46FB-DA27-4AFA-8A72-1B38FA596E23`,
  class version 0: referenced by the sketch `44A64366`. After its header:
  `00 00`; flag `01` for identity or `00` followed by 16 f64 by rows;
  `00`; component reference; end. In stream 8, lengths 34 (identity) and
  162 (matrix). The 12 frames in the scoped pegboard API capture agree with
  `sketchToModelSpace` for origin and both axes. The six symmetric extrudes
  have obsolete in-plane translations in `7B6C3C2D`; the current frame's
  translations are zero in those axes. Read the current frame when present,
  not the feature's construction placement. Seven simple histories with
  these frames match stored volume/area/bounds/COM and rebuild at 1.1 length.

- **Sketch feature** `8DA771B7`: the list of its parameter items, a reference to the
  sketch `44A64366`, a reference to its placement `7B6C3C2D`, an s8 GUID, the list of its
  parts (the plane selection `5A1BF548`, the placement, the items), its name (above), its
  states, and an f64 that looks like the seconds it took to compute.
  Its planar body-face support is a direct `5662F619` v3 selection with flags
  `0x21`, otherwise the same recipe/query/body-record prefix as an extrude's
  face selection. Its explicit owner ref is the sketch feature. Projected curves
  use other selections with `0x81`; do not confuse those with the support face.
  Pegboard router sketches 562603/562808/563055 have support selections
  562607/562812/563059 and local planes z=11.998751387 mm. These planes must
  follow the prior face when its height dimension changes, rather than staying
  at the saved creation placement.
  Their `7ACC2A03` v3 recipes have the same alias-group/key/maker/instance/root
  layout as bounded-face recipes, with the label `face_recipe_data` (rather
  than `bounded_face_recipe_data`). For 562610/562815 the alias is key `5`,
  maker 4177, instance 0. Preserve uniqueness when resolving that alias.
- **Sketch** `44A64366`: attributes; s16 an id text (`1_198`); the list of its
  constraints; the list of its dimensions; a reference to the sketch feature; the list of
  its entities (points, curves, dimensions); a reference to `5275CBA4`.

- **Sketch rules, stream 8 (pegboard v245)**: constraint `60403D47` version 3
  begins after its header with `01`, u32 operand count, then (local entity ref,
  u32 attachment selector) per operand; `01`, u32 attribute count and the usual
  attributes. After those: local sketch ref, u64 kind, u32 entity count, local
  entity refs, `00`, end. The two operand lists contain the same entity multiset,
  not necessarily in the same order. Matching source `pt_tag` / `crv_primary_id`
  with the full Fusion API capture proves 10,864 unambiguous rules: coincidence
  `0x1`, concentric `0x4`, parallel `0x10`, perpendicular `0x20`, horizontal
  `0x40`, vertical `0x80`, tangent `0x100`, symmetry `0x400`, equal `0x800`,
  midpoint `0x1000`. Horizontal/vertical may name one line or two points.
  The source sketch references these objects explicitly.
- Point `C2CEDAE7` v11: the eight bytes between its adjacency reference and xyz
  have the observed local-point form `[0,0,0,0,1,0,pinned,0]`. The origin form is
  `[0,0,0,1,1,1,0,0]` with xyz zero. In towel245xd115, endpoints 870290/870292
  are fixed, while 870298/870300/870308/870338 are free. Source midpoint,
  perpendicular, coincident and concentric constraints and three dimensions
  constrain them. Points with equal xyz remain distinct entities. Following the
  endpoint refs of a v2 line, construction is byte 7; following the centre ref
  of a v0 circle it is byte 9 (zero-based). API comparison confirms all 26,279
  lines and 1,749 full circles in the capture. Earlier bytes describe other states;
  in particular line byte 3 is not the construction flag.
  An arc's centre ref is followed by its end and start point refs (e.g. arc 453:
  centre 450, end 444, start 442); a full circle has two null refs instead.
  After these three refs the common curve fields have construction at byte 7.
  Validate all three source positions against centre and arc endpoints.
  `pinned` does not establish that the user applied Fix: gas-lighter points
  311868 and 311905 have byte 6 = 1 while Fusion API reports both `isFixed`
  and `isReference` false. Their outline lines 311872/311907 have common
  flags `00 00 00 01 01 00 00 00` and `EntityGenesis = 0`; manually drawn
  lines 516590/516724 have `00 00 00 01 00 00 00 00` and genesis 2.
  These earlier outline points move after the upstream chamfer edit while
  the sketch frame stays still. The dependency represented by these states
  still needs decoding; pinning saved coordinates preserves only the snapshot.
  Point 309831 has another unread form `00 00 00 01 01 00 00 00` and genesis 2.
- **Dimensions**: diameter `664AD49F` v0 and linear `8C780195` v3 have one local
  parameter-item ref. Immediately before it is a u64 dimension mode; immediately
  after: u32 entity count, local refs, `00`, a second normal object header for
  the same id, and its sketch ref. The final ref is the same sketch. Diameter
  mode `0x10000` names one circle (402 cases). Two-point linear modes `0x4000`
  aligned, `0x400000` horizontal, `0x800000` vertical are independently confirmed
  by point coordinates and parameter values (1,173, 15 and 21 two-point cases).
  Other modes include other operand kinds and are not treated as two-point
  dimensions. The parameter item belongs to the sketch feature, with role
  Diameter/Linear Dimension. Reference/driven-dimension layouts remain open.
- **Placement** `7B6C3C2D`: 16 f64, a matrix by rows (world = M · (x, y, z, 1): the
  origin is M[3], M[7], M[11], the x axis M[0], M[4], M[8], the y axis M[1], M[5], M[9]).
  **Absent as bytes when it is the identity** (the object is 128 or 129 bytes shorter:
  231 against 360 in stream 8), as an occurrence's transform is. It starts at offset 49
  to 51 in streams 3 to 5 and at 55 in stream 8; the tool finds it by its last row and
  its orthonormal axes. Sample on XZ: design 3 of `43c180f4a9531a95f395`, object 214:
  x = (1, 0, 0), y = (0, 0, −1), so the normal is +Y.
- **The plane it was made on**: the selection `5A1BF548` (s16 `$`, s8 GUIDs of the
  component, a reference to the frame). The frame `CC54ECAD` holds at offset 22 nine f64:
  origin, u, v of the selected plane (orthonormal in 4251 of 4251), and leads through
  `CB4F4CC2` to `90055C05`, whose u64 at 21 is the object id of the plane. Origin planes:
  XY u (1,0,0) v (0,1,0) 1938; XZ u (0,0,1) v (1,0,0) 581; YZ u (0,1,0) v (0,0,1) 393; 1292
  other planes (construction planes: the same class with an origin). **The frame's u and
  v are not the sketch's axes** (on XZ the sketch's x is (1,0,0)): the placement matrix
  is. Open: 487 sketch features have a selection without a frame and 6146 none that the
  walk over references found (a sketch on a face would be one case; not looked at).
- **Entities** carry attributes (s8 name, s8 `IntrinsicMetaTypeuint64`, u64); the fields
  start after the last attribute. Coordinates are cm in the sketch's system.
  - **Point** `C2CEDAE7` (783,779; subclass 1798): attributes `EntityGenesis`, `pt_tag`;
    a reference to `362B7EC3` (which lists the curves at the point); 8 bytes; 3 f64 x, y,
    z. Holds for class version 11 on every stream. **Class version 10 (stream 3 only,
    19663 points) has another layout, not found** (offsets 0, 4, 5, 8, 9, 12, 16 after
    the reference tried against the lines).
  - **Line** `DCA267ED` (313,358): attributes `crv_primary_id`, `crv_secondary_id`; class
    version 2: 12 f64 = start, end − start, unit direction, normal (0, 0, ±1); class
    version 1: 9 f64 (no normal); then a reference to its end point and one to its start
    point. Checked against the points (start = start point, start + vector = end point):
    version 2 301,323 of 301,323; version 1 3788 of 3788 on stream 3 with points of
    version 11 and 3481 of 3486 on stream 4.
  - **Circle and arc** `F0130424` (224,853): 12 f64 = centre, normal, reference
    direction, radius, start angle, end angle (0 and 2π: a full circle, 71,189; arcs
    157,956; counter-clockwise about the normal from the reference direction, not checked
    against a solid), then a reference to its centre point. Centre = centre point in
    219,033 of 219,033 on streams 4 to 8.
  - Not read: spline `D82E012F` (42,354; a knot list is visible), ellipse `FF23079A`
    (2746; centre, axes, two radii and angles by the look), `111A78C2` (22), `EE518F9E`
    (10), `CC039B2C` (1), the subclasses of line and point (which may be construction or
    projected geometry: open), and the extra attributes `PCBCurve`, `PCBLayer`, `PCBLoop`.
  - 172,741 of the 532,757 points of stream 8 have z ≠ 0: projected or 3D geometry, not
    looked at. Which entity is construction geometry is not found.
- **Constraint** `60403D47`: a list of references to its entities, a u64 attribute, a
  reference to the sketch, a kind code (`40`, `80`, `01` seen; not settled), the
  references again. **Dimension** (`8C780195`, `664AD49F`): f64 the value, a text (`Ø`,
  `6 mm`), a reference to its parameter item, references to what it measures. Neither is
  decoded to a rule: a sketch can be written from its entities' coordinates, fixed.

#### Tracked edge selections and chamfers

`0D57BD2F` stores each selected outline followed by a list of its constituent
regions, each with the same loop/curve-piece record encoding. These are actual
selected subregions, not additional outlines to discard: pegboard pieces 508137
has one 9-record outer outline and two regions with 7 and 4 records. The regions
name the dividing curve as well. Their oriented boundaries retain the sides of
each source line/arc and distinguish the two regions when an outer curve alone
would select only a fallback union in SolidCraft.

`F757D611` version 2 is a chamfer. Its active input block is a u32 count,
that many references to edge sets `0D383DB2`, then the same count and references
to their profiles `2CA5A1CD`, in the same order. The later parts list repeats
these objects among other kinds; it is not the active input block. Reject a
missing or ambiguous block rather than collecting every referenced profile.
Unknown layouts remain explicit refusals; a different Boolean flag does not
by itself establish a different layout.

`0D383DB2` version 2 after the header: `00 00 chain flipped 00`, reference to the first
parameter item, reference to the second item (null for equal distance), u32 mode
(1 equal distance, 2 two distances), reference to the edge profile, reference to
the face profile (one is null in the cases read), `00`, u32 set number, `01 00 00`,
reference to its state, `00`, reference to the chamfer, second header of the same id,
reference to the component's item list. The equal-distance parameter's role is
`Distance`; the two-distance roles are `Distance 1` and `Distance 2`. An equal
distance on a face uses the face-profile field, not the edge-profile field.
`chain` and `flipped` are boolean bytes. Controlled box archives exported through
Fusion's API with distances 2 and 5 mm, chain false and flip false/true differ
at prefix byte 3 (`00` / `01`). API normals and bevel rails establish that
unflipped distance one lies on the face whose coedge is not opposed to the
selected edge; flipped swaps these faces. The source edge's topological
direction, rather than its curve's arbitrary parametrisation, determines this.
API reference: [addTwoDistancesChamferEdgeSet](https://autodeskfusion360.github.io/FusionAPIReference/Fusion_API_Documentation/files/ChamferEdgeSets_addTwoDistancesChamferEdgeSet.htm).

An edge profile `2CA5A1CD` starts with `00 00`, u32 count and references to
`5662F619` selections. Selection version 3 starts with `00 00 00 00`, a reference
to recipe `7ACC2A03`, u32 1, two s16 GUIDs, u32 2, u32 1, u32 geometry count,
references to tracked geometry, u32 body count, references to `D26351F0` body
records, u32 selection flags. The cases used here have one geometry, one body
and flags 8 (edge); face and name-only selections are not substituted by edge
picks. The body's and selection's component owners must agree with the feature.

Tracked geometry belongs to module EntityTracking, base `518AD6D6`. Version 0,
after the header and `00 00`:

- `50AEE8B4`: six f64, start and end-minus-start in component coordinates, cm.
- `B0B3FA59`: twelve f64, centre, unit normal, unit reference direction, radius
  in cm, start and end angles in radians. The second in-plane direction is
  normal cross reference. These are the actual selected curve, not a BREP cache
  body's bounding box. A full-circle interior pick can use the half parameter,
  although Fusion's `pointOnEdge` may pick the opposite point on the same circle.

Both end with `00`, a reference, `00 01`, a reference, then end of object.
Null tracking references give a 74-byte line; local references can give 84 or
94 bytes. The reference encoding follows the design stream version.
Examples: pin-for-hook selector 453979 refers to line 979233, start
(0.27, 0.22, 0), vector (0, 0, 0.9), giving pick (2.7, 2.2, 4.5) mm.
For captured chamfer inputs, 2804 line/arc half-parameter picks agree with API
picks within 1e-5 mm. Closed-circle picks need not be the same parameter point.
`C46D3EEB` keeps a naming query, not these geometry fields; `98E8921B` and
`2319971D` are other curve kinds and are not read by the line/circle rule.

**Input entity tracking in `.smbh`.** `ATTRIB_CUSTOM-attrib` with kind text
`FPM_tracked_attrib_def` has the usual attribute header (reference, int, next,
previous, owner), then that text, s32 1, s32 the `5662F619` selection object's id.
The owner is the actual selected edge or face. In the pin blob the four edge
markers are 453979, 453983, 453987, 453991; face marker 454003 points to the face
selected by the second chamfer set. These attributes occur in the saved history,
before the chamfer consumes the input topology, even when absent from the final
model. Restore the model just after the unique step that adds that marker,
by undoing newer record replacements, to read the marked entity. A missing or
ambiguous marker must be refused. This is a source selection lookup, not a rule
for importing historical bodies as current assembly bodies.

**Oriented input edge adjacency.** The restored selected SMBH `edge` record
has start vertex, start parameter, end vertex, end parameter, a coedge reference,
curve reference and curve reversal. The coedge and its partner name the same edge
and must form a reciprocal pair with opposite reversal flags. Each coedge owns a
`loop`, whose third reference owns a `face`. These are the two input faces at the
selection creation state, not the bevel faces in the final solid. Keep the
coedge reversal with each oriented supporting surface; do not infer an ordering
from the face's record number, name, or proximity to a final cached solid.

#### Rectangular feature patterns

`AE12AD3F` version 0 references one `EA0E146E` version 3 definition and one
input profile `2CA5A1CD`. In a feature pattern the profile's selection list is
`5A1BF548` objects; each names one `90055C05` version 0 recipe. That recipe is
header, `00 00`, u64 the exact source feature object id, then end. For board
pattern 687 the recipe 701 names extrude 638. This is not a displayed name or
an opaque token comparison.

`EA0E146E` v3, after its header: `01`, u32 2, reference to quantity U item
`A085449A`, u32 0, reference to quantity V item, nine zeros, u32 -1, 24 zeros,
references to distances U and V (`D91D429C`), two zeros, the quantity V reference
again, references to direction U and direction V (`F2A7590D`, V may be null),
u32 participant count and body-record references, u32 0, u32 0, u32 2,
u32 entity kind (1 features, 2 bodies), u32 -1, **u8 distance mode: 1 extent,
0 spacing**. This mode agrees with all 108 available API records (7 extent,
101 spacing); the entity kind is independent of the distance mode.
Next are u32 map count and (u64 element key, u64 cached-body key) entries,
u32 element count and `AD719C1A` references, quantity U reference, parent
pattern reference, input-profile reference, four trailing zeros. The default
unsuppressed element count is U*V. Non-default flags or layouts are not decoded.
`AD719C1A` v0 is header, `00 00`, u32 element key, definition reference, end.
The cached-body map can retain more entries than the current element table:
pattern 225851 has eight map entries but six current elements. Only the latter
table and live U/V quantities describe the current grid. Map entries are 16 bytes,
including when the high 32 bits of a key are zero.

`F2A7590D` v2 starts with `00 00`, u32 geometry kind (8 edge, 16 axis),
six f64: component-space origin and direction (cm for an edge's finite vector).
The normalized direction agrees with the captured API direction. With no V
direction and U not parallel to Z, V is normalized(global +Z cross U). This
agrees with all 134 nonvertical implicit-V patterns in the full capture, including
225967 and 345151 whose U vectors slope in Z. The vertical case is not decoded.
Quantity roles are `countU` and `CountV`, distance roles
`uSpaceDistance` and `vSpaceDistance`.

Body patterns (entity kind 2) use `9716F783` v1 selections. After their header:
two zeros, u32 N, N pairs (u64 maker, u32 subkey), `7ACC2A03` recipe reference,
u32 1, two s16 component GUIDs, u32 2, u32 1, u32 0 geometries, u32 1 body,
`D26351F0` body-record reference, u32 8. The later state and owner fields still
reference the pattern and its component. Selection 52687 names body record
51588; pattern 52676 copies this body, not its last feature's incremental tool.

`D26351F0` v2 is header, `00 00`, s16 body GUID, `00 01`, reference to
`D3937028` body object, reference to its creating feature, another object header
with the same id, owner `C3423E04` reference, end. Record 51588 names body object
51583 and creating new-body extrude 51535. A new-body extrude with one body record
therefore binds one exact source body object to one native output body. A body
pattern uses this identity only if that creator has already been decoded;
multi-body creators and unbound copied bodies are not guessed from body names.
Several profile regions can form that single body. The native seed must remain
one body; an ambiguous native result must not be selected by its display order.

Fusion and SolidCraft need not split an analytic curve into the same edges.
For base-for-hook chamfer 8481, source arc 450649 spans 120 degrees of the
5 mm circle. SolidCraft splits this arc into two 60-degree edges at its periodic
seam. The source midpoint lies on that seam's axial edge, so using it directly
chamfers the wrong edge and loses another 11.223452254 mm3. Resolve native
edges by endpoints, interior sample and arc length covering the source curve's
whole parameter interval, without gaps or overlaps; store each native edge's
persistent name and its own interior pick. Rebase feature ids in persistent
names when inserting the checked history into the assembly.
For a face-selected chamfer set, the selection denotes the whole face, including
edges that an earlier set has introduced. In pin-for-hook 453975, the second
set selects bottom face 454003. Chamfering the four vertical corners in its
first set changes the bottom rectangle into an octagon. The second set therefore
needs all eight current boundary edges, not just the four original straight
edges. A planar face may be bound by its exact supporting plane within the
identified source body only when that native face is unique. Its current edge
names identify the full perimeter; seams adjacent to the same face twice are
excluded. Multiple coplanar candidates must be refused.
This does not make sequential native chamfers equivalent to Fusion's atomic
multi-set corner handling. A 5.4 x 4.4 x 9 mm pin with 0.2 mm vertical-edge and
bottom-face sets gives 18 native faces when all eight current bottom edges are
used, but volume 212.74620913899938 mm3 and area 217.24605481358884 mm2.
Fusion stores 212.74933333333334 mm3 and 217.2657963683 mm2. Selecting only
the four original bottom edges gives 14 native faces and 212.752 mm3 instead.
Neither variant passes the stored-solid check; do not fit a distance or relax
the tolerance to accept it. The current mapper retains its conservative refusal
when the original selected curves are no longer present after an earlier set.

The missing material in the four-original-bottom-edge variant is four corner
tetrahedra, 0.0006666666667 mm3 each. At an orthogonal convex vertex, write the
three equal-distance edge offsets as a (XY), b (XZ), c (YZ). Their bevel planes
meet at ((a+b-c)/2,(a+c-b)/2,(b+c-a)/2). The Fusion corner face joins
(0,a,b), (a,0,c), (b,c,0), rather than retaining that intersection vertex.
For a=b=c=0.2 this is x+y+z=0.4. Cutting these four triangular corners from
the sequential pin gives volume 212.7493333333334, area 217.26579636825522 and
18 faces in SolidCraft 0.57.0, matching the stored Fusion body. The construction
uses three point-driven sketches attached to original named vertices, and a
through-all planar-profile cut. Its coordinates are expressions of the original
set parameters; the two sets keep independent sizes. No fitted distance is used.
The rule applies only to three straight mutually perpendicular edges at an
axis-aligned bounding corner, selected by different active sets, when the saved
body explicitly contains the triangle through those three offset points.

#### Constant-radius fillets

`A07D5F17` v2 fillets have after the header: byte 0, byte F (0 or 1,
four zero bytes follow F=1), u32 set count and local `4A557CE2` references.
Then bytes `00 00 00 00 01 01 00 00 00 00 00 00 00 00 00`, the same
profile count and local `2CA5A1CD` references in set order. Only this active
list defines the sets; later cached references are not extra sets.

`4A557CE2` v10 constant-radius sets have after the header bytes
`00 00 00 00 01 00 00 01 00 00`, a local profile reference, 23 zero bytes,
local radius parameter-item reference, u32 0, u32 set index, local tangency-weight
parameter-item reference, u32 0, end. In fillet 1014967 the one set 1014968
selects profile 1014969, Radius item 1014992 (d2364, 2 mm), and TangencyWeight
item 1014989 (1). Fusion API identifies this as ConstantRadiusFilletEdgeSet
with four vertical edge picks. All 21 fillets in pegboard use this set layout,
including active multi-set lists with different radii (fillet 6980 has ten sets).
The selection profiles and their `5662F619` edge selections have the same
layout as chamfer edge profiles, but their owner reference is this fillet.

#### Offset construction planes

`D869265F` v2 starts, after the object header: `00`, byte F (0 or 1,
with four zero bytes after F=1), `01`, u32 definition kind, `01`, reference
to its `8D424E29` geometry, reference to its `7B6C3C2D` placement.
Kind 0 is an offset plane (173 of the 216 pegboard planes); kind 3 is a
midplane, and other kinds remain undecoded. Offset plane 7731 selects geometry
43 through `5A1BF548` -> `90055C05`, with one `D91D429C` AlongDistance
parameter 7733 (`d102`, 33.9 mm).

The selection's `CC54ECAD` v0 starts with three zero bytes after the header,
then nine f64: origin, u, v in component coordinates (origin in cm).
154 offset-plane selections in pegboard have this frame and select origin-plane
geometry 43 (`8D424E29`, owned by `2972A3B8`). Their selected frame is origin
(0,0,0), u=(0,0,1), v=(1,0,0), normal +Y. The plane's placement origin equals
the selected origin plus AlongDistance times its normal, with the same axes.
Plane 7731 therefore has origin (0,33.9,0) mm. This identity is checked before
using an offset definition; a saved matrix alone does not prove its dependency.

A sketch selecting that plane names its geometry object, not the timeline feature:
sketch 7759 selection 7763 recipe 7766 stores u64 7730, which references plane
feature 7731. Geometry 7730 is owned by the plane container `A8635B5F`; its
last reference is not the feature link. Placement 7739 is owned by the component
items container and also explicitly references 7731. Its sketch axes can differ
from the plane's axes. To use a native
construction-plane reference, transform the fixed sketch curves into that plane's
2D frame, including arc orientation under reflection. Profile source curve ids
and senses continue to identify those transformed curves. This supports changes
to the plane offset without retaining the sketch's old world placement.

#### Named face selections and profile faces

`7ACC2A03` v3 recipes start with two zero bytes, u32 1, u32 3, u32 group
count. Each group starts with u32 alias count, then that many names: s8 key,
u32 flags (0), u32 maker count, maker-count u32 maker ids, u32 instance.
These are groups of aliases, not a type number followed by one name. Recipe
619010 has 15 groups, its first with seven aliases, including key 5/maker 4738,
key 9/maker 4738 and key 3/maker 4754. After the groups: u32 0, s8 recipe kind.
`bounded_face_recipe_data` starts with u32 the selected group index, then u32 -1
and its boundary recipe. For 619010 the selected group is 0.

ASM face `ATTRIB_CUSTOM` / `generic_tag_attrib_def` stores the corresponding
aliases. After the common attribute head (including owner), text the kind,
integers 3,3,-1, text `generic_tag_attrib_def `, integer tuple count. Each
face tuple has kind 1, 2 or 3, text key, integer flags 0, integer maker count,
maker-count integers, integer instance. Match key, makers and instance exactly;
kind 1/2/3 does not belong to the design recipe's name. The measuring-tools
blob has on face 985 the attached attribute 1579 with tuple kinds 1,3,1;
kind 3 carries key 124, maker 6724 and instance 0 in the same tuple layout.
Read only attributes
reachable from the face's current attribute-chain head, not detached attributes
that remain in the history stream.

Extrude 618996 is a 5 mm distance join whose profile selects face 619007 through
recipe 619010, with source body record 618278 / body object 618273. Its blob's
current body key is 744. No FPM marker 619007 exists, and that consumed input
face's aliases no longer occur on body 744 in the current state. Rewind the
record replacements newest-first and resolve the first state where the selected
alias group identifies one reachable face of that same body record. Multiple
faces at the first matching state are ambiguous; do not search farther back for
a convenient singleton. Input faces read from such a state are dependencies,
not additional current bodies of the imported assembly.

An input face must subsequently match the native preceding geometry before it
can become an associative face profile. A stored final face or a numeric outline
is not a substitute for that dependency.

For these whole-face extrude profiles, `5662F619` v3 starts after the header:
four zero bytes, local recipe reference, u32 1, two s16 component GUIDs,
u32 2, u32 1, u32 1 geometry, local geometry/naming-query reference,
u32 1 body, local `D26351F0` reference, **u32 65**. This flag is not 16,
the value seen in chamfer face selections. Selection 619007 uses 65.

#### Extrude extents

For one-sided ToEntity extents (`c=1`) in pegboard, the first input reference
is `0897AF07`, followed by byte 0 and the taper parameter item; the offset
parameter item follows the target profile and u32 2. The direction triple
ends three bytes before the extent reference (distance extents use one or two).
The target `2CA5A1CD` and its `5662F619` selection use flag **17**, as opposed
to **65** for the extruded face profile. Both identify an exact source body
through `D26351F0`. Extrude 619358 selects target profile 620067 / selection
620070, body record 618278 in its own component, with Side1Offset d868_1_1_1
(-1 mm). Fusion API confirms ToEntityExtentDefinition and this offset.
Of 55 first unread ToEntity headers after the fillet decoder, 33 targets
belong to the same component and 22 to another component. The latter require
an assembly dependency; their saved target point is not a fixed distance.
For a planar ToEntity target the dependency is its supporting plane. A later
cut may pierce that face while its exact generic aliases and plane survive;
its saved final boundary need not be the input boundary before the ToEntity
operation. This differs from a face profile, which requires the entire input
boundary. Resolving a native target therefore requires one oriented plane in
the identified native body, never a nearest-face pick among several candidates.

`DD405BC2`, 16186 in the corpus (15193 in a feature list; the other 993 are not explained:
deleted features or those of other lists). Sample fully walked: object 374 of design 1 of
`c548c7cd1103f0e1a0e4` (class version 8).

- **Header**, from offset 19: `00`; a byte F; when F = 1 four more bytes (zeros); then 1
  byte (class version 5), 2 (6 and 7) or 3 (8: `00 00 01`, the last two also `00 00` and
  `01 00`); **u32 a, u32 b, u32 c**; 5 or 6 bytes (`00 01 00 00 00 00`); **3 f64, a unit
  vector: the direction** in the coordinates of the component; 1 or 2 bytes; then the
  reference to the first parameter item. The header is 53 bytes in most of class version
  8 (10,051), 52 in versions 6 and 7, 51 or 47 in version 5; longer ones (59 to 104
  bytes) hold a reference or a GUID text before a, b, c or between c and the direction
  (extents to an object, a start offset from an object). `tools/fusion_history.py` reads
  a, b, c in 15280 of the 16186 and the direction in 13221.
- **a, the operation**: 4 = a new body (a body record `D26351F0` names the extrude in 4393
  of 4395), **1 = join, 2 = cut**, 3 not proved (intersect by elimination). Over the 15193
  listed extrudes: 4: 3666, 1: 4560, 2: 6088, 3: 20, header not read 859 (nearly all with
  a ProfileOffset). Join and cut are settled by volume ("Checked by volume" below): in the
  designs of sketches and one-side distance extrudes whose profiles are read, the sum of
  profile area × distance with + for 4 and 1 and − for 2 is the stored volume in 12 of the
  16 files that hold a 1 or a 2 (9 different designs; 3 of them hold cuts, 5 cut extrudes),
  and with the signs of 1 and 2 swapped in none. Samples: `extrude tool v1.f3d` (4, 2, 1:
  235.619 − 90 + 3.534 = 149.153 cm³), design 14 of `edf9aa4b088a5212c9fc` (4, 1, 2, 2),
  design 29 of `4c2028a7ea375de7ae2f` (4, 1, 2, 2), design 4 of `946b88961450785ccaed`
  (4, 1). The `Boolean*` files of the gallery dataset hold only 4. 3: the smallest designs
  that hold one have 13 features and more (`DecorativeVase.f3d`, `Exercise11 Vase.f3d`,
  `Powersports Water Pump Assembly.f3d` 18299): no volume could decide it
  (`docs/TEST-FILES-WANTED.md`).
- **The distance's sign and the direction**: the body of a one-side extrude lies from the
  sketch plane to plane + distance × direction, the distance with its sign. Checked on the
  box of the stored body in the designs of one sketch and one new-body extrude: 13 of 13,
  and the direction is the sketch's normal (the placement's third column, or +Z with no
  placement) in all 13. A negative distance: design 4 of `946b88961450785ccaed` (−4 mm
  along +Z: the body is z −4 to 0; the join of 9 mm then z 0 to 9), design 7 of
  `33077559a6a90050cd05`. In the validated designs: new body d > 0 in 37, < 0 in 2; join
  d > 0 in 17, < 0 in 2; cut d < 0 in 5 of 5 (a cut made from a face of the body goes
  against the normal).
- **b, the sides**: 1 = one side (13430; roles AlongDistance, TaperAngle), 2 = two sides
  (456; AgainstDistance or Side2Offset with Side2TaperAngle; design 7 of
  `a1509ac8f21d558b353d`, object 5470), 3 = symmetric (448; one AlongDistance, or the
  TaperAngle alone in 29: symmetric through all).
- **Symmetric (b = 3): the distance is the whole length or the half, a field says which.**
  The reference that stands 34 bytes behind the header's end (to the extent object) stands
  a second time 69 bytes behind it; the u32 12 bytes after the start of that second
  reference (offset 152 of the object in class version 8 with a 52-byte header; 2 bytes
  later in class version 5) is **1 = the distance is the whole length** (plane ± d/2) or
  **2 = the distance is each side's** (plane ± d, the body 2·d long). Checked on the
  stored box of designs with one extrude: 1 → the box is d long in 5 of 5 (design 3 of
  `43c180f4a9531a95f395`, d 79 mm; `Railstops_x6`, `mini12864_spacer`, designs 7 and 103 of
  `fc149a5a...`), 2 → 2·d in 5 of 5 (`probe_retainer_bracket`,
  `rail_installation_guide_center_x2`, `Design 10 v1.f3d`, `exhaust_filter_mount_x2`,
  `belt_clamp_x2`); class version 5 with 1 → d in 4 of 4 (`7-2`, `7-3`, `7-4 Example
  File`, `6-9 example file`). Over the symmetric extrudes with c = 2: 1: 137, 2: 247, 0:
  17, not found at that place 18. A one-side extrude has no such field at that place.
- **c**: 2: 12340, 1: 1184, 0: 810. With b = 1 it goes with the roles: 2 ↔ AlongDistance
  (11482: the plain distance), 1 ↔ Side1Offset (about 1100: to an object), 0 ↔ the
  TaperAngle alone (241: all) or Side1Offset (108). With b = 2 mostly 0. So **the kind of
  the first side's extent: 2 a distance, 1 to an object, 0 all** fits; not checked against
  a solid, and the 108 and the two-sided ones are not explained. An implementation takes
  b = 1, c = 2 with the roles AlongDistance + TaperAngle and nothing else as "one side,
  distance".
- **Roles of an extrude's parameters**, over all: AlongDistance + TaperAngle 12793;
  Side1Offset + TaperAngle 1306 (an extent to an object, with an offset); AlongDistance +
  ProfileOffset + TaperAngle 952 (start offset); AgainstDistance + AlongDistance +
  Side2TaperAngle + TaperAngle 389; TaperAngle alone 271 (to or through all);
  ProfileOffset + Side1Offset 259; Side1WallThickness in a thin extrude.
- **After the header**: the reference to the distance's item, a reference to `0897AF07`,
  `00`, the taper's item, ..., a reference to **the profile** `2CA5A1CD`, a reference to
  the body record `D26351F0` when it makes a body (s8 GUID, a reference to the body
  `D3937028`, one to the extrude), an s8 GUID, the list of its parts, the name, states
  and times. With no body record there is `9716F783` (6148; the bodies it changes would
  fit: not read).
- **Profile**: `2CA5A1CD` → the selection `4BD53E5A` → the pieces `0D57BD2F`. `5662F619`
  (2211) stands in for or beside it when the profile is not sketch curves (faces): not
  read.
  - **Which sketch**: the selection holds, after its GUID text, an s16 of digits (the
    sketch's id text, `1_198`): the number after the `_` is the object id of the sketch
    `44A64366`. The curves a piece names are those whose last reference is that sketch
    (a `crv_primary_id` is unique in a sketch only).
  - **Pieces object**, after the s8 name: `00 00`; a reference to the selection; **u32
    the number of entries**; each entry = one **outline** (the selected regions merged),
    u32 n, n **regions** (the outline's single faces); after the last entry 19 bytes (the
    second header). An outline or a region = u32 the number of loops, the loops; a loop =
    u32 the number of records, the records, **one byte: 01 an outer loop, 00 a hole**.
    All 13168 pieces objects of the 2382 designs parse so to their end.
  - **Record, 40 bytes**: u32 kind (3: 277489; 2: 19695, streams 3 and 4 only; 0: 17: no
    difference in meaning found), u64 the curve's `crv_primary_id`, u64 the curve's
    `crv_secondary_id` or 0 (0 in 278610, set in 18591), **u32 sense, u32 piece, u32
    pieces**, u64 0.
  - **Piece and pieces**: the curve is cut where the other curves named in the same loop
    meet it (crossing, touching or end on it); the parts are numbered from 1 along the
    curve's parameter (a line from its start; an arc counter-clockwise about its normal
    from its start angle); `pieces` is their number and `piece` the one meant. A full
    circle cut n times has n parts and part 1 is the one that holds its angle 0, unless a
    cut lies at angle 0. An uncut curve has 1 of 1.
  - **Sense**: 1 = the piece is run along the curve's parameter, 0 = against it (0:
    156360, 1: 140841). The records of a loop are **not in order**: chain them by their
    end points. Run so, **the material is to the right**: an outer loop runs clockwise
    and a hole counter-clockwise seen from the sketch's +z (7 of the 9721 read
    profiles hold an outer loop that runs the other way: take the flag, not the turn).
  - **Counts**: entries in an object 1: 9815, 2: 1744, 3: 380, 4: 628, more: 601;
    regions in an entry 0: 22397, 2: 2290, 3: 935, more: 1567, never 1 (an outline of one
    region stores none); loops in an outline 1: 22223, 2: 3813, 3: 314, more: 839; outer
    flags in an outline exactly 1: 26978, more: 211 (regions that do not touch), none 0;
    in a region 1: 23324, 0: 6 (all in object 235181 of design 8 of
    `e9f0e066150def5c563b`); the outer loop is first in 26946 outlines and later in 650.
  - **What a profile is**: the sum of its entries' outlines; an outline is its outer
    loops less its holes. **Several profiles of one extrude are several entries**; a
    region bounded by curves of several sketch loops is one loop whose records name
    pieces of each (the cut numbers above); circles inside a selected plate are hole
    loops (a plate with 7 holes: object 381 of design 1 of `c548c7cd1103f0e1a0e4`, 1
    entry, 8 loops, 3 regions, 653.2008 mm³ = stored).
  - **Traps found**: (1) sketch curves lying exactly on each other give a record each in
    one loop (`BooleanAdjacent.f3d`: 5 records for a rectangle): keep one of pieces with
    the same ends and middle. (2) An outline can hold the same loop twice (design 33 of
    `968bf7af111cbf3b6328`: outer loop and hole each twice; counted once the area is
    1.0134352 cm², × 6 mm = 608.06 mm³ = stored; 121 read profiles hold one): count
    equal loops once. (3) The regions say the same as the outline: their areas sum to
    the outline's in 2090 of the 2264 profiles where both are read (174 differ: not
    looked at; the outline is what the volumes confirm).
  - **Over the 12203 profiles of the listed extrudes** (lines, circles and arcs in the
    plane, the rules above): 9721 give an area. The others: the loop does not chain 892;
    a curve id not among the sketch's entities 661 (projected geometry or a curve of a
    class not read: not looked at); a spline or an ellipse 443; the loop is not closed
    176; the cut count differs from the record's 264; a curve off the plane 46.
    **Not worked out**: lines that overlap in part (`BooleanOverlap3Way.f3d`: one curve
    twice in a loop with opposite senses; `BooleanSeparate.f3d` object 713), which is
    the first lead for "does not chain" and for the differing cut counts (cuts by curves
    outside the loop would be the second); samples: design 4 of `21f736adf7a654743a23`
    (4 profiles), design 2 of `946b88961450785ccaed` (552), design 7 of
    `be3fb4177f31d1bea2e2` (621). A profile that fails any of this is not written.
- **Checked by volume** on the 49 designs whose feature list is sketches and extrudes
  only (`autodesk2sc FILE --check` gives the stored volume): in 34 every extrude is one
  side, a distance, with its profile read; Σ ± area × |distance| is the stored volume to
  1e-6 in 28 (16 of the 18 with new bodies only, 12 of the 16 with joins or cuts; some
  are copies of one design: `4-3` = `4-5 Sample File.f3d`, design 13 of
  `641992bb91ff0366c027` = 48 of `a26a26d5165a618d0db8` = 13 of `cf946d50375d1a5db81a`).
  The sum is only the volume when a join does not overlap what is there and a cut lies
  wholly in it.
- **Checked by the solids** (`fusion_core::history`, each design alone through
  `autodesk2sc FILE -o DIR` and through the plugin, the same on both): SolidCraft builds
  from the sketches and extrudes exactly the stored solids (body count; volume, area,
  bounding box and centre of mass of each body) in 28 of the 49. That holds the sketch's
  placement, the direction rule (the header's direction times the distance's sign), the
  three operations and the profile's regions together, which the volume sum does not.
  The other 21, by the first thing that stops them: 9 whose solids are not carried over
  when the member design is opened alone (`root-occurrence`: nothing to check against;
  all members of a `.f3z`), 5 with a profile of faces, 3 with a header that is not read
  (`Design 2 v1.f3d`, `Design 22 v1.f3d`, design 37 of `be3fb4177f31d1bea2e2`),
  2 with a line of subclass `16DEFC4D` (designs 2 and 5 of `946b88961450785ccaed`; what the
  subclass adds is not read), 1 with a line that leaves its sketch's plane (design 7 of
  `cdd00e3067bc49fe6fc5`), and design 3
  of `33077559a6a90050cd05`, whose history builds the 20 mm square of its stale profile
  and not the stored 40 mm one. 3 more designs hold sketches and no extrude. 14 of the
  52 are `.f3d` files (9 come in as history); the others are members of `.f3z` archives,
  which open as designs of several components.
- Not matched by volume:
  - design 3 of `33077559a6a90050cd05`: the profile is a square of 2 cm (curves 103,
    105, 107, 108), the stored body 40 × 40 × 1.6 mm; lines 302 to 324 have object ids
    above the extrude's 255. The sketch was changed after the extrude and the pieces
    kept the old ids by the look: **a profile may be stale**; not explained.
  - design 24 of `641992bb91ff0366c027` (= 17 of `a26a...`, 25 of `cf94...`; stream 3,
    2 entries): stored 1264.27 cm³ = 1254 + 34.2329 × 0.3, the profile read gives
    6.846571 (a fifth) and the distance 0.2. Not explained.
  - design 37 of `be3fb4177f31d1bea2e2`: joins that overlap; the sum is not the test.
  - design 33 of `968bf7af111cbf3b6328`: the repeated loops above (matches once they
    are counted once).
  The 15 others: a profile not read (8) or of faces (6) in most; else a start offset, a
  symmetric extent or an extent through all.
- **Checked by box** on the designs with one sketch, one extrude and one body (53): the
  box of the sketch's lines and circles swept by the distance against the body's box is
  equal in 27 of 32. The 5 others: design 21 of `b697c35e3c816fd2ad83` has sketch curves
  outside the profile (the profile's 636.167 cm² × 3 mm is the stored volume); design 33
  of `968bf...` likewise (above); designs 12 of `a1509ac8f21d558b353d` (Fillet,
  OffsetFaces), 29 of `b5492214701c95e8efee` (Fillet) and 11 of `be3fb4177f31d1bea2e2`
  (Thread, modelled) have features after the extrude that change the body.

### Other designs (a `.f3z`)

- `Manifest.json` of the `.f3z` is `{"root":"<guid>.f3d"}`: the design to open.
  `DesignDescription.json` holds the graph of the designs with their URNs and names
  (`designObjects`: `relativePath`, `displayName`, `about`, `lineage`); not needed below.
- An occurrence of another design refers to object 3 of that design (its root component)
  with the design's key. All 3885 keys are in the MetaStream's list of other designs, and
  the occurrence's second text is that entry's first GUID.
- The entry's URN leads to the member: it is the `versionUrn` of a design in the referring
  design's `RedirectionsStream.dat` (1033 of 2386 entries; `targetFileName` is the member),
  or one of the `OldVersionUris` in a member's `Properties.dat` (734), or its id is that of a
  `lineageUrn` in the redirections (87). By one of the three, 3883 of the 3885 occurrences
  reach a member of their `.f3z`. 532 entries reach none; all but two of them are entries no
  occurrence uses.
- The other design's bodies are in its own blobs; the referring design holds none for it
  (53 designs have an empty `Breps.BlobParts`).

### Bodies

| Class | GUID | Module |
|---|---|---|
| body | `D3937028-C20C-4E65-B010-94AD418A5C20`, versions 10 to 19 | Body |
| body container | `CD57BC48-50EC-47DC-975A-FB6DEA72F4DA`, version 4 | Body |
| names a `.smbh` | `74CA4562-59F8-4C97-8AD1-F8297C21F9AA` | Body |
| names a `.smb` | `40DCC3F41D-E94F-B3B1-3E95-9B6ABE572C` (written so) | Body |
| box of a body | `702B9CD2-537C-429E-8CC4-22BEEEB98C37` | Scene |
| root `BodiesRoot` | `A2EDAFD4-B122-49CC-AF09-96BE5C57A89D` | Body |

The chain is body object, blob object, container, component:

The first body-reference list of the version-4 body container is the current
body catalogue, whereas the blob's key/object table also includes consumed bodies.
Verified on pegboard v245 against Fusion 2707.1.23 API: intersecting this list
with each blob table gives all 230 current bodies in all 206 components (229
solids and one surface). Hidden bodies are included. Hammer selects one of three
blob entries; leg pegboard 01 hole selects three of four, including hidden Body42.
The catalogue prefix after the object header is: s8 label; byte 00; flag 00/01
(when 01, u32 zero); byte 00; u32 allocation ordinal; u32 count; `count` normal
references. Later fields are not fully decoded: do not substitute the final list,
which differs for mesh/surface cases. Keep the original blob table size when
selecting `.smb` record offsets: filtering keys must not move the table
origin within the blob. A missing catalogue must be reported rather
than interpreting every cached blob entry as current geometry.

- A component has two or three **containers** (2 in 1223 designs, 3 in 1068). A container
  ends with a reference to its component (55884 of 55977) and refers to one blob object.
- A **blob object** is: header; `00 00`; in the `.smb` class a reference to an object of
  class `E55D0457-...` (a list of u64 0, 1, 2 ...: not decoded); **u32 count, then (u64 key,
  u64 the id of a body object)**; a reference to its container; `00`; **s16 the member name**
  `BREP.<guid>.smbh` or `.smb` in `Breps.BlobParts` of the same asset folder (empty when the
  container has no blob: 24258 of 55787 in 2336 designs). 55884 of 55964 read to the last byte (80 not, in
  the two designs of stream version 2, read with the reference form of version 3; with the
  plain form the two of design 8 of `out/fusion-extracted/5aa75ed4fac99dc7476a` read, and
  the 78 of `ArduinoUno_AutodeskFusionFile.f3d` have a byte `01` more in front of the first
  reference: not read). Every blob member of the design's folder is named by
  one in 2335 of 2336 designs; the named member exists in all but 6.
- The key is **the identifier of the body in the blob**. In a `.smbh` it is the second
  field of the `body` record: the keys are exactly the identifiers of the blob's bodies in
  3143 of 3199 blobs (a quarter of the corpus); in the other 56 every key is such an
  identifier and the blob holds further bodies. Sample: `Powersports Water Pump
  Assembly.f3d`, `BREP.0957e3de...smbh`, bodies 7, 8, 6, keys 6, 7, 8. In a `.smb` the keys
  are 0 to n-1 (all 19602) and the bodies' identifiers are -1 in 5109 of 5970 blobs; the
  count of keys equals the count of `body` records in 4630, none is listed in 690, they
  differ in 650. Where a `.smb` has identifiers they are not the keys (6 of 6 blobs of a
  twelfth of the corpus have a key that is no identifier).
- **In a `.smb` the keys count the blob's last bodies**: key k is the `body` record k + (the
  blob's bodies - the listed keys), so the k-th when the two counts agree; the bodies a
  blob holds beyond the listed ones come first. Shown by the box each body object stores
  (next point) against the box of the vertices of the body read, on every sixth design of
  the corpus (the blobs of components without a history, the bodies that are closed):
  with as many keys as bodies 1656 of 1671 bodies lie in their box (896 fill it on four
  sides or more), with one body 650 of 675; with more bodies than keys 73 of 73 counted
  from the end and 2 of 66 counted from the start. In all nine such blobs looked at the
  one body more is the first and is not closed (`a3.f3d` of `davinciucberkeley-collab__DBF-VTOL`:
  13 bodies, 12 keys; design 95 of `out/fusion-extracted/fc149a5a7d76ad524c1d`: 2 and 1).
  Blobs with more than one body beyond the keys, or with fewer bodies than keys, were not
  looked at one by one.
- A **body object** refers to the container of the blob object that lists it (109330 of
  109343) and to one box object. Of 109683 body objects 109343 are listed by exactly one blob
  object, none by two, 340 by none (23 designs). A body object also refers to another body
  object (a `.smbh` body to a `.smb` body of the same component, which then has the same
  matrix and box; not followed further). The rest of the object is materials and
  appearance (GUIDs, `PrismMaterial-018`); from version 19 its first text is `0_<id>`.
- A **box object** (133 bytes, 261 with a matrix; in stream version 3, where a reference
  carries its class, 213 and 341): header; `00 00`; u32 2; u32 2; a reference to an object of
  class `A9DCF6C1-617C-4F65-8302-C6F3A9EBBC4C`; u32 3; a reference to one of class
  `2343B7AB-A2E0-4C66-8B74-99A05E4C670B` (both Scene; both end with a copy of what follows);
  28 zero bytes; **a byte: 1 = no matrix, 0 = 16 f64 follow, a 4x4 matrix M by rows, its
  translation in the fourth column in centimetres, last row 0 0 0 1** (the occurrence's
  form); **6 f64, the box: maximum x y z, minimum x y z, centimetres**; a byte 1. The empty
  box is maximum = -DBL_MAX, minimum = DBL_MAX (the `.smb` bodies of
  `out/fusion-extracted/040eadeda5f3f45a1708/7.f3d`). 109841 box objects, one not read
  (stream version 2); 12605 hold a matrix, in 439 of 2346 designs. Of the matrices of the
  listed bodies 4774 turn, 2881 only shift, one is not rigid, none mirrors.
- **A body lies where the blob's current model has it. The box and the matrix are what the
  design keeps for its display, and neither is a check of the body's place.** Every listed
  body of the corpus that has a lump and vertices (a component's `.smbh`, else its `.smb`;
  blobs above 150 MB left out: 840 bodies), the box against the box of its vertices:

  | The box object | `.smbh` | `.smb` |
  |---|---|---|
  | no matrix, the box holds the body | 37552 | 19511 |
  | no matrix, the box lies apart | 1332 | 0 |
  | no matrix, the empty box | 56 | 0 |
  | matrix, the box holds M x body | 5838 | 463 |
  | matrix, the box holds (inverse of M) x body | 408 | 318 |
  | matrix, the box holds the body as it is | 167 | 152 |
  | matrix, the box holds none of the three | 310 | 0 |

  So of the 7888 `.smbh` bodies outside their box, 6246 have a box that is the body's moved
  by M or by its inverse. M is not a motion still to apply to the blob's body:
  - **The blob's history holds the motion already.** `hydrogel_seeding_mould_5mm_diameter
    v8.f3d` (`SerioLab__SOL3D`; two bodies, key 2 with M = a turn and a shift of 17.5, 0,
    6 mm): M times the body five steps back in the blob's history is the current body, and
    the box is M times the current body, the motion a second time. On every sixth design
    M moves an earlier state of the body onto a later one for 81 bodies (2 by the inverse);
    895 bodies have one state only and 283 have no two states M apart.
  - **The display scene has the body where the blob has it** ("The display scene" below; 274
    designs have one). Bodies with a matrix whose box lies apart: for 1546 a body of the
    scene is the blob's body as it is (its edges' boxes fill the box of the vertices), for
    134 the scene has one there and one moved by M or its inverse, for 1 only one moved by
    the inverse (key 107 of `out/fusion-extracted/f11ff61387ddd594e9b3/2.f3d`, where the
    scene's body at the blob's place is grouped with edges at the origin), for none only one
    moved by M; 2072 are not matched (hidden, or the edges' boxes are not the vertices').
    With a matrix and the box around the body: 127 as the blob has it, 7 both, 60 not
    matched. No matrix, box apart: 25 as the blob has it, 38 not matched. The control (no
    matrix, the box holds the body): 6835 matched, 5234 not.
  - **The preview image shows it** (`Previews/small.png` against a wireframe of the vertices
    as they are, moved by M and by the inverse): the hydrogel mould (the two parts 2.5 mm
    apart as in the blob, not 20 mm); `out/fusion-extracted/968bf7af111cbf3b6328/14.f3d` (a
    stepper motor of four bodies, compact as in the blob; its boxes are the inverse of M
    times the bodies); designs 105 and 187 of `fc149a5a7d76ad524c1d`; `7.000 HS Shaft.f3d`
    of `VEX-CAD__VEX-CAD-Fusion-360-Library` (lying as in the blob, taking the home view).
  - In the scene the body's transform is the identity; M is there only as f64 in the
    body's node data, beside a box (114 of 178 different matrices of the 243 designs with a
    scene below 12 MB; one is also a scene transform as f32: design 110 of `fc149a5a7d76ad524c1d`).
- **What M is, is half known.** The text `DcMoveFeatureMetaType` is in the stream of 264 of
  the 439 designs with a matrix and of 28 of the 1907 without (`DcPasteBodiesMetaType` 98
  and 25, `DcExternalDerivedFeatureMetaType` 48 and 12): M is the sum of the motions the
  timeline gave the body, kept beside it. It is not always in the blob's history: design
  46 of `out/fusion-extracted/9edd175c9209f8c6817a` (one component, one body, only a base
  feature, one state; the box 131.7 mm apart in y) and the shaft (a Move feature; no state
  of the blob has the turned body). Whether the box is M times the body (most), the
  inverse times it, or the body's own is not told by anything found.
- **The box is not always of the body's shape.** Of the bodies with a matrix whose moved
  body is outside the box too, on every sixth design, 833 have a box of the body's size
  elsewhere, 74 fit a box elsewhere and 10 have another shape (keys 12 and 14 of
  `out/fusion-extracted/09a07846423dc09621de/11.f3d`; key 7 of the shaft). Without a matrix
  the box lies apart for 1332 bodies, not explained: key 3 of
  `be3fb4177f31d1bea2e2/10.f3d` (the box 27 x 9 x 9 mm at the origin, the body 6 x 4 x 27 mm
  elsewhere: a derived body, `DcDerivedBaseFeatureMetaType`), `ee21fb41775594f51cd7/7.f3d`,
  key 45 of `31dcfa06e9a983d63bbc/7.f3d`. The box seldom holds an earlier state of the blob's
  history (10 of 169 on every sixth design; 4 of 1261 with a matrix).
- A blob object also lists bodies that are empty now (no lump: 32; a tool body a combine
  used up, key 13 of `09a07846423dc09621de/11.f3d`).
- **Name**: a body the user named has the name as s16 near the end, after two references
  and in front of four f32 (`Body1 (Context1)` in the 2026 file). Default names (`Body1`) are
  not stored: `Lego.f3d` holds no text `Body`. Where the number of a default name is, and a
  reader of the name's place, are open. Visibility was not found.
- `BodiesRoot` lists body objects, of either kind of blob; it is absent in 399 designs and
  empty in `Lego.f3d`, so it is not the list of a design's bodies.

**Which bodies are a component's.** By component (those with a named blob):

| `.smbh` lists bodies | `.smb` lists bodies | Components |
|---|---|---|
| yes | yes | 9256 |
| yes | no | 2386 |
| no `.smbh` | yes | 6907 |
| no `.smbh` | no | 507 |
| `.smbh` without a body | either | 5 |

- A component without a history has its bodies in its `.smb`, listed.
- A component with a history has its current bodies in its `.smbh`, listed. The bodies its
  `.smb` lists beside them are other body objects and not copies: of 2969 such components (a
  third of the corpus) the boxes of the two sets are the same in 2049, have nothing in
  common in 594, and overlap in the rest (`Dial Caliper Case.f3d`: the same outline, another
  height; `Device Stand.f3d`: one `.smb` body, two `.smbh` bodies that split it). So they are
  taken for the bodies of an earlier step that the history starts from (a base feature, an
  inserted body), which is the reading, not shown on a file with a known timeline.
- Bodies a blob holds and no blob object lists are not bodies of the design: the three
  tubes and eleven open bodies in the `.smb` of `Lego.f3d` (no key at all), the bodies with
  identifier -1 in a `.smbh`.
- So the rule for an importer: for each component, the bodies its `.smbh` blob object
  lists, or without a `.smbh` those its `.smb` blob object lists, each where the blob has
  it; placed by the chain of occurrences from the root. 15 designs have components of both
  kinds (41 bodies that a choice by design leaves out). `fusion_core::design_blobs` is this
  rule; a component that only removed occurrences place is not in the design ("The timeline").

### The display scene

277 designs have `FusionAssetName[Active]/OGS.BlobFolder/OGS/DefaultScene/` with `world`,
`Fusion_mesh_000` and `stream_mesh_000`: what the display drew last. Used here only as a
second witness of where a body is; not decoded beyond this.

- `world` is a tree of nodes with s16 names (`ARenderList`, `GroupNode`, `Component`,
  `Body`, `Faces`, `Face`, `Edges`, `Edge`, `TransformAttribute`, `VisibilityAttribute`,
  `NodeData`, `F360InstanceNode`).
- Each `Edge` and `Face` node holds 6 f64, its box (minimum x y z, maximum x y z,
  centimetres), right in front of the bytes `00 02 00 00 00 04`. They are in the blob's
  coordinates. The `Edge` nodes after one `Edges` are one body (24439 in 274 designs).
- `TransformAttribute`: the s16 name, 4 zero bytes, 16 f32. Around a body it is the
  identity in the shaft sample.
- **The scene holds the placement of the occurrences that are in the design, and of no
  other**: an occurrence's matrix as 16 f32 by columns (translation in centimetres). In
  the 23 designs that have a scene and occurrences their parent does not list, of the
  occurrences with a translation of their own: listed 1705 found and 63 not, not listed 0
  found and 43 not (two more share their matrix with a listed one). Counting the scene's
  `Component`, `Body` or `Edges` names says nothing: they are neither one for each
  occurrence nor one for each component.
- After a body's faces and edges a block named `FusionAssetName` holds as f64 a box and the
  matrix of the body's box object, then an identity.
- `Fusion_mesh_000`: f32 position and normal, 24 bytes a vertex, the blob's coordinates.

### Looked at and ruled out

- The three digits in an object's header are not a version or a type code of the format:
  they are the class's place in this file's class table plus 256, so they differ from file
  to file for the same class.
- The 30 values "like memory addresses" after a `.smb` blob object are the u64 list of the
  `E55D0457-...` object that follows it.
- `ComponentReferenceData.json` (`{}`) and `Manifest.dat` do not name components; no text
  or JSON member of a design lists what is shown.
- An occurrence its parent does not list is not told by its own object: listed and not
  listed ones have the same layout and length, and `ComponentInstancesRoot` names both.
- The occurrence paths and the creation items exist for removed occurrences as for the
  others (a removed one keeps both); only the Remove, the flags and the timeline's list
  tell them apart.
- The transform is not in a separate object: it is in the occurrence, and absent as bytes
  when it is the identity.
- Why a body lies outside the box its body object stores: not the state of the blob's
  history (it is one line, the current model is its newest state, and the box holds an
  earlier state for a handful of bodies); not the blob's `transform` record (the identity
  for the bodies looked at); not the occurrences (0 of 2520 bodies come into their box by
  any chain from the root); not the body's identifier (280 of 1727 misfits where the blob
  holds one body). It is the matrix in the box object ("Bodies").

### Not decoded

History gaps include feature kinds without a decoder, non-planar or cross-component
To Object targets, other chamfer modes and compound corners, variable-radius fillets,
splines, ellipses, sketch points of class version 10, unrecognised constraint/dimension
layouts and projection graphs, reference-dimension states, suppression, base features
and joints. The sections above describe the supported feature and sketch-rule families.
The other segments (`FusionACTSegmentType1`, `FusionBrowserSegmentType1`, `ACT1`)
have the same two streams and were not read. Nothing of Inventor's `container`,
`nodes` or `convert` applies.

## Open questions, in the order to answer them

1. Whether the bodies `design_blobs` gives are the design as the user sees it. A body's
   place is the blob's (section 3, "Bodies"); open there: a design with known coordinates
   of a moved body to close it beyond the display scene and five previews; what decides
   whether a box is M times the body, the inverse or neither; the 1332 boxes apart with no
   matrix and the 310 with one that fits no way (derived and pasted bodies first); the 134
   bodies the scene has twice. Open beside it: blobs outside `FusionAssetName[Active]`,
   hidden bodies (`VisibilityAttribute` of the display scene is a lead), what the first f64
   of a `.smbh` counts (section 2).
1a. Whether a `t_spl_sur` face is carried over (the tag `09` is read).
2. A reference to compare with: a design whose volume is known (a hand-calculated one, as
   Inventor's `seitenteil`).
3. The design streams, what is left of the structure (section 3 has each with its
   numbers): which occurrences and bodies are in the design as the user sees it
   (visibility; a rolled-back timeline, of which no sample is known; the two exceptions of
   "The timeline"; the 97 unread occurrences no list names); the fields of a component's
   list of occurrences; a `.smb` with several bodies beyond its keys; a reader for a body's
   name and for a component's name where the backward search fails (447); the occurrences
   of another design in stream versions 2 to 4 (797 occurrences not read); the 36 designs
   whose design folder is not the active one; a `BulkStream.dat` above 512 MiB (one design:
   the archive reader's limit). Joints are not looked at.
4. The history ("The history": the feature list, the parameters, a sketch's placement,
   points, lines, circles and arcs, an extrude's operation (new body, join, cut), sides,
   direction, distance with its sign, the symmetric measure, and its profile as outlines of
   loops of curve pieces are read). **Imported** (parameters, sketches of lines, circles
   and arcs, extrudes of one side by a distance with a new body, join or cut): 28 of the
   49 designs whose features are sketches and extrudes only give exactly the stored
   solids in SolidCraft ("Checked by the solids"). The feature kinds beside sketch and
   extrude stop far more designs than anything below (`tools/check_fusion.py`, "What
   blocks the most designs (history)"). What is open, in the order to answer it:
   1. Lines that overlap in part in a profile, the loops that do not chain and the cut
      counts that differ (`BooleanOverlap3Way.f3d`, `BooleanSeparate.f3d`; 1332 of 12203
      profiles), and the 661 curve ids that are not among the sketch's entities.
   2. Sketch points of class version 10 (stream 3; 9 of the 49 designs). Lines and
      circles carry their own coordinates, so a sketch can be written without its
      points; only free points are lost, as a named loss.
   3. A stale profile (design 3 of `33077559a6a90050cd05`) and design 24 of
      `641992bb91ff0366c027` ("Checked by volume"): until explained the check against the
      stored solid is what keeps a wrong history from the user.
   4. Suppression and the marker (a design made on purpose settles them; without them a
      history is given only when it equals the stored solids, which the check ensures).
   5. The extents other than one distance: two sides, to an object, start offset, taper's
      sign, `c` against a solid; `a` = 3 (`docs/TEST-FILES-WANTED.md`); a profile of
      faces `5662F619`. The symmetric extent is read and waits only for its turn.
   6. Splines, ellipses, construction geometry (the attribute `EntityGenesis` and the
      subclasses of line and point are the leads), entities with z ≠ 0, a sketch on a
      face (the 6146 sketch features with no plane selection found).
   7. Remaining constraints and dimension variants (a dimension's parameter is known through its
      item), then the next kinds by count: Fillet, Chamfer, WorkPlane, Combine, Hole.
   Ruled out: the plane frame's u and v as the sketch's axes; the owner's table of kinds
   as a count of features; the u64 of `12D00AC0` as a plain marker position; a piece
   record of 36 bytes with three free u32; `a` = 1 as cut and 2 as join (0 of 16 files by
   volume); the gallery's `Boolean*` files for join and cut (new bodies only); one fixed
   meaning of a symmetric distance.

#### Remaining offset sketch dimensions after two-distance chamfers

`8C780195` v3 mode `0x4000` is not limited to two sketch points. Offset
example 516738 in sketch 311026 names line 516724 (`DCA267ED`) and point
311868 (`C2CEDAE7`) after its parameter-item reference. The Fusion API calls
this an offset dimension. The existing two-point distance rule must refuse
this operand pair; it cannot convert it to a point-point distance by proximity.
The same mode also names two lines: 516742 names 516662 and 516722;
516746 names 516631/516660, 516750 names 516593/516629 and 516755 names
311907/516691. Fusion's [addOffsetDimension](https://help.autodesk.com/cloudhelp/ENU/Fusion-360-API/files/fusion_SketchDimensions_addOffsetDimension.htm)
requires a point or a parallel second line and measures perpendicular to the
first line. Parallelism must survive edits; equality of saved directions alone
is not a decoded parallel constraint.
The same sketch has linked offset expressions (`d1300 = d1299`,
`d1301 = d1300`, `d1302 = d1298`) and geometry that follows the earlier body.
A controlled independent edit of the preceding chamfer's second distance moves
its outline endpoint and dependent hole profiles while leaving the sketch frame
unchanged. Reading the whole offset graph and its body references is required;
translating the frozen sketch by a fitted delta is not a conversion rule.
