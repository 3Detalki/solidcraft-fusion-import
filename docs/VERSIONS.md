# Handling Inventor releases

Inventor changes its file format with every yearly release and documents none of it. The importer
is built so that a new release costs a few lines and can never silently produce a wrong model.

## What actually changes

- The container (OLE2 compound file, `RSeStorage`, compressed M/B segment pairs) has been stable
  since Inventor 2009 (database schema 0x1D to 0x1F), with one change found so far: Inventor 2026
  compresses segments with Zstandard instead of zlib. `container.inflate()` tells them apart by
  the stream's magic bytes.
- Node **types** are identified by GUID. A GUID keeps its meaning across releases; new releases add
  new GUIDs for new feature kinds.
- What shifts is the **layout inside existing nodes**: a release inserts a few bytes into a shared
  header (for example every content header grew by 4 bytes in 2024), or appends a list.

## Rules the code follows

1. **Detect the release first.** `container.release()` reads the major number from `RSeDb`
   (28 = 2024; year = major + 1996). Nothing is decoded before that.
2. **One table of differences.** Every release-dependent offset is an attribute of
   `layouts::Layout` (`crates/inventor-core/src/layouts.rs`), with the first release that has it. No decoder contains a release number.
3. **Read from the tail where possible.** Many values sit at a fixed distance from the end of a
   node (a line's root point and direction, a transform, an edge's name key). Those are read from
   the end, so header growth does not move them.
4. **Every decode checks itself.** A node has a known length. A decoder that reads past it, or
   meets a list marker of the wrong kind, fails that node only; the report counts failed nodes and
   names their types. Layout drift shows up as a count, not as garbage coordinates.
5. **The file carries its own answer.** Inventor stores the last computed solid in the
   `PmBRepSegment`. After rebuilding in SolidCraft the result is compared with it (`oracle.rs`, docs/inventor/MAPPING.md "Checking a rebuild").
   A rebuild that does not match is reported as such, whatever the cause.
6. **Verified is a claim with evidence.** `layouts::CONFIRMED` lists only releases for which corpus
   files rebuild and match. Other releases are decoded with the nearest known layout and the report
   says `untested` or `newer than known`.
7. **Unknown is not an error.** An unknown GUID or feature kind becomes a loss item (`dropped`,
   with the feature's name), and the rest of the tree is still imported.

## When a new release appears

1. Add sample files saved by it to the corpus and run `tools/corpus.py run`.
2. The report shows which node types fail to decode. Diff one failing node against the same type
   from the previous release; the inserted bytes are usually obvious.
3. Add one gate to `Layout`, rerun, and add the release to `CONFIRMED` once files match.

Where each release stands is the table by release at the top of `out/check-report.md` after a
corpus run.
