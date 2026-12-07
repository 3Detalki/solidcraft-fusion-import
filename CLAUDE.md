# solidcraft-autodesk-import

Imports the files of Autodesk's CAD systems into SolidCraft: Inventor (parts `.ipt`, assemblies
`.iam`: with their history) and Fusion (designs `.f3d`, `.f3z`: as their exact solids; with
their history when it is sketches and one-side distance extrudes only).

Goal, the same for every system: a design opens in SolidCraft with its feature history, editable,
when that history gives exactly the solid the file stores; when it does not, or is not decoded
yet, with that exact solid. Never a wrong model, nothing lost in silence; every assembly with
each part where the file places it. A system is delivered in that order from the other end:
first the exact solids, then the history checked against them.

## Systems

- One crate per system reads its files: `crates/inventor-core`, `crates/fusion-core`. A system
  has its own docs folder (`docs/inventor/`, `docs/fusion/`: `FORMAT.md`, `MAPPING.md`).
- `crates/autodesk-core` holds what the systems share: the list of systems (`System`: name,
  extensions, whether it imports), the reader of the stored solid's stream (`brep`), the STEP
  writer (`step`, `winding`), their geometry (`geom`, `curve`, `helix`), the regions of a
  sketch that make a profile (`regions`), the work counters
  (`budget`), SolidCraft's measure of a stored solid with the rule that makes it the
  reference (`measure`) and the writer of a design of components, exact solids and placed
  occurrences held by one rigid group (`design`). `inventor-core` re-exports them under
  their old paths. Code moves there from the system that has it when a second system needs
  it, not before; a system crate never depends on another. The shared reader's tests use Inventor fixtures (a dev-dependency on
  `inventor-core`): only bytes cross, the types of the two builds differ.
- One command line (`autodesk2sc`) and one plugin (`autodesk-import.zip`) for all systems;
  they choose the system by the file's extension. The plugin's manifest has an importer entry
  for each system that imports (`System::imports`: both), with its extensions and its own
  options (Fusion: `status_colors` only); a file of another system would be refused by name.
- What this file says below about parts, assemblies, the stored solid, the check and the
  corpus is Inventor's, in force. Fusion follows the same rules (facts first, the reference,
  no silent loss) and gets its own sections as it is decoded; how the plugin opens a design
  is `docs/fusion/MAPPING.md` "The plugin's loop". The corpus has one folder for each
  system (`corpus/inventor/`, `corpus/fusion/`: its lists, and `files/`, never committed);
  `tools/corpus.py fetch [--system fusion]` fetches either, `run [--system fusion]` checks either.

## Rules

- Format knowledge goes into the system's `FORMAT.md` first (`docs/inventor/FORMAT.md`,
  `docs/fusion/FORMAT.md`), as facts about the bytes found by studying sample files. A system's
  crate is written from its `FORMAT.md` and `MAPPING.md` only. Never read, copy from or search
  for other programs that read these formats.
- Every release-dependent number lives in `crates/inventor-core/src/layouts.rs`; those of the
  stored solid's stream, which Fusion shares, in `crates/autodesk-core/src/layouts.rs`.
- Nothing is dropped silently: whatever is not carried over exactly is a loss item.
- Third-party files (`corpus/inventor/files/`, `corpus/fusion/files/`) are never committed.
  Run Python on them with `-I` when it is not this project's own code.
- Test only headless with `solidcraft-cli`. Do not open or change designs in the running app.
- Commit at sensible points without asking: after a finished step with the fast tests passing,
  one topic per commit, in the style already used (`feat(import): ...`,
  `test(inventor-core): ...`, `docs(...): ...`). Push `main` after a commit, also without
  asking (owner, 2026-11-30). A force push needs an explicit request each time; a release is
  made only by `tools/release.py publish`.
- A fix for a GitHub issue gets its own branch and a pull request that closes it. A feature
  a reporter or an outside pull request offers is built here from our own reading of the
  bytes, never from their code. A comment on an issue needs the owner's word.
- Only the newest SolidCraft release is supported (0.57.0 since 2026-12-06: design document
  `solidcraft/77`, plugin interface `craft:plugin@0.2.0`, capabilities `formats@0.2` and
  `evaluate@0.2`). `tools/release.py` reads the version and that list from this sentence. When
  SolidCraft updates, move to the new version; keep no compatibility code for older ones.
- **One release per SolidCraft version.** A session's start runs `tools/release.py status --hook`
  (`.claude/settings.json`); a line from it starts the release round of `docs/RELEASING.md`
  before other work. The agent decides itself when the round is finished and publishes without
  asking; `verify`'s checks are the bar. `publish` holds while the repository is private or the
  workflow `Plugin` is off.
- **Docs stay lean** (owner, 2026-11-28). A doc holds what is in force and what the next task
  needs, once, in the one doc it belongs to. No story of how it got there (task labels,
  branches, run-by-run gains, superseded states: git keeps them); delete what stopped being
  true or relevant when you touch a section. The exception is the reverse engineering of the
  file formats: nothing goes that someone writing another importer for one, or going on with
  the decoding, would want. A system's `FORMAT.md` keeps everything found about the bytes with its
  evidence, and the open questions, the leads, what was looked at and ruled out, and the sample
  files that show a case.

## Installing must stay easy

Users install one file: `autodesk-import.zip` through Preferences > Plugins > Install plugin…, then
File > Open. One zip, no build tools, no folder grants, no network. Anything that would add an
approval step for the user is decided with the owner first. Decided so far:

- The plugin sets itself no limit of fuel, time or memory (owner, 2026-12-04): SolidCraft sets
  an importer none but 4096 MiB, and nothing is left out or refused for a file's size or its
  work, except a file as large as that memory. A very large design can take many minutes and
  SolidCraft several GB; only Cancel ends it. The manifest's `runtime.limits` stay as they
  are (other values add an approval step or fail `plugin check`).
- The plugin asks for the `input_folder` permission (one approval at Install): assemblies,
  drawings and the mapping file need it. An importer cannot find out whether it has the approval
  (feature request 22), and a call for a file beside the part without it ends the import with
  the host's message naming the permission. Left so until SolidCraft offers the query: Install
  in the app always approves; only an install by hand, a revoked approval or a command-line
  install without it gets there.
- An assembly's files are read below the folder of the opened file only (the host's limit). A
  file outside it is a named loss with advice; the command line and the batch scripts are the
  way for such assemblies.
- The iProperties mapping is a file `inventor-import.json` beside the parts (no file = default
  mapping; the one beside the opened assembly holds for all its parts), edited with an offline
  HTML page shipped in the release; not fields in the import form.
- Batch import: SolidCraft imports one file per importer call and a plugin cannot list a folder.
  So each release carries `batch/batch-import.cmd` (Windows) and `batch/batch-import.sh` (Linux,
  macOS): `solidcraft-cli` with the installed plugin once per part, `NAME.sc` beside each
  `NAME.ipt`, and `NAME (history).sc` (option `content` = `history`) when `NAME.sc` is the exact
  solid. Nothing is overwritten. The two scripts must behave the same (`tests/test_batch.py`
  against a stand-in for `solidcraft-cli`; CI runs it on all three systems). They go when
  SolidCraft can import several files itself.

## Plugin target

- An importer plugin writes a design file, not commands: a plain `document.json`
  (the version named in "Rules"), accepted without the derived fields (`edge_names`, `edge_refs`,
  `param_names`, `body_names`, sketch `counters`); edges given as points resolve.
- Build: Rust, `wasm32-unknown-unknown`, then `wasm-tools component new`. No WASI.
- Test headless in a plugins folder of the test's own: `solidcraft-cli --plugins-dir DIR exec
  plugin.install` (dry run first for the `approval` and `archive` hashes), then, with the same
  `--plugins-dir`, a script with `file.import`. The user's plugin folder
  (`~/.local/share/solidcraft/plugins`) is never used or changed. `solidcraft-cli plugin check
  ZIP` says what Install would refuse.
- `evaluate` works inside an importer: `stage` a design, then `document.inspect`,
  `inspect.measure`, `model.edges`, `model.faces` and `timeline.roll_to`, nothing else
  (feature request 25, #21712). The limits are in `docs/WORKING-NOTES.md`.
- Assemblies (`inventor_core::assembly_import`, the same code in `autodesk2sc X.iam
  --as-plugin`; the rules are the sections "Assemblies: ..." of `docs/inventor/MAPPING.md`). In force:
  - Each part file once, in one component; one occurrence per Inventor occurrence, nested
    through sub-assemblies. Every occurrence is held by one rigid group (owner: all parts stay
    fixed); constraints and joints sit beside it and act once the user releases a part.
  - In the plugin a part keeps its feature history by the option `content` (`checked` the
    default; owner: users generally want the history) when a part opened alone would keep
    it; otherwise it is its stored solid, named. The command line without `--as-plugin` and
    the corpus run keep the parts as solids.
  - Constraints and joints are written only when they hold where the file places the parts,
    proved by opening the design. Joints on both routes; constraints on the command line only
    (`evaluate` cannot make them).
  - Features made in an assembly are not imported as features; an occurrence they changed is
    placed with the solid the assembly stores for it, weld beads as the one solid stored for
    them. The assembly's own work planes, axes and points are construction geometry, hidden
    where the file hides them.
  - What cannot be read, reached or measured is left out as a named loss.

## The reference is the solid stored in the file

Every Inventor file contains the exact final body (`PmBRepSegment`). The importer decodes it and
writes it as STEP (`inventor_core::reference`). That one piece does three jobs, and the same
three in every system (a Fusion design stores its solids as blobs in the same encoding;
which of them hold the design's bodies is `fusion_core::design_blobs`,
`docs/fusion/FORMAT.md`):

- **Reference for testing.** SolidCraft measures the STEP (volume, area, centre of mass, bodies);
  the rebuilt history is compared with those numbers (`oracle::verdict`, the one comparison for
  the CLI and the plugin). No exports from Inventor are needed or used.
- **Safety net for users.** When the rebuilt history does not match, the design gets the exact
  body as an import feature instead of a wrong model; parameters and sketches are kept, and the
  import report says which of the two happened. The option `content` = `history` gives the
  history all the same (not the default; report item `history-kept`).
- **Self-check in the plugin** through `evaluate` (`inventor_core::selfcheck`, the same code in
  `autodesk2sc --as-plugin`; `docs/inventor/MAPPING.md` "The plugin's loop"): the user gets the history
  only when it equals the stored solid (or matches it within its tolerance) and no lost feature
  counts; otherwise the exact body. A lost feature counts unless the stored solid's own history
  proves that it left every solid of the part as it was; such a feature is named
  (`features-left-out`) and the history is kept. A feature SolidCraft cannot build is left out
  and named; the helps never cost the user the design. When `evaluate` fails: a lost feature
  that counts → exact body, none → history. With no reference the history is given unchecked
  and the report's first item (`history-unchecked`) says so.

A part counts as done only when its rebuilt history equals the stored solid in body count, volume,
area, bounding box and centre of mass. "Rebuilds without error" is not a result. When the stored
solid holds approximated faces (`tolerance_mm` > 0) or SolidCraft reports its edges off their
faces, WITHIN TOLERANCE with no losses is the best it can reach and counts as done; it is still
reported apart from EXACT.

A part whose stored solid cannot be carried over has only the bounding box of its stored vertices
as a check. That check is weak and is labelled "bbox only" everywhere: never call a part correct
on it. The solid reader itself is validated on parts whose history rebuilds with no losses (the
two must agree) and on hand-calculated volumes (`seitenteil` 257026.85 mm³, `verbinder`
312000 mm³, `Heat Ring` 161006.6 mm³).

## How work is organised

- `docs/STATUS.md`: where the project stands, what blocks the most files, what is open. Replace
  it after each full corpus run.
- `docs/WORKING-NOTES.md`: SolidCraft behaviour found by testing, process traps, method. Add a
  line whenever an agent reports a new trap; delete one when it stops being true.
- `docs/roadmap.json`: the plan, in milestones, each usable when done, delivered in order; a
  done milestone stays closed (new work goes into a later one). When a step starts or
  finishes: `python3 tools/progress.py --step TEXT started|done` (`--add-step MILESTONE TEXT`
  for a new one), committed with the change it records. The README's roadmap and
  `docs/ROADMAP.md` are written from it.
- **One task, one blocker, one fresh agent** (`docs/TASK-BRIEF.md`). A task is "add holes" or
  "decode cone faces", not "improve the importer". The agent writes its findings into the docs,
  so the next one starts from them and not from a long conversation.
- **Model choice.** Decoding a new record family from bytes and rules that span sketch, feature
  and stored solid go to the largest model, one such task at a time. Opus gets smaller tasks
  with one question, the evidence named and one set to measure: one extent kind, one flag, one
  refusal, tools, tests, docs. Tasks run in sequence unless the owner asks for speed.
- **A new session for every round of work** (tasks, merge, their samples);
  this file and `docs/` carry the context. Progress is read from `git log` and
  `docs/results.json`, not asked of a running session.
- **Small tests on every change:** `cargo test` and `python3 tools/run_tests.py` (the Python tests,
  six at a time: under two minutes).
- **Stop when the task's goal is met** and report. Do not widen the scope or re-verify what the
  tests already cover.

### The full corpus run is a measurement, not a test

- **One full run per release, samples in between** (owner, 2026-12-05). After a finished task:
  the fixed sample (`--percent 10`) of the system whose crate changed, of every system after
  a change in `crates/autodesk-core`; several tasks then share the one full run of the
  release round (`docs/RELEASING.md`). A sample is never recorded; a result that fell in it
  is looked into before the next task.
- Each system has its own corpus, run and numbers, never one total. Inventor's run is
  described below; Fusion's is `python3 tools/corpus.py run --system fusion --plugin --jobs 4`
  (`tools/check_fusion.py`: each design's solids as SolidCraft reads them, each file written
  as a design and opened, each file through the plugin; report `out/fusion/check-fusion.md`;
  `--only-timeouts --plugin --jobs 2` measures its TIMEOUT files again; a full run is then
  recorded with `python3 tools/record_run.py --system fusion "what changed"` into
  `docs/results-fusion.json`).
- Every run starts in a memory-capped scope of its own, never as a plain command: `systemd-run
  --user --scope -p MemoryMax=14G -p MemorySwapMax=2G python3 tools/corpus.py run ...`. A run
  without the cap filled the machine's memory and took every session down (2026-12-02). A run
  with a plugin stage (`--plugin`) and Inventor's assemblies take `--jobs 4`: six reached the
  cap.
- `python3 tools/corpus.py run --jobs 6` (6 of the 8 cores, never more), in the background,
  never after a single edit. Never wait for it inside an agent turn; `python3
  tools/progress.py` says how far it is. Read only the summary at the top of
  `out/check-report.md`.
- It checks the parts, then every assembly; the two kinds are counted and reported apart, never
  in one total (only the README's picture shows them in one bar: owner, 2026-12-05).
  `--no-assemblies` and `--only-assemblies` take one kind; `--plugin` adds what the plugin
  would give for assemblies (costly, not part of the full run).
- The sample: `--percent P`, or `--sample N` (the same files every time, 10 holds every file
  of 5; `--seed S` is another draw). Give it `--out DIR` to keep the last full report.
- Each file has `--timeout` seconds (default 300); a slower one is TIMEOUT, and so is one
  whose process a signal ended (the kernel at the cap; counted apart). After a full run,
  `python3 tools/corpus.py run --only-timeouts --jobs 2` measures those again on a machine that
  does nothing else; read a TIMEOUT count only after that. What runs out again there is kept:
  the next full run does not start that file, and the passes after it do not ask SolidCraft a
  third time for an input it did not finish twice. `--retry-timeouts` asks everything again.
- SolidCraft's answers are kept in `out/cache/`, so a run after a small change is short; the
  results are the same either way (`--no-cache` asks everything again).
- After every full run: `python3 tools/record_run.py "what changed"` (writes
  `docs/results.json`, `docs/RESULTS.md` and the pictures `docs/img/status-*.svg`; commit
  them all), then replace `docs/STATUS.md`. The owner's page `out/progress.html` keeps itself current.

## Improving the importer

1. `python3 tools/check.py [DIR...] [--sample N] [--jobs J]` (default `tests/fixtures/`; the corpus
   is `corpus/inventor/files`), then read `out/check-report.md`. Each part is EXACT, WITHIN TOLERANCE,
   DIFFERS (which numbers), NO REFERENCE (why the stored solid cannot be carried over), NO SOLID
   (the file holds no solid body and the history builds none; never exact), REBUILD FAILED or
   TIMEOUT. These verdicts are the command script's; beside them the report says what the
   plugin would give (history, import only, exact body, history unchecked). Do not inspect
   parts one by one before reading it.
2. Take the top entry of "What blocks the most parts", or of "What blocks the reference" when
   the task is the stored-solid reader. Pick the smallest part that shows it.
3. Work out the bytes on that part, write the finding into `docs/inventor/FORMAT.md` (and the conversion
   rule into `docs/inventor/MAPPING.md`), then implement it.
4. `python3 tools/run_tests.py` must pass. Record a part in `tests/starter.json` with
   `python3 tools/starter.py --record` only if its result improved; never raise `max_losses`.
5. Run `tools/check.py` again. Stop and report after one blocker: parts EXACT before and after,
   what was added, what is next.

### Assemblies

`tools/check.py --only-assemblies` (`--assembly-sample N`) checks every `.iam`: each
placed body against its part's stored solid moved by its placement, or against the changed solid
the assembly stores for that occurrence. Verdicts ASSEMBLY EXACT / INCOMPLETE (occurrences left
out, by reason) / DIFFERS / NO REFERENCE / TIMEOUT / ERROR, in `out/check-assemblies.md`. Take
the top entry of "What blocks the most assemblies"; compare runs by the CPU seconds in `work`
of `check-assemblies.run.json`. `autodesk2sc X.iam --references | --occurrences | --constraints |
--features [--check]` print what the readers give. The check's rules are in `docs/inventor/MAPPING.md`
"Checking an assembly".

### Fusion

The same loop on its own check:

1. `python3 tools/check_fusion.py [DIR...] [--sample N | --percent P]` (default
   `corpus/fusion/files`), then read the top of `out/fusion/check-fusion.md`. Three stages,
   each counted apart:
   - Each design's solids as SolidCraft reads them: SOLIDS (every solid body carried over and
     read as written), INCOMPLETE (solid bodies left out), NO REFERENCE (SolidCraft does not
     read a blob as written, or a blob cannot be read), NO SOLID, TIMEOUT or ERROR
     (`docs/fusion/MAPPING.md` "Checking a design").
   - Each file written as a design (`autodesk2sc FILE -o DIR`), opened and compared body by
     body: DESIGN EXACT, DESIGN INCOMPLETE (bodies or occurrences left out, by reason), DESIGN
     DIFFERS, NO REFERENCE, NO SOLID, TIMEOUT or ERROR ("Checking the opened design";
     `--no-design` leaves the stage out).
   - With `--plugin`, what the installed plugin gives for each file (`out/autodesk-import.zip`
     imported headless): PLUGIN EXACT, INCOMPLETE, UNCHECKED, DIFFERS or REFUSED beside the
     command line's verdict, and each file where the plugin gives less, with its reason
     ("Checking the plugin").
2. Take the top entry of "What blocks the most designs", or of "What blocks the most designs
   (opened)", and the smallest file it names. While no blocker is the next step, take the
   first open step of the roadmap's Fusion milestone or the first of `docs/fusion/FORMAT.md`
   "Open questions".
3. Work out the bytes (`tools/fusion_solids.py`, `autodesk2sc FILE --emit step | --check`),
   write the finding into `docs/fusion/FORMAT.md` and the rule into `docs/fusion/MAPPING.md`,
   then the code.
4. Run the check again and report designs SOLIDS and files DESIGN EXACT before and after. A
   reason the shared reader gives is Inventor's too: its sample follows.

## Stages

The plan in force is `docs/roadmap.json`. The docs and the code name work by these stage numbers:

1. Parts: core, plugin, stored-solid reader, the check. Closed.
2. Assemblies: (a) occurrences placed, (b) constraints and joints, (c) the results of assembly
   features. Closed; what stays open is in `docs/STATUS.md`.
3. iProperties as SolidCraft design properties, through the mapping file. Done.
4. Publishing: the milestone "Release pipeline: ..." of the roadmap. Done; releases follow
   `docs/RELEASING.md`.
5. Drawings (`.idw`, Inventor's `.dwg`): not started. First find out what the
   file holds and whether an importer may write drawings into the design it returns. Whatever
   is not carried over is a loss item; a check for drawings does not exist yet.
6. Parts, more history: sheet metal, surface features, emboss, coil, sweep kinds, face draft,
   rib, the rest of loft and Split, the features made in an assembly as editable features, the
   smaller gaps of the stored-solid reader. Until then such parts import as the exact solid.
7. Fusion: the milestone "Fusion designs (.f3d, .f3z)" of the roadmap. A design opens as its
   exact solids through the plugin and `autodesk2sc FILE.f3d -o DIR` (`fusion_core::import`,
   `selfcheck`), each body confirmed by SolidCraft; its corpus is `corpus/fusion/`. A design
   of one component whose timeline is sketches and one-side distance extrudes opens as that
   history when SolidCraft builds exactly the stored solids from it (`fusion_core::history`,
   `selfcheck::history`; `docs/fusion/MAPPING.md` "History"). Next is the top of "What
   blocks the most designs (history)" of the check, with `docs/fusion/FORMAT.md` "Open
   questions" item 4.
