#!/usr/bin/env python3
"""One release per SolidCraft version the importer is verified on (owner's instruction, 2026-11-27;
the round is docs/RELEASING.md).

    python3 tools/release.py status [--hook]   installed, supported, verified and released versions;
                                               --hook prints only what is to be done (SessionStart hook)
    python3 tools/release.py verify [--accept-drop WHY]
                                               checks the round's evidence on the installed SolidCraft,
                                               sets the next version, runs the fast tests, builds the zip
                                               and autodesk2sc, installs the zip headless and imports parts
                                               through it, the batch script and autodesk2sc, writes the notes
                                               docs/releases/vX.md and the entry in docs/releases.json,
                                               and commits them
    python3 tools/release.py publish           tags the newest verified version on its commit and pushes
                                               main and the tag; CI (.github/workflows/plugin.yml) builds
                                               the files and makes the GitHub release from the notes.
                                               Held, with the reason, while the repository is private or
                                               the workflow is off.

A version is verified when the last recorded full run (docs/results.json) was made on the installed
SolidCraft, the code is unchanged since that run, no count fell against the last verified version
(or --accept-drop says why, in the notes), and the checks of `verify` pass.
"""
import argparse, json, os, re, shutil, subprocess, sys, tempfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
LEDGER = os.path.join(ROOT, "docs", "releases.json")
NOTES = os.path.join(ROOT, "docs", "releases")
RESULTS = os.path.join(ROOT, "docs", "results.json")
RESULTS_FUSION = os.path.join(ROOT, "docs", "results-fusion.json")
MANIFEST = os.path.join(ROOT, "autodesk-import", "plugin.json")
# the SolidCraft Workshop listing (https://workshop.solidcraft.io/docs/publishing.md): its version
# must name the release's tag before it is pushed, so that the Workshop lists the release itself
WORKSHOP = os.path.join(ROOT, "solidcraft-workshop.json")
CARGO = os.path.join(ROOT, "Cargo.toml")
WORKFLOW = "plugin.yml"
# what decides what the importer gives: a change here after the run means the run measured other code
CODE = ["crates", "wit", "Cargo.toml", "Cargo.lock", "batch", "mapping", "autodesk-import"]
# parts with a hand-calculated volume (CLAUDE.md), imported through every route by `verify`
SMOKE = {"verbinder.ipt": 312000.0, "seitenteil.ipt": 257026.85}
# the counts that must not fall against the last verified version: (label, path in a run row)
GUARDED = [("parts exact", ("exact",)), ("parts within tolerance", ("within_tolerance",)),
           ("distinct parts exact", ("distinct_exact",)), ("assemblies exact", ("assemblies", "exact"))]


def sh(*cmd, cwd=ROOT, check=True, **kw):
    return subprocess.run(cmd, cwd=cwd, check=check, text=True, capture_output=True, **kw)


def installed():
    """The installed SolidCraft's version ("0.49.1"), or None."""
    try: out = sh("solidcraft-cli", "--version", check=False, timeout=30).stdout
    except (OSError, subprocess.TimeoutExpired): return None
    m = re.search(r"(\d+\.\d+\.\d+)", out)
    return m.group(1) if m else None


def supported(text=None):
    """The SolidCraft version CLAUDE.md names as the one supported, and what it says of it."""
    text = text if text is not None else open(os.path.join(ROOT, "CLAUDE.md")).read()
    m = re.search(r"Only the newest SolidCraft release is supported \((\d+\.\d+\.\d+) since [^:]*:\s*(.*?)\)\.",
                  text, re.S)
    if not m: return None, ""
    return m.group(1), " ".join(m.group(2).split())


def ledger():
    return json.load(open(LEDGER)) if os.path.exists(LEDGER) else []


def plugin_version():
    return json.load(open(MANIFEST))["version"]


def value(row, path):
    for k in path:
        row = row.get(k) if isinstance(row, dict) else None
    return row


def next_version(current, entries, solidcraft):
    """The version a release for `solidcraft` gets: the manifest's own for the first release, the
    next minor for a new SolidCraft version, the next patch for another release on the same one."""
    if not entries: return current
    major, minor, patch = (int(x) for x in entries[-1]["version"].split("."))
    if entries[-1]["solidcraft"] != solidcraft: return f"{major}.{minor + 1}.0"
    return f"{major}.{minor}.{patch + 1}"


def evidence(run, sc_installed, sc_supported, entries, changed, accept_drop=None):
    """What stops `verify`, as sentences (empty: the evidence holds). `run` is the last row of
    docs/results.json, `changed` the code files changed since its commit."""
    stop = []
    if not sc_installed:
        return ["solidcraft-cli was not found or gave no version"]
    if sc_supported != sc_installed:
        stop.append(f"SolidCraft {sc_installed} is installed but CLAUDE.md supports {sc_supported}: "
                    "move to the new version first (docs/RELEASING.md, step 1)")
    if not run:
        return stop + ["docs/results.json has no run"]
    if run.get("solidcraft") != sc_installed:
        stop.append(f"run {run['run']} was measured on SolidCraft {run.get('solidcraft', '(not recorded)')}, "
                    f"not {sc_installed}: make and record a full run (docs/RELEASING.md, step 3)")
    if "assemblies" not in run or run["assemblies"].get("sample"):
        stop.append(f"run {run['run']} has no full assemblies' block: a full run checks both kinds")
    if changed:
        stop.append(f"the code changed since run {run['run']} (`{run['commit']}`): " + ", ".join(changed[:8])
                    + (" ..." if len(changed) > 8 else "") + "; the run must measure the code released")
    if entries and entries[-1]["solidcraft"] == sc_installed and entries[-1]["run"] == run["run"]:
        stop.append(f"{entries[-1]['version']} is already verified on SolidCraft {sc_installed} with run {run['run']}")
    drops = falls(run, entries[-1]["counts"] if entries else None)
    if drops and not accept_drop:
        stop.append("counts fell against " + entries[-1]["version"] + ": " + "; ".join(drops)
                    + " (fix it, or --accept-drop WHY puts the reason in the notes)")
    return stop


def counts(run):
    return {label: value(run, path) for label, path in GUARDED}


def falls(run, before):
    if not before: return []
    now = counts(run)
    return [f"{k} {before[k]} → {now[k]}" for k in before
            if before.get(k) is not None and now.get(k) is not None and now[k] < before[k]]


def code_changed(since):
    """The code files changed between `since` and HEAD; the manifest counts only beyond its version."""
    names = sh("git", "diff", "--name-only", since, "HEAD", "--", *CODE).stdout.split()
    rel = os.path.relpath(MANIFEST, ROOT)
    if rel in names:
        old = json.loads(sh("git", "show", f"{since}:{rel}").stdout)
        new = json.load(open(MANIFEST))
        old.pop("version", None); new.pop("version", None)
        if old == new: names.remove(rel)
    return names


def set_version(version, sc=None):
    m = open(MANIFEST).read()
    open(MANIFEST, "w").write(re.sub(r'("version":\s*")[^"]+(")', rf"\g<1>{version}\g<2>", m, count=1))
    if os.path.exists(WORKSHOP):
        w = open(WORKSHOP).read()
        w = re.sub(r'("version":\s*")[^"]+(")', rf"\g<1>{version}\g<2>", w, count=1)
        if sc: w = re.sub(r'("min_app_version":\s*")[^"]+(")', rf"\g<1>{sc}\g<2>", w, count=1)
        open(WORKSHOP, "w").write(w)
    c = open(CARGO).read()
    head, sep, rest = c.partition("[workspace.package]")
    if not sep: sys.exit("Cargo.toml has no [workspace.package]")
    open(CARGO, "w").write(head + sep + re.sub(r'(?m)^(version\s*=\s*")[^"]+(")', rf"\g<1>{version}\g<2>", rest, count=1))


def fusion_run():
    """The last recorded Fusion run (docs/results-fusion.json), or None."""
    if not os.path.exists(RESULTS_FUSION): return None
    d = json.load(open(RESULTS_FUSION))
    runs = d.get("runs") if isinstance(d, dict) else d
    return runs[-1] if runs else None


def fusion_stop(fusion, sc_installed):
    """Why the last Fusion run does not carry a release for the installed SolidCraft ([] = it does)."""
    if not fusion: return ["docs/results-fusion.json has no run"]
    on = str(fusion.get("solidcraft", "(not recorded)"))
    if on != sc_installed and not on.startswith(sc_installed + "-"):
        return [f"Fusion's run {fusion['run']} was measured on SolidCraft {on}, not {sc_installed}: "
                "make and record a full Fusion run (CLAUDE.md, \"The full corpus run\")"]
    return []


def notes(version, sc, about, run, entry_before, changes, accept_drop, fusion=None):
    """The release notes (Markdown); the first line is the release's title."""
    p, a = run, run.get("assemblies", {})
    pct = lambda n, of: f"{100 * n / of:.1f} %" if of else "–"
    lines = [f"# Autodesk Import {version} for SolidCraft {sc}", "",
             f"**Verified for SolidCraft {sc}** ({about}). Install it in that version only: when "
             "SolidCraft updates, install the release made for the new version.", "",
             "## Files", "",
             "- `autodesk-import.zip`: the plugin. SolidCraft > Preferences > Plugins > Install plugin…, "
             "then File > Open an Inventor part or assembly (`.ipt`, `.iam`) or a Fusion design (`.f3d`, `.f3z`: "
             "its exact solids, no history yet).",
             "- `batch-import.sh` (Linux, macOS) and `batch-import.cmd` (Windows): import every part of a "
             "folder with the installed plugin, `NAME.sc` beside each `NAME.ipt`.",
             "- `inventor-import-mapping.html`: the offline editor of `inventor-import.json`, the "
             "iProperties mapping read beside the parts.",
             "- `autodesk2sc-*`: the command-line importer for Linux, Windows and macOS (a part or an "
             "assembly to a SolidCraft design and an import report; `autodesk2sc --help`).", "",
             f"## Measured on SolidCraft {sc}", "",
             f"Run {p['run']} (`{p['commit']}`, {p['date']}), every file of the test corpus:", "",
             f"- Parts: {p['parts']}; exact {p['exact']} ({pct(p['exact'], p['parts'])}), within tolerance "
             f"{p.get('within_tolerance', 0)}, import only {p.get('import_only', 0)}, differs {p.get('differs', 0)}, "
             f"no reference {p.get('no_reference', 0)}, no solid {p.get('no_solid', 0)}. A part that is not "
             "exact opens as the exact solid stored in the file, with its sketches and parameters."]
    if a:
        lines.append(f"- Assemblies: {a.get('assemblies')}; exact {a.get('exact')} "
                     f"({pct(a.get('exact') or 0, a.get('assemblies'))}).")
    if fusion:
        f, o, g = fusion, fusion.get("opened") or {}, fusion.get("plugin") or {}
        lines.append(f"- Fusion, run {f['run']} ({f['date']}): {f['designs']} designs in {f['files']} files; "
                     f"{f['solids']} ({pct(f['solids'], f['designs'])}) with every solid body carried over"
                     + (f"; opened as designs, {o['exact']} of {o['files']} files exact, {o.get('incomplete', 0)} "
                        f"incomplete (what is left out is named), {o.get('differs', 0)} differ" if o else "")
                     + (f"; through the plugin {g['exact']} exact, {g.get('refused', 0)} refused as too large" if g else "")
                     + ".")
    lines += ["", "Each version's counts are in `docs/RESULTS.md` of the repository."]
    drops = falls(run, entry_before["counts"] if entry_before else None)
    if drops:
        lines += ["", f"Lower than {entry_before['version']}: " + "; ".join(drops) + f". Why: {accept_drop}"]
    if changes:
        lines += ["", "## Changes" + (f" since {entry_before['version']}" if entry_before else ""), ""]
        lines += [f"- {c}" for c in changes]
    return "\n".join(lines) + "\n"


def changes_since(entries):
    """The subjects of the feat and fix commits since the last verified version (none for the first)."""
    since = commit_of(entries[-1]["version"]) if entries else None
    if not since: return []
    subjects = sh("git", "log", "--no-merges", "--format=%s", f"{since}..HEAD").stdout.splitlines()
    picked = [s for s in subjects if re.match(r"(feat|fix)(\(|:)", s)]
    return picked if len(picked) <= 40 else picked[:40] + [f"... and {len(picked) - 40} more (git log)"]


def commit_of(version):
    """The commit that added a version's notes: the commit its tag goes on."""
    rel = os.path.relpath(os.path.join(NOTES, f"v{version}.md"), ROOT)
    out = sh("git", "log", "--diff-filter=A", "--format=%H", "-1", "--", rel, check=False).stdout.strip()
    return out or None


def busy():
    """A corpus run in progress writes out/ and uses target/: verify must not build beside it."""
    # only a python running check.py or corpus.py in this checkout: another session's worktree has
    # its own out/ and target/, and a shell that merely names the script (a wait loop) runs nothing
    found = []
    for pid in filter(str.isdigit, os.listdir("/proc")):
        try:
            args = open(f"/proc/{pid}/cmdline", "rb").read().decode(errors="replace").split("\0")
            cwd = os.readlink(f"/proc/{pid}/cwd")
        except OSError:
            continue
        if (args and "python" in os.path.basename(args[0]) and os.path.realpath(cwd) == os.path.realpath(ROOT)
                and any(re.search(r"(^|/)tools/(check|corpus)\.py$", x) for x in args[1:3])):
            found.append(pid)
    return found


def smoke(zip_path, autodesk2sc, work):
    """Install the zip headless in a plugins folder of its own and import the SMOKE parts through
    the plugin, the batch script and autodesk2sc; returns what failed."""
    failed = []
    plugins = os.path.join(work, "plugins"); os.makedirs(plugins)
    base = ["solidcraft-cli", "--plugins-dir", plugins, "--keep-plugin-approvals"]
    check = json.loads(sh("solidcraft-cli", "plugin", "check", zip_path, "--json", check=False).stdout or "{}")
    if not check.get("ok") or check.get("problems"):
        return [f"plugin check: {check.get('problems') or 'not ok'}"]
    dry = json.loads(sh(*base, "exec", "plugin.install", json.dumps({"path": zip_path, "dry_run": True})).stdout)
    sh(*base, "exec", "plugin.install", json.dumps({"path": zip_path, "approval": dry["approval"],
       "archive": dry["archive"], "approve": {"input_folder": True}}))

    def volume(sc_file):
        r = sh("solidcraft-cli", "eval", sc_file, check=False)
        try: return json.loads(r.stdout)["total"]["volume_mm3"]
        except (ValueError, KeyError): return None

    fixtures = os.path.join(ROOT, "tests", "fixtures")
    for route in ("plugin", "batch", "autodesk2sc"):
        folder = os.path.join(work, route); os.makedirs(folder)
        for name in SMOKE: shutil.copy(os.path.join(fixtures, name), folder)
        if route == "plugin":
            for name in SMOKE:
                stem = os.path.join(folder, name[:-4])
                script = os.path.join(folder, "s.json")
                json.dump([{"command": "file.import", "params": {"path": stem + ".ipt"}},
                           {"command": "file.save", "params": {"path": stem + ".sc"}}], open(script, "w"))
                r = sh(*base, "run", script, "--quiet", check=False)
                if r.returncode: failed.append(f"plugin {name}: {(r.stderr or r.stdout).strip()[:200]}")
        elif route == "batch":
            cli = os.path.join(work, "solidcraft-cli")
            open(cli, "w").write(f'#!/bin/sh\nexec solidcraft-cli --plugins-dir "{plugins}" "$@"\n')
            os.chmod(cli, 0o755)
            r = sh("sh", os.path.join(ROOT, "batch", "batch-import.sh"), folder, check=False,
                   env=dict(os.environ, SOLIDCRAFT_CLI=cli))
            if r.returncode: failed.append(f"batch: exit {r.returncode}: {(r.stderr or r.stdout).strip()[-300:]}")
        else:
            for name in SMOKE:
                r = sh(autodesk2sc, os.path.join(folder, name), "-o", folder, check=False)
                rep = os.path.join(folder, name[:-4] + ".report.json")
                verdict = (json.load(open(rep)).get("reference") or {}).get("verdict") if os.path.exists(rep) else None
                if r.returncode or verdict != "exact":
                    failed.append(f"autodesk2sc {name}: exit {r.returncode}, reference {verdict}")
        for name, want in SMOKE.items():
            sc_file = os.path.join(folder, name[:-4] + ".sc")
            got = volume(sc_file) if os.path.exists(sc_file) else None
            if got is None or abs(got - want) > 0.01:
                failed.append(f"{route} {name}: volume {got}, not {want} mm³")
    return failed


def cmd_status(a):
    sc, (sup, _), entries = installed(), supported(), ledger()
    runs = json.load(open(RESULTS)) if os.path.exists(RESULTS) else []
    run = runs[-1] if runs else None
    verified = [e for e in entries if e["solidcraft"] == sc]
    todo = []
    if sc and sup and sc != sup:
        todo.append(f"SolidCraft {sc} is installed; the importer supports {sup}. Start the release round of "
                    "docs/RELEASING.md (move to the new version, fix, full run, `tools/release.py verify`, "
                    "`tools/release.py publish`).")
    elif sc and not verified:
        state = (f"the last run ({run['run']}) is on {run.get('solidcraft') or 'a version it does not record'}"
                 if run and run.get("solidcraft") != sc
                 else f"run {run['run']} is on it" if run else "no run is recorded")
        todo.append(f"SolidCraft {sc} is not verified yet ({state}): finish the round of docs/RELEASING.md "
                    "with `python3 tools/release.py verify`.")
    elif verified:
        newest = entries[-1]
        if not remote_tag(newest["version"]):
            held = held_reason()
            todo.append(f"{newest['version']} (SolidCraft {newest['solidcraft']}) is verified but not released"
                        + (f"; held: {held}." if held else ": `python3 tools/release.py publish`."))
    if a.hook:
        if todo: print("Release round (tools/release.py): " + " ".join(todo))
        return
    print(f"installed SolidCraft: {sc}\nsupported (CLAUDE.md): {sup}\nplugin version: {plugin_version()}")
    print(f"last run: {run['run'] if run else None} on SolidCraft {run.get('solidcraft') if run else None}")
    for e in entries:
        print(f"verified {e['version']} for SolidCraft {e['solidcraft']} (run {e['run']}, {e['date']})"
              + (", released" if remote_tag(e["version"]) else ", not released"))
    for t in todo: print("to do:", t)


def remote_tag(version):
    r = sh("git", "ls-remote", "--tags", "origin", f"refs/tags/v{version}", check=False, timeout=30)
    return bool(r.stdout.strip())


def held_reason():
    """Why publishing waits (owner's decision, 2026-11-27: no releases before the repository is
    public), or None."""
    r = sh("gh", "repo", "view", "--json", "visibility", "-q", ".visibility", check=False, timeout=30)
    if r.returncode: return f"gh could not read the repository ({r.stderr.strip()[:120]})"
    if r.stdout.strip() != "PUBLIC": return "the repository is not public"
    r = sh("gh", "api", f"repos/{{owner}}/{{repo}}/actions/workflows/{WORKFLOW}", "-q", ".state", check=False, timeout=30)
    if r.stdout.strip() != "active": return f"the workflow {WORKFLOW} is {r.stdout.strip() or 'unknown'}, not active"
    return None


def cmd_verify(a):
    if busy(): sys.exit("a corpus run is in progress; verify after it (it builds into out/ and target/)")
    if sh("git", "status", "--porcelain").stdout.strip(): sys.exit("the working tree is not clean")
    if sh("git", "rev-parse", "--abbrev-ref", "HEAD").stdout.strip() != "main": sys.exit("verify on main")
    sc, (sup, about), entries = installed(), supported(), ledger()
    runs = json.load(open(RESULTS))
    run = runs[-1] if runs else None
    stop = evidence(run, sc, sup, entries, code_changed(run["commit"]) if run else [], a.accept_drop)
    stop += fusion_stop(fusion_run(), sc)
    if stop: sys.exit("not verified:\n- " + "\n- ".join(stop))
    version = next_version(plugin_version(), entries, sc)
    if os.path.exists(os.path.join(NOTES, f"v{version}.md")) or remote_tag(version):
        sys.exit(f"v{version} exists already")
    set_version(version, sc)
    try:
        steps = [("cargo test", ["cargo", "test", "--quiet"]),
                 ("python tests", [sys.executable, "-m", "unittest", "discover", "-q", "tests"]),
                 ("plugin build", ["sh", "tools/package-plugin.sh"]),
                 ("autodesk2sc build", ["cargo", "build", "--release", "--quiet", "-p", "autodesk2sc-cli"])]
        for label, cmd in steps:
            print(f"{label} ...", flush=True)
            r = subprocess.run(cmd, cwd=ROOT, capture_output=True, text=True)
            if r.returncode: raise SystemExit(f"{label} failed:\n{(r.stdout + r.stderr)[-3000:]}")
        print("install and import ...", flush=True)
        with tempfile.TemporaryDirectory(dir=os.path.join(ROOT, "out")) as work:
            failed = smoke(os.path.join(ROOT, "out", "autodesk-import.zip"),
                           os.path.join(ROOT, "target", "release", "autodesk2sc"), work)
        if failed: raise SystemExit("the release does not import as it must:\n- " + "\n- ".join(failed))
    except BaseException:
        sh("git", "checkout", "--", os.path.relpath(MANIFEST, ROOT), "Cargo.toml", "Cargo.lock",
           *([os.path.relpath(WORKSHOP, ROOT)] if os.path.exists(WORKSHOP) else []), check=False)
        raise
    before = entries[-1] if entries else None
    os.makedirs(NOTES, exist_ok=True)
    text = notes(version, sc, about, run, before, changes_since(entries), a.accept_drop, fusion_run())
    open(os.path.join(NOTES, f"v{version}.md"), "w").write(text)
    entries.append({"version": version, "solidcraft": sc, "about": about, "run": run["run"],
                    "run_commit": run["commit"], "date": run["date"], "counts": counts(run),
                    **({"accepted_drop": a.accept_drop} if a.accept_drop else {})})
    with open(LEDGER, "w") as f:
        json.dump(entries, f, indent=1); f.write("\n")
    files = [os.path.relpath(p, ROOT) for p in (MANIFEST, CARGO, LEDGER, os.path.join(NOTES, f"v{version}.md"))
             + ((WORKSHOP,) if os.path.exists(WORKSHOP) else ())]
    sh("git", "add", *files, "Cargo.lock")
    sh("git", "commit", "-q", "-m", f"release(plugin): {version}, verified for SolidCraft {sc}",
       "-m", f"Run {run['run']} on SolidCraft {sc}; notes in docs/releases/v{version}.md.")
    print(f"verified: {version} for SolidCraft {sc}; next `python3 tools/release.py publish`")


def cmd_publish(a):
    entries = ledger()
    if not entries: sys.exit("nothing verified yet: `tools/release.py verify` first")
    newest = entries[-1]
    v = newest["version"]
    if remote_tag(v): print(f"v{v} is released already"); return
    held = held_reason()
    if held:
        print(f"v{v} (SolidCraft {newest['solidcraft']}) is verified and waits: {held}. "
              "`tools/release.py publish` releases it once that is resolved.")
        return
    skipped = [e["version"] for e in entries[:-1] if not remote_tag(e["version"])]
    commit = commit_of(v)
    if not commit: sys.exit(f"no commit adds docs/releases/v{v}.md")
    if sh("git", "merge-base", "--is-ancestor", commit, "main", check=False).returncode:
        sys.exit(f"{commit[:7]} is not on main")
    sh("git", "push", "origin", "main")
    sh("git", "tag", "-a", f"v{v}", commit, "-m", f"Autodesk Import {v} for SolidCraft {newest['solidcraft']}")
    sh("git", "push", "origin", f"v{v}")
    if skipped: print("not released (an older SolidCraft, superseded): " + ", ".join(skipped))
    print(f"v{v} pushed: CI builds the files and makes the release (`gh run watch`, then `gh release view v{v}`)")


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    sub = ap.add_subparsers(dest="cmd", required=True)
    s = sub.add_parser("status"); s.add_argument("--hook", action="store_true")
    v = sub.add_parser("verify"); v.add_argument("--accept-drop", metavar="WHY")
    sub.add_parser("publish")
    a = ap.parse_args()
    {"status": cmd_status, "verify": cmd_verify, "publish": cmd_publish}[a.cmd](a)


if __name__ == "__main__":
    main()
