# Fusion format notes

What this project knows about Autodesk Fusion design files (`.f3d`, and `.f3z`, which projects
publish for designs made of several), stated as facts about the bytes found by studying sample
files. `crates/fusion-core` is written from this document and `MAPPING.md`, and from nothing else.

Studied so far: two files in detail, and every file of the corpus at the level of the archive
and of the tags of its solid blobs ("The corpus at a glance"). `crates/fusion-core` reads the
archive and the solid blobs; nothing is imported yet.

## Sample files

| File | Written by | Solid blobs |
|---|---|---|
| `Lego.f3d` | ASM 230.4.0.65535 OSX, May 2024 | 1 `.smb`, 1 `.smbh` |
| `quadruped-v1-urdf-source.f3d` | ASM 231.6.3.65535 NT, April 2026 | 15 `.smb`, 14 `.smbh` |

Both are corpus files (`corpus/fusion/README.md`): `Lego.f3d` from `seanvelasco/fusion`,
`quadruped-v1-urdf-source.f3d` from `danielzhang122/quadruped-robot` (folder `cad/`), under
`corpus/fusion/files/github/`.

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
| `Manifest.dat`, `Properties.dat` | not studied |
| `ComponentReferenceData.json` | 2 bytes in the 2026 file; absent in `Lego.f3d` |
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
- Every `body` record has the identifier -1 (Inventor: the number its body descriptor
  names), so bodies are told apart by their record numbers (`brep::read_bodies`).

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
  `fusion_core::design_blobs` is this rule: the blobs with a history when the design has
  any, else all of them. `autodesk2sc FILE --emit step` writes those, for each design of a
  `.f3z` (`fusion_core::designs`).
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
    keeps closed bodies in its `.smb`; that these are its bodies as the user sees them (and
    not, as in `Lego.f3d`, bodies a feature used) is the likely reading for a design with no
    timeline, not shown on a file yet.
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
- **Where the design names its blobs.** `BulkStream.dat` holds each blob's member name as
  UTF-16 text with a u32 character count in front (`BREP.<guid>.smbh`, 46 characters), then a
  u32 3 and three ASCII digits (`282` after the `.smbh` name, `293` after the `.smb` name:
  such a number ends every object around it, so it looks like the object's type), then 8 bytes
  whose first is a small number counting up from object to object. After the `.smb` object
  follows a u32 30 and 30 values of 8 bytes that look like memory addresses
  (`c0 42 c4 0a 00 60 00 00`). Which component an object belongs to is not followed yet.
- One `.smbh` for each component that has bodies is the reading the 2026 file suggests (14
  blobs, a robot of repeated parts); not checked against the design streams.
- No volume from Fusion itself was at hand, so the numbers SolidCraft measures on the STEP
  files are not compared with anything yet.

## 3. The design streams

`MetaStream.dat` and `BulkStream.dat` are not Inventor's segment streams: no text
`RSe Meta Stream Version`, no compressed block. `MetaStream.dat` starts with a u32 length and
the text `Design`, then a u32 36 and a GUID as UTF-16 text of zeros and dashes; it goes on with
triples of a GUID as text ending in `$`, a second GUID, and a short name (`Scene`,
`Component`, `CommonData`). `BulkStream.dat` starts with u32 3, the text `404`, then names with
a u32 length in front (`AssetSettings`), plain f64 and UTF-16 texts (unit names, `Lego v1`).
Its plain texts include `NsCommonData`, `IntrinsicMetaTypeuint64`, `edge_recipe_data`,
`pt_tag`, `crv_primary_id`. Nothing of it is decoded.

So the timeline, sketches and parameters need a reader of their own; nothing of Inventor's
`container`, `nodes` or `convert` applies.

## Open questions, in the order to answer them

1. Whether the bodies `design_blobs` gives are the design as the user sees it: SolidCraft
   has measured one (`Lego.f3d`); a sample of the corpus is next. Open beside it: a design
   with only `.smb` blobs (are those its bodies), blobs outside `FusionAssetName[Active]`,
   hidden bodies, what the first f64 of a `.smbh` counts (section 2).
1a. Whether a `t_spl_sur` face is carried over (the tag `09` is read).
2. A reference to compare with: a design whose volume is known (a hand-calculated one, as
   Inventor's `seitenteil`).
3. How components, occurrences and joints are stored; a Fusion design holds parts and
   assembly in one file. How the designs of a `.f3z` refer to each other (its `.json` members
   and `RedirectionsStream.dat`).
4. Where the timeline, the sketches and the parameters are in the design streams.
