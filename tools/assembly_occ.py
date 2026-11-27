#!/usr/bin/env python3
"""Survey: what does the reader get for the occurrences of the assemblies under DIR?

    python3 tools/assembly_occ.py DIR [--jobs N] [--json-out FILE] [--inventor2sc PATH] [--no-check]

Runs `inventor2sc ASSEMBLY.iam --occurrences --check` for every `.iam` under DIR (folders named
`OldVersions` are skipped), with `--root` set to the assembly's set as `assembly_refs.py`
does. Counts the occurrences of each assembly itself (those of its sub-assemblies are
counted with their own file): with a document, with a placement, the stored box against the
part's solid (a sub-assembly: against its own occurrences placed, which checks the
placements and their composition; "within bounds" says that the solid's faces may reach
as far as the stored box, which the points on its edges do not show), flags, where the names come from. Prints counts only,
never a path or a name. `--json-out` keeps the per assembly numbers (with paths) for a closer
look; it is not to be committed for third-party files.
"""

import argparse
import collections
import json
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from assembly_refs import DEFAULT_INVENTOR2SC, assemblies, group, pct, set_of  # noqa: E402

GROUPS = ("up to 2014", "2015 to 2021", "2022 and later")
TIMEOUT = 600


def release_group(year):
    if year is None:
        return "unread"
    if year <= 2014:
        return "up to 2014"
    if year <= 2021:
        return "2015 to 2021"
    return "2022 and later"


def ask(inventor2sc, path, root, check):
    cmd = [str(inventor2sc), str(path), "--occurrences", "--root", str(root)] + (["--check"] if check else [])
    try:
        run = subprocess.run(cmd, capture_output=True, text=True, timeout=TIMEOUT)
    except subprocess.TimeoutExpired:
        return {"error": "ran out of time"}
    if run.returncode != 0:
        return {"error": run.stderr.strip()[-300:]}
    return json.loads(run.stdout)


def reason(text):
    """A reason without what differs from file to file (offsets, counts, names)."""
    text = (text or "").split(": ", 1)[-1] if text and text.startswith("document stream") else (text or "")
    out = []
    for word in text.split():
        out.append("N" if any(ch.isdigit() for ch in word) and not word.startswith("(") and "Am" not in word else word)
    return " ".join(out)[:110]


def check_kind(o):
    c = o.get("check")
    if c is None:
        return None
    if c["result"] == "differs":
        return "differs: " + c["how"]
    if c["result"] == "not checked":
        return "not checked: " + c["why"]
    return c["result"]


def name_kind(o):
    """How the name the reader gives compares with the other sources the file holds."""
    names = o.get("names", {})
    shown = names.get("browser")
    out = []
    if shown is None:
        return ["name from " + o["name_from"]]
    for source in ("label", "block", "default"):
        if source in names:
            out.append(f"{source} {'equals' if names[source] == shown else 'differs from'} the browser's name")
            break
    else:
        out.append("only the browser has a name")
    return out


def survey_one(inventor2sc, top, path, check):
    root = set_of(top, path)
    got = ask(inventor2sc, path, root, check)
    row = {"path": str(path.relative_to(top)), "set": group(top, root), "counts": collections.Counter()}
    c = row["counts"]
    if "error" in got:
        row["error"] = got["error"]
        return row
    first = got["assemblies"][0]
    row["release"] = first.get("release")
    if "unread" in first:
        row["unread"] = first["unread"]
        return row
    if "occurrences_unread" in first:
        row["occurrences_unread"] = first["occurrences_unread"]
        return row
    for o in first["occurrences"]:
        c["occurrences"] += 1
        placed = "transform" in o
        if "reference" in o:
            c["with document"] += 1
            c["with document and placement"] += placed
            c["document on disk"] += o["result"] in ("found", "ambiguous")
            c["kind: " + o["kind"]] += 1
        elif "document_unknown" in o:
            c["document unknown"] += 1
        else:
            c["no document"] += 1
            c["no document, with placement"] += placed
        if not placed:
            c["no placement: " + reason(o["no_placement"])] += 1
        elif o["transform"]["mirrored"]:
            c["mirrored"] += 1
        flags = o.get("flags")
        if flags is None:
            c["without flags"] += 1
        else:
            c["suppressed"] += bool(flags["suppressed"])
            c["grounded (presumed)"] += bool(flags["grounded_presumed"])
            c["pattern elements"] += bool(flags["pattern_element"])
            c["pattern elements with their pattern"] += bool(flags["pattern_element"]) and "pattern" in o
            c["pattern named, flag not set"] += (not flags["pattern_element"]) and "pattern" in o
        if "reference" in o:
            kind = check_kind(o)
            if kind:
                c[("check sub: " if o["kind"] == "sub-assembly" else "check part: ") + kind] += 1
                check = o["check"]
                if check.get("turned") and check["result"] in ("equal", "differs"):
                    deep = "two or more levels" if check["levels"] > 1 else "one level"
                    c[f"composed with turned placements, {deep}: {check['result']}"] += 1
            for n in name_kind(o):
                c["names: " + n] += 1
    return row


def checked(c, what):
    """(equal, within bounds, differs) of the boxes compared for parts or sub-assemblies."""
    equal = c[f"check {what}: equal"]
    within = c[f"check {what}: within bounds"]
    differs = sum(n for k, n in c.items() if k.startswith(f"check {what}: differs"))
    return equal, within, differs


def table(out, title, rows, key, order=None):
    by = collections.defaultdict(collections.Counter)
    files = collections.Counter()
    unread = collections.Counter()
    for r in rows:
        k = key(r)
        files[k] += 1
        by[k].update(r["counts"])
        unread[k] += any(x in r for x in ("error", "unread", "occurrences_unread"))
    out.append(f"\n## {title}\n")
    cols = ["Assemblies", "occurrences not read", "Occurrences", "no document (the file says so)", "with a document",
            "of those with a placement", "document on disk", "part box compared", "equal", "within bounds", "differs",
            "sub-assembly box compared", "equal", "within bounds", "differs", "suppressed", "pattern elements", "mirrored"]
    out.append("| " + " | ".join([""] + cols) + " |")
    out.append("|" + "---|" * (len(cols) + 1))
    for k in (order or sorted(files)):
        if k not in files:
            continue
        c = by[k]
        pe, pw, pd = checked(c, "part")
        se, sw, sd = checked(c, "sub")
        cells = [files[k], unread[k], c["occurrences"], c["no document"], c["with document"],
                 f"{c['with document and placement']} ({pct(c['with document and placement'], c['with document'])})",
                 c["document on disk"],
                 pe + pw + pd, f"{pe} ({pct(pe, pe + pw + pd)})", pw, pd,
                 se + sw + sd, f"{se} ({pct(se, se + sw + sd)})", sw, sd,
                 c["suppressed"], c["pattern elements"], c["mirrored"]]
        out.append(f"| {k} | " + " | ".join(str(x) for x in cells) + " |")
    return by


def report(rows):
    out = []
    by = table(out, "By release", rows, lambda r: release_group(r.get("release")), GROUPS + ("unread",))
    table(out, "By set", rows, lambda r: r["set"])
    out.append("\n## Assemblies whose occurrences are not read\n")
    why = collections.Counter()
    for r in rows:
        text = r.get("error") or r.get("unread") or r.get("occurrences_unread")
        if text:
            why[(release_group(r.get("release")), reason(text))] += 1
    for (g, text), n in sorted(why.items(), key=lambda x: (-x[1], x[0])):
        out.append(f"- {n} ({g}): {text}")
    if not why:
        out.append("- none")
    out.append("\n## The rest, by kind\n")
    for g in GROUPS + ("unread",):
        c = by.get(g)
        if not c:
            continue
        out.append(f"- **{g}**")
        for k, n in sorted(c.items()):
            if k.startswith(("no placement", "check", "names", "document unknown", "without flags", "kind",
                             "grounded", "pattern", "no document, with", "composed")):
                out.append(f"  - {k}: {n}")
    return "\n".join(out) + "\n"


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("dir", type=Path)
    ap.add_argument("--jobs", type=int, default=4)
    ap.add_argument("--json-out", type=Path)
    ap.add_argument("--inventor2sc", type=Path, default=DEFAULT_INVENTOR2SC)
    ap.add_argument("--no-check", action="store_true", help="leave out the comparison of the boxes")
    args = ap.parse_args()
    if not args.inventor2sc.exists():
        sys.exit(f"{args.inventor2sc} not found: cargo build --release -p inventor2sc-cli")
    top = args.dir.resolve()
    paths = list(assemblies(top))
    with ThreadPoolExecutor(max_workers=max(1, args.jobs)) as pool:
        rows = list(pool.map(lambda p: survey_one(args.inventor2sc, top, p, not args.no_check), paths))
    if args.json_out:
        args.json_out.write_text(json.dumps(rows, indent=1))
    print(report(rows))


if __name__ == "__main__":
    main()
