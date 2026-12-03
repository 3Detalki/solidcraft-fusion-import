# The release round: one release per SolidCraft version

Every new SolidCraft version gets a release of the plugin, the batch scripts, the mapping page
and the command-line importer, with notes that say which SolidCraft version they were verified
for (owner's instruction, 2026-11-27). `publish` holds while the repository is private or the workflow `Plugin` is off.

A session's start runs `python3 tools/release.py status --hook` (`.claude/settings.json`). It
prints a line only when something is to be done: a new SolidCraft is installed, the installed
one is not verified yet, or a verified version waits to be released. That line starts the round
in that session, before other work.

## The round

1. **Move to the new version.** Read SolidCraft's release notes and `solidcraft-cli plugin check
   out/autodesk-import.zip`; note what changed for this project in `docs/WORKING-NOTES.md`
   ("SolidCraft X against Y", as for 0.49.1); move the design document format, the WIT and the
   capabilities when they changed, with no code kept for the old version; update the line
   "Only the newest SolidCraft release is supported (X since DATE: ...)" in `CLAUDE.md`
   (`tools/release.py` reads the version and what follows the colon from it). Commit.
2. **Fix what breaks.** `cargo test`, `python3 tools/run_tests.py`; then a quick look with
   `python3 tools/corpus.py run --percent 5 --jobs 6`. One topic per commit, as in any round.
3. **Full run**, recorded: `python3 tools/corpus.py run --jobs 6` (in the background), the
   `--only-timeouts` retries, `python3 tools/record_run.py "SolidCraft X: ..."` (the row records
   the SolidCraft version of the run), `docs/STATUS.md` replaced, all committed. When a count fell
   against the last release, fix it and run again, or know why.
4. **Verify**: `python3 tools/release.py verify` on main with a clean tree and no run in progress.
   It refuses when the last recorded run, or Fusion's (`docs/results-fusion.json`), is not on the installed version, when code changed since
   that run (docs and tools may change), or when parts exact, within tolerance, distinct exact or
   assemblies exact fell against the last verified version (`--accept-drop "why"` puts the reason
   in the notes). Then it sets the next version (the first release keeps 0.1.0; a new SolidCraft
   version takes the next minor, another release on the same one the next patch) in
   `autodesk-import/plugin.json` and `Cargo.toml`, runs the fast tests, builds the zip and `autodesk2sc`,
   runs `plugin check`, installs the zip headless in a plugins folder of its own and imports
   `verbinder.ipt` and `seitenteil.ipt` through the plugin, through `batch/batch-import.sh` and
   through `autodesk2sc`, each to its hand-calculated volume. It writes `docs/releases/vX.md` (the
   notes) and the entry in `docs/releases.json`, and commits them (`release(plugin): X, verified
   for SolidCraft Y`).
5. **Publish**: `python3 tools/release.py publish`. The agent decides itself that the round is
   finished and publishes without asking (owner's instruction, 2026-11-27, for the time after the
   repository is public); `verify` passing is the bar. Held while the repository is private or the
   workflow is off (it says so and changes nothing). Otherwise it tags `vX` on the commit of step 4,
   pushes main and the tag, and the workflow's job `release` builds the zip, the batch scripts, the
   mapping page and `autodesk2sc` for Linux, Windows and macOS, checks that the tag matches the
   manifest, and makes the GitHub release with the notes. Watch it with `gh run watch`.
6. **SolidCraft Workshop**: the plugin is listed on https://workshop.solidcraft.io from
   `solidcraft-workshop.json` at the repository's root (rules:
   https://workshop.solidcraft.io/docs/publishing.md). `verify` sets its `version` to the
   release's and its `min_app_version` to the supported SolidCraft, so the Workshop lists each
   GitHub release by itself within about 30 minutes. Its `permissions` must be the plugin's
   (`tests/test_release.py` checks). A change to the listing's page (summary, tags, cover) on
   `main` without a release needs the owner's **Refresh from GitHub** on the item page; listing
   needs a signed-in person, there is no token API.

Only the newest verified version is released: one verified for an older SolidCraft that was never
published is superseded (SolidCraft supports one version; so does this project).
