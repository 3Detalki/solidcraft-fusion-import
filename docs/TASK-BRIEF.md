# Brief for a single-blocker task

Copy this, fill in the parts in `<…>`, and give it to one fresh agent. Everything under
"Fixed constraints" stays as it is. Pick the task from [STATUS.md](STATUS.md).

---

Project: this repository (Rust workspace + Python tools; imports Autodesk Inventor and Fusion
files into SolidCraft with their feature history, or as the exact solid). System of this task:
`<Inventor | Fusion>`. Read CLAUDE.md first and follow it strictly, then the system's
docs/`<inventor | fusion>`/FORMAT.md and MAPPING.md, and docs/WORKING-NOTES.md. The brief below is
worded for Inventor, which has a check and a corpus run; for a Fusion task replace its steps and
its goal by what CLAUDE.md "Improving the importer" says for Fusion, and name the files to
measure on.

State: `<one or two lines: what is carried over, last full run's numbers>`. The last full run is
out/check-report.json (list of parts with `result`, `loss_items`, `features`, `stored`, `built`).
Read it with a script; never rerun the full corpus.

## Your one task: `<blocker>`
`<What is lost today: the loss code and message as they appear in the report, how many parts.
What is already known (FORMAT.md section). What is out of scope.>`

1. Pick the smallest parts where this is the only feature-level loss; cover releases ≤2018, 2019,
   2022 and newer if present. The stored solid is the ground truth (`autodesk2sc part.ipt --emit step`,
   and `stored` in the report).
2. Write the facts into docs/inventor/FORMAT.md, the rule into docs/inventor/MAPPING.md, then implement. Both
   writers (command script and design document) must emit the same thing
   (tests/test_document.py).
3. What cannot be mapped exactly becomes a named loss; never a silent skip, never a substitute
   that builds a different body.

## Goal (stop here and report)
From the report assemble a narrow set (this blocker is the only feature-level loss) and a wide set
(any part with it), as symlink folders in scratch. Measure before and after with
`python3 tools/check.py DIR --out <scratch dir>`, plus `--sample 300` on the corpus against
out/check-report.json: 0 regressions. Record one or two small parts in tests/starter.json with
`python3 tools/starter.py --record`; do not raise `max_losses` (if an honest new loss forces it,
stop and report instead).

## Fixed constraints
- Clean room: learn bytes only from the sample files. Never read, web-search or copy from
  programs or write-ups that read the Inventor, Fusion or ACIS formats.
- corpus/inventor/files/ is third-party and untrusted: never commit or copy from it; ad-hoc Python on it
  with `python3 -I`. Scratch goes in `<scratch dir>` (on disk: `out/scratch/<task>/`, never the
  session's tmpfs scratch for anything large), nothing synthetic into the reports in out/ or
  the repo. Before reporting, delete the cache copy and per-part folders; keep reports and
  scripts only.
- Only headless `solidcraft-cli`; never the mcp__solidcraft__* tools (the owner has a design open
  in the app). A plugin is installed for a test with `--plugins-dir <scratch dir>`, never
  into the owner's plugin folder.
- No full corpus run. Every check run uses `--out`.
- Keep the diff on the task: no reformatting (never `cargo fmt`/`rustfmt` on convert.rs), no
  changes outside `<files or areas>`.
- Commit with explicit paths or hunks only (never `git add -A`, `commit -a` or `git stash`), in
  the existing style (`feat(import): …` with a body that explains why); FORMAT.md findings in
  their own commit. Never push.
- `cargo test --workspace` and `python3 tools/run_tests.py` must pass.
- Stop when the goal is met. Do not widen the scope.

`<Only when another agent works at the same time: name its files. If both change convert.rs, this
agent works in a git worktree (symlink corpus/inventor/files to the main corpus, untracked), rebases onto
main at the end, reruns the tests, reports branch and head commit, and does not merge.>`

## Report back (short)
- What it looks like in the file (2–5 lines; details are in FORMAT.md).
- What is mapped, what becomes a loss.
- Numbers: narrow and wide set, EXACT before/after, total and distinct file names; ranked reasons
  for the rest; sample regressions.
- Commits (and branch, if any).
- Anything uncertain or unverified, stated plainly, and any new trap for WORKING-NOTES.md.
