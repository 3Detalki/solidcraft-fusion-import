# Fusion format notes

What this project knows about Autodesk Fusion design files (`.f3d`, and `.f3z`, which projects
publish for designs made of several), stated as facts about the bytes found by studying sample
files. `crates/fusion-core` is written from this document and `MAPPING.md`, and from nothing else.

Nothing is decoded yet. No sample file has been studied.

## Sample files

`corpus/fusion/curated_seed.md` lists public projects that publish Fusion files. None is fetched
yet; `tools/corpus.py` knows only the Inventor sets.

## Open questions, in the order to answer them

1. What container a `.f3d` is, and what a `.f3z` adds to it.
2. Whether the file stores the finished solid of each body, and in which encoding. If it does
   and the encoding is one `inventor-core` already reads (`brep.rs`), that reader, the STEP
   writer and the check move to `autodesk-core` and Fusion gets the exact solid and the
   reference for testing the same way Inventor has them.
3. Where the timeline (the feature history), the sketches and the parameters are.
4. How components, occurrences and joints are stored; a Fusion design holds parts and
   assembly in one file.
