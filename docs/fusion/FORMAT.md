# Fusion format notes

What this project knows about Autodesk Fusion design files (`.f3d`, and `.f3z`, which projects
publish for designs made of several), stated as facts about the bytes found by studying sample
files. `crates/fusion-core` is written from this document and `MAPPING.md`, and from nothing else.

Studied so far: two files, by their bytes only. Nothing is read by `crates/fusion-core` yet.

## Sample files

| File | Written by | Solid blobs |
|---|---|---|
| `Lego.f3d` | ASM 230.4.0.65535 OSX, May 2024 | 1 `.smb`, 1 `.smbh` |
| `quadruped-v1-urdf-source.f3d` | ASM 231.6.3.65535 NT, April 2026 | 15 `.smb`, 14 `.smbh` |

Both were given by the owner (not in the corpus). `corpus/fusion/curated_seed.md` lists public
projects that publish Fusion files; none is fetched yet and `tools/corpus.py` knows only the
Inventor sets.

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
(`docs/inventor/FORMAT.md` section 6, "The tagged stream"), with these differences:

- No bytes in front: the member starts with the text, and the text is `ASM BinaryFile8`
  (Inventor: `ASM BinaryFile4`).
- The four numbers after the text are 8 bytes each (Inventor: u32): the version (23000 in the
  2024 file, 23100 in the 2026 one, the numbers Inventor uses), 0, a count, and 2 in every
  `.smb`, 3 in every `.smbh`.
- Tags `04` (integer), `0C` (reference) and `15` (enumeration) carry 8 bytes (Inventor: 4).
  Every other tag is as in Inventor.
- The first text is `Autodesk Neutron` (Inventor: `Inventor`). The three f64 after the texts
  are 10, 1e-6, 1e-10 in every `.smb`; in the `.smbh` the first is 40 or 60 (not understood).
- Nothing follows the end marker `End-of-ASM-data`.

Evidence: `python3 -I tools/fusion_solids.py FILE.f3d` walks every blob with that table; all 31
blobs of the two files end exactly at their end marker, and no tag byte outside Inventor's
table occurs (seen: `04 06 07 0A 0B 0C 0D 0E 0F 10 11 13 14 15`).

The record names are Inventor's: `asmheader`, `body`, `lump`, `shell`, `face`, `loop`, `coedge`,
`edge`, `vertex`, `point`, `transform`, `plane-surface`, `cone-surface`, `torus-surface`,
`sphere-surface`, `spline-surface`, `straight-curve`, `ellipse-curve`, `intcurve-curve`,
`pcurve`, the spline kinds (`exact_int_cur`, `blend_int_cur`, `int_int_cur`, `off_int_cur`,
`par_int_cur`, `cyl_spl_sur`, `rb_blend_spl_sur`, `exact_spl_sur`, `VBL_SURF`, `nubs`, `nurbs`,
`nullbs`), `tcoedge-coedge`, `tedge-edge`, `tvertex-vertex`, `ATTRIB_CUSTOM-attrib`, and the
history markers `Begin-of-ASM-History-Data`, `history_stream`, `delta_state`,
`End-of-ASM-History-Section`.

Not checked: that each record's fields are in Inventor's order (only the tags were walked).
A blob holds many `body` records (14 and 25 in `Lego.f3d`, a design that shows one brick; up to
47 in one blob of the other file).

Open:

- Which blob and which `body` records are the design's current bodies, and which component
  each belongs to. The design streams name the blobs somewhere; not looked for.
- What a `.smbh` is beside a `.smb`. Every `.smbh` of the two files holds a `history_stream`
  record and no `.smb` does (15 of 15 against 0 of 16), so a `.smbh` looks like the states of
  the timeline; which one a feature refers to is not known.
- The first f64 of a `.smbh` (40, 60).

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

1. Which bodies of which blob are the design as the user sees it (above).
2. Whether each record's fields match Inventor's: feed a blob to the stored-solid reader once
   it reads 8-byte integers, and measure the STEP in SolidCraft.
3. How components, occurrences and joints are stored; a Fusion design holds parts and
   assembly in one file. What a `.f3z` adds to a `.f3d` (no sample yet).
4. Where the timeline, the sketches and the parameters are in the design streams.
