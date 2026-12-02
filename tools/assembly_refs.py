#!/usr/bin/env python3
"""Survey: do the assemblies under DIR find the files they refer to?

    python3 tools/assembly_refs.py DIR [--jobs N] [--json-out FILE] [--autodesk2sc PATH]

Runs `autodesk2sc ASSEMBLY.iam --references` once with `--reach project` and once with
`--reach plugin` for every `.iam` under DIR (folders named `OldVersions` are skipped), with
`--root` set to the assembly's set: the first folder below DIR (two below a folder named
`github`, as the corpus is laid out). Prints counts only, never a path: what the reader
returns per release group, the references of each assembly itself per set (project reach),
and what the plugin gets with sub-assemblies followed down. `--json-out` keeps the per
assembly numbers (with the paths) for a closer look; it is not to be committed for
third-party files.
"""

import argparse
import collections
import json
import os
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

HERE = Path(__file__).resolve().parent.parent
DEFAULT_AUTODESK2SC = HERE / "target" / "release" / "autodesk2sc"


def assemblies(top):
    for dirpath, dirnames, filenames in os.walk(top):
        dirnames[:] = sorted(d for d in dirnames if d.lower() != "oldversions" and d != ".git")
        for f in sorted(filenames):
            if f.lower().endswith(".iam"):
                yield Path(dirpath) / f


def set_of(top, path):
    parts = path.relative_to(top).parts
    depth = 2 if parts[0] == "github" and len(parts) > 2 else 1
    return Path(top, *parts[:depth]) if len(parts) > depth else Path(top)


def group(top, setdir):
    rel = setdir.relative_to(top).parts
    name = rel[0] if rel else "."
    if name == "github":
        return "GitHub projects"
    if name.startswith("autodesk-samples-"):
        return "Autodesk samples " + name[-4:]
    for prefix, label in (("autodesk-informed-design", "Autodesk informed design"),
                          ("autodesk-brewmain", "Autodesk brewmain"), ("autodesk-punchtool", "Autodesk punchtool"),
                          ("papacad", "PapaCAD"), ("own-", "own")):
        if name.startswith(prefix):
            return label
    if name.startswith("autodesk-"):
        return "Autodesk " + name[9:].replace("-", " ")
    return name


def release_group(year):
    if year is None:
        return "unread"
    if year <= 2014:
        return "up to 2014"
    if year <= 2018:
        return "2015 to 2018"
    if year <= 2021:
        return "2019 to 2021"
    return "2022 and later"


def ask(autodesk2sc, path, root, reach):
    run = subprocess.run([str(autodesk2sc), str(path), "--references", "--reach", reach, "--root", str(root)],
                         capture_output=True, text=True)
    if run.returncode != 0:
        return {"error": run.stderr.strip()[-300:]}
    return json.loads(run.stdout)


def survey_one(autodesk2sc, top, path):
    root = set_of(top, path)
    project = ask(autodesk2sc, path, root, "project")
    plugin = ask(autodesk2sc, path, root, "plugin")
    row = {"path": str(path.relative_to(top)), "set": group(top, root)}
    if "error" in project:
        row["error"] = project["error"]
        return row
    first = project["assemblies"][0]
    row["release"] = first.get("release")
    row["unread"] = first.get("unread")
    refs = first.get("references", [])
    own_dir = first["file"].rsplit("/", 1)[0] + "/" if "/" in first["file"] else ""
    row["refs"] = [{
        "result": r["result"],
        "how": r.get("how", ""),
        "below": r.get("path", "").startswith(own_dir) if r["result"] in ("found", "ambiguous") else None,
        "kind": r["kind"],
        "library": r["location_kind"] == 3,
        "several": len(r.get("candidates", [])) > 1 or "among" in r.get("how", "") or "copies" in r.get("how", ""),
    } for r in refs]
    row["project"] = project["totals"]
    row["plugin"] = plugin.get("totals", {"error": plugin.get("error")})
    return row


def plugin_class(t):
    if "error" in t:
        return "unread"
    if t["complete"]:
        return "complete"
    if t["missing"] or t["ambiguous"] or t["unread"]:
        return "nowhere"
    if t["not_reachable"] > t["not_reachable_below"]:
        return "outside"
    return "below"


def pct(a, b):
    return f"{100 * a / b:.1f} %" if b else "-"


def report(rows):
    out = []
    # what the reader returns
    rg = collections.defaultdict(collections.Counter)
    reasons = collections.Counter()
    for r in rows:
        g = release_group(r.get("release"))
        rg[g]["assemblies"] += 1
        if r.get("error") or r.get("unread"):
            rg[g]["unread"] += 1
            reasons[(r.get("unread") or r.get("error") or "").split(":")[-1].strip()] += 1
        elif r["refs"]:
            rg[g]["list"] += 1
        else:
            rg[g]["empty"] += 1
    out.append("## The reader\n")
    out.append("| Releases | Assemblies | list with entries | empty list | not read |")
    out.append("|---|---|---|---|---|")
    for g in ("up to 2014", "2015 to 2018", "2019 to 2021", "2022 and later", "unread"):
        c = rg.get(g)
        if c:
            out.append(f"| {g} | {c['assemblies']} | {c['list']} | {c['empty']} | {c['unread']} |")
    for why, n in reasons.most_common():
        out.append(f"- not read ({n}): {why}")
    # project reach, the assembly's own references
    out.append("\n## Project reach: each assembly's own references\n")
    cols = ["Assemblies", "with no reference", "References", "found beside or below", "found elsewhere in the set",
            "(of both, by stored path)", "several of that name", "ambiguous", "not found", "assemblies with a file missing"]
    out.append("| Set | " + " | ".join(cols) + " |")
    out.append("|" + "---|" * (len(cols) + 1))
    sets = collections.defaultdict(collections.Counter)
    for r in rows:
        c = sets[r["set"]]
        c["Assemblies"] += 1
        refs = r.get("refs") or []
        if not refs:
            c["with no reference"] += 1
        miss = False
        for x in refs:
            c["References"] += 1
            if x["result"] in ("found", "ambiguous"):
                c["found beside or below" if x["below"] else "found elsewhere in the set"] += 1
                if x["how"] == "by stored path":
                    c["(of both, by stored path)"] += 1
                if x["several"]:
                    c["several of that name"] += 1
                if x["result"] == "ambiguous":
                    c["ambiguous"] += 1
            else:
                c["not found"] += 1
                miss = True
        if miss:
            c["assemblies with a file missing"] += 1
    total = collections.Counter()
    for s in sorted(sets, key=lambda s: (s == "GitHub projects", s)):
        total.update(sets[s])
        out.append(f"| {s} | " + " | ".join(str(sets[s][k]) for k in cols) + " |")
    out.append("| **All** | " + " | ".join(f"**{total[k]}**" for k in cols) + " |")
    found = total["found beside or below"] + total["found elsewhere in the set"]
    with_refs = total["Assemblies"] - total["with no reference"]
    out.append(f"\n- references found: {found} of {total['References']} ({pct(found, total['References'])}); "
               f"assemblies with every file: {with_refs - total['assemblies with a file missing']} of {with_refs}")
    copies = sum(1 for r in rows for x in r.get("refs") or [] if "copies" in x["how"])
    by_id = sum(1 for r in rows for x in r.get("refs") or [] if "among" in x["how"])
    out.append(f"- several of that name: {by_id} with one carrying the stored internal name, {copies} with several "
               f"(copies of one document, the nearest taken), {total['ambiguous']} ambiguous (none carries it)")
    # plugin reach, sub-assemblies followed down
    out.append("\n## Plugin reach: sub-assemblies followed down\n")
    pc = collections.Counter(plugin_class(r["plugin"]) for r in rows if r.get("refs"))
    n = sum(pc.values())
    labels = [("complete", "every file below the assembly's folder at the stored path or beside it"),
              ("outside", "incomplete though all files are on disk: some lie outside the assembly's folder"),
              ("below", "incomplete: files below the folder but not at the stored path (only a search by name finds them)"),
              ("nowhere", "incomplete: files that are nowhere (or ambiguous, or an unreadable sub-assembly)"),
              ("unread", "not read")]
    out.append("| What the plugin gets | Assemblies | |")
    out.append("|---|---|---|")
    for k, label in labels:
        if pc[k]:
            out.append(f"| {label} | {pc[k]} | {pct(pc[k], n)} |")
    out.append(f"\n{n} assemblies with references.")
    return "\n".join(out)


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("dir")
    ap.add_argument("--jobs", type=int, default=4)
    ap.add_argument("--json-out")
    ap.add_argument("--autodesk2sc", default=str(DEFAULT_AUTODESK2SC))
    a = ap.parse_args()
    jobs = max(1, min(8, a.jobs))
    top = Path(a.dir).resolve()
    paths = list(assemblies(top))
    with ThreadPoolExecutor(jobs) as pool:
        rows = list(pool.map(lambda p: survey_one(a.autodesk2sc, top, p), paths))
    if a.json_out:
        Path(a.json_out).write_text(json.dumps(rows))
    print(report(rows))
    return 0


if __name__ == "__main__":
    sys.exit(main())
