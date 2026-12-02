# Fusion format notes

What this project knows about Autodesk Fusion design files (`.f3d`, and `.f3z`, which projects
publish for designs made of several), stated as facts about the bytes found by studying sample
files. `crates/fusion-core` is written from this document and `MAPPING.md`, and from nothing else.

Studied so far: two files, by their bytes only. `crates/fusion-core` reads the archive and the
solid blobs; nothing is imported yet.

## Sample files

| File | Written by | Solid blobs |
|---|---|---|
| `Lego.f3d` | ASM 230.4.0.65535 OSX, May 2024 | 1 `.smb`, 1 `.smbh` |
| `quadruped-v1-urdf-source.f3d` | ASM 231.6.3.65535 NT, April 2026 | 15 `.smb`, 14 `.smbh` |

Both are corpus files (`corpus/fusion/README.md`): `Lego.f3d` from `seanvelasco/fusion`,
`quadruped-v1-urdf-source.f3d` from `danielzhang122/quadruped-robot` (folder `cad/`), under
`corpus/fusion/files/github/`. The rest of the corpus is not studied yet.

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
- **Two widths.** The blobs of `Lego.f3d` (2024, written on macOS) start with
  `ASM BinaryFile8`: the four numbers after the text and the tags `04` (integer), `0C`
  (reference) and `15` (enumeration) carry 8 bytes. The blobs of the 2026 file (written on
  Windows) start with `ASM BinaryFile4` and are as wide as Inventor's (4 bytes). Whether the
  width follows the release or the platform is not known (one file each). The reader rewrites
  a wide stream into the narrow form first (`brep::narrowed`).
- The four numbers: the version (23000 in the 2024 file, 23100 in the 2026 one, the numbers
  Inventor uses), 0, a count, and 2 in every `.smb`, 3 in every `.smbh`.
- The first text is `Autodesk Neutron` (Inventor: `Inventor`).
- The three f64 after the texts are 10, 1e-6, 1e-10 in every `.smb`. In a `.smbh` the first
  is 40 (`Lego.f3d`) or 60 (the 2026 file), not 10. In Inventor it is the millimetres per
  unit; what 40 and 60 mean is not known, so the reader refuses a `.smbh` (`unit scale 40`).
- A `.smb` holds the current model alone: `End-of-ASM-data` follows its records, with no
  history marker (`brep::Parsed::of_model`). Every `.smbh` holds a `history_stream` record
  (15 of 15 in the two files, no `.smb`).
- Nothing follows the end marker.
- Every `body` record has the identifier -1 (Inventor: the number its body descriptor
  names), so bodies are told apart by their record numbers (`brep::read_bodies`).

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

- **Which bodies are the design.** The closed bodies of `Lego.f3d`'s one `.smb` are three
  small cylinders-with-a-hole (6.3 x 6.3 x 8.1 mm, 4992 mm3 together): the three tubes under a
  2 x 4 brick, not the brick its preview shows. So a `.smb` is not simply "the bodies of the
  design"; the brick itself must be in the `.smbh` or among the bodies read as not closed.
  The design streams name the blobs somewhere; not looked for.
- What a `.smbh` is beside a `.smb`, and its first f64 (above). Its history section looks
  like the states of the timeline; which one a feature refers to is not known.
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

1. Which bodies of which blob are the design as the user sees it, and what the first f64 of
   a `.smbh` means (section 2).
2. A reference to compare with: a design whose volume is known (a hand-calculated one, as
   Inventor's `seitenteil`).
3. How components, occurrences and joints are stored; a Fusion design holds parts and
   assembly in one file. What a `.f3z` adds to a `.f3d` (no sample yet).
4. Where the timeline, the sketches and the parameters are in the design streams.
