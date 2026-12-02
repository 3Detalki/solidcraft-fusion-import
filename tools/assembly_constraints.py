#!/usr/bin/env python3
"""Survey of assembly constraints: what `autodesk2sc X.iam --constraints --check` reads and proves.

    python3 tools/assembly_constraints.py DIR [--jobs N] [--sample N] [--details] [--json FILE]

Every `.iam` below DIR (folders named `OldVersions` are skipped) is read once. Per kind and
release group the table counts the constraints read and, for those whose sides are all faces
or edges of parts that were found and whose stored solid reads, how many hold on the entities
found by name in those solids (docs/inventor/MAPPING.md "Assemblies: constraints"). Only counts are
printed: no file names and nothing from inside the files.
"""
import argparse
import collections
import json
import os
import random
import signal
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
AUTODESK2SC = ROOT / "target" / "release" / "autodesk2sc"
GROUPS = ("up to 2014", "2015 to 2021", "from 2022")
MAIN = ("mate", "flush", "insert", "angle")

# why a constraint cannot be checked on stored solids: no side of it is to blame for a
# reader's gap (the first that applies to any side)
NOT_CHECKABLE = (
    "path not followed",
    "part not found",
    "sub-assembly not found",
    "occurrence without a document",
    "geometry of this assembly",
    "geometry of a sub-assembly",
    "work geometry",
    "defined by an iMate",
    "stored solid not read",
)
# a side that should be found in a solid and is not
UNRESOLVED = ("entity not decoded", "name not found in the solid", "named entity differs from the copy")


def group(release):
    return GROUPS[0] if release <= 2014 else GROUPS[1] if release <= 2021 else GROUPS[2]


def run(path, timeout):
    """The JSON of one assembly, or the reason there is none."""
    proc = subprocess.Popen(
        [str(AUTODESK2SC), str(path), "--constraints", "--check"],
        stdout=subprocess.PIPE,
        stderr=subprocess.DEVNULL,
        start_new_session=True,
    )
    try:
        out, _ = proc.communicate(timeout=timeout)
    except subprocess.TimeoutExpired:
        try:
            os.killpg(proc.pid, signal.SIGKILL)
        except ProcessLookupError:
            pass
        proc.communicate()
        return "timeout"
    if proc.returncode != 0:
        return "not read"
    try:
        return json.loads(out)
    except ValueError:
        return "not read"


def classify(constraint):
    """(class, detail) of one constraint with its check."""
    sides = [s.get("in_solid", {}) for s in constraint["sides"]]
    classes = [s.get("class") for s in sides if not s.get("found")]
    for reason in NOT_CHECKABLE:
        if reason in classes:
            return "not checkable", reason
    for reason in UNRESOLVED:
        if reason in classes:
            why = next(s.get("why", "") for s in sides if s.get("class") == reason)
            return "side not found", reason + (": " + why if why else "")
    check = constraint["check"]
    solid = check.get("solid", {})
    if "no_rule" in solid:
        return "no rule", solid["no_rule"]
    if solid.get("holds"):
        picked = any(s.get("picked_by_copy") for s in sides)
        return "holds", "an entity picked among several of the name by the copy" if picked else "one entity per name"
    if "holds" not in solid:
        return "not checkable", "not placed"
    # does not hold on the solids: is it the file's own state?
    rule = solid.get("rule", "")
    if constraint.get("suppressed"):
        return "does not hold", "suppressed"
    if check.get("copies", {}).get("holds") is False:
        return "does not hold", f"nor on the assembly's own copies ({rule})"
    return "does not hold", f"holds on the copies, not on the named entities ({rule})"


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("dir", type=Path)
    ap.add_argument("--jobs", type=int, default=4)
    ap.add_argument("--sample", type=int, help="that many assemblies, picked the same way every time")
    ap.add_argument("--timeout", type=float, default=600.0, help="seconds per assembly")
    ap.add_argument("--details", action="store_true", help="also the reasons, counted")
    ap.add_argument("--json", type=Path, help="write the counts to this file")
    args = ap.parse_args()
    if not AUTODESK2SC.exists():
        sys.exit(f"{AUTODESK2SC} is missing: cargo build --release")
    jobs = max(1, min(args.jobs, 8))
    files = sorted(
        p for p in args.dir.rglob("*") if p.suffix.lower() == ".iam" and p.is_file() and "OldVersions" not in p.parts
    )
    if args.sample:
        random.Random(5).shuffle(files)
        files = sorted(files[: args.sample])

    files_count = collections.Counter()
    read = collections.Counter()  # (kind, group)
    table = collections.Counter()  # (kind, group, class)
    details = collections.Counter()  # (kind, group, class, detail)
    unread_nodes = collections.Counter()  # group
    with ThreadPoolExecutor(jobs) as pool:
        for result in pool.map(lambda p: run(p, args.timeout), files):
            if isinstance(result, str):
                files_count[result] += 1
                continue
            g = group(result["release"])
            files_count["read"] += 1
            if result["constraints"]:
                files_count["with constraints"] += 1
            unread_nodes[g] += len(result["unread"])
            for c in result["constraints"]:
                kind = c["kind"]
                read[kind, g] += 1
                cls, detail = classify(c)
                table[kind, g, cls] += 1
                details[kind, g, cls, detail] += 1

    print(f"assemblies: {len(files)}, read {files_count['read']}, with constraints {files_count['with constraints']}, "
          f"not read {files_count['not read']}, timeout {files_count['timeout']}")
    print("constraint nodes that do not read: " + ", ".join(f"{g}: {unread_nodes[g]}" for g in GROUPS))
    print()
    columns = ("holds", "does not hold", "side not found", "no rule", "not checkable")
    kinds = sorted({k for k, _ in read}, key=lambda k: (k not in MAIN, MAIN.index(k) if k in MAIN else 0, k))
    print("| Kind | Release | Read | Checkable | Holds | % | Does not hold | Side not found | No rule | Not checkable |")
    print("|---|---|---|---|---|---|---|---|---|---|")
    summary = {}
    for kind in kinds:
        for g in GROUPS:
            n = read[kind, g]
            if not n:
                continue
            c = {col: table[kind, g, col] for col in columns}
            checkable = c["holds"] + c["does not hold"] + c["side not found"] + c["no rule"]
            share = f"{100 * c['holds'] / checkable:.1f}" if checkable else "-"
            print(f"| {kind} | {g} | {n} | {checkable} | {c['holds']} | {share} | {c['does not hold']} | "
                  f"{c['side not found']} | {c['no rule']} | {c['not checkable']} |")
            summary[f"{kind} / {g}"] = {"read": n, "checkable": checkable, **c}
    # the four kinds of the goal together, per release group
    print()
    for g in GROUPS:
        n = sum(read[k, g] for k in MAIN)
        c = {col: sum(table[k, g, col] for k in MAIN) for col in columns}
        checkable = n - c["not checkable"]
        if n:
            share = f"{100 * c['holds'] / checkable:.1f} %" if checkable else "-"
            print(f"mate, flush, insert, angle, {g}: read {n}, checkable {checkable}, hold {c['holds']} ({share})")
    if args.details:
        print()
        for (kind, g, cls, detail), n in sorted(details.items(), key=lambda x: (x[0][0], x[0][1], x[0][2], -x[1])):
            print(f"{n:6d}  {kind} | {g} | {cls} | {detail}")
    if args.json:
        args.json.write_text(json.dumps({"files": files_count, "table": summary}, indent=1) + "\n")


if __name__ == "__main__":
    main()
