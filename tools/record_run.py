#!/usr/bin/env python3
"""Record the result of a full corpus run.

    python3 tools/record_run.py "what changed since the last run" [REPORT.json] [--commit REV] [--date YYYY-MM-DD] [--docs DIR]
    python3 tools/record_run.py --render [--docs DIR]
    python3 tools/record_run.py --system fusion "what changed since the last run" [REPORT.json]
        (a run of tools/check_fusion.py, default out/fusion/check-fusion.json, into
        docs/results-fusion.json: Fusion's runs are numbered and counted on their own, in designs)

Run it once after every full `python3 tools/corpus.py run`. The report is
out/check-report.json unless another one is named. docs/results.json is the record
(one object per run, counts and percentages); docs/RESULTS.md is the same for people
and is rewritten from it every time, so edit neither by hand.

Parts are counted twice: every file, and distinct file names (the corpus holds most
parts in several releases); a distinct part counts as exact when every copy is exact.

Each kind of file is recorded apart (tools/check.py KINDS), never in one total: the parts'
counts are the run's own fields, as in every run before; the assemblies' are the block
`assemblies` of the run, from check-assemblies.json beside the report, taken only when its
record (check-assemblies.run.json) names the same importer binary and SolidCraft build as the
parts' report. A run without the block did not measure them (runs 1 to 41: parts only); it is
not a run with none. A report of a sample (--sample, --assembly-sample) is not recorded into
docs/. --docs DIR writes results.json, RESULTS.md and the pictures there instead (a scratch
record; the progress page then goes beside the report). The README's pictures are
docs/img/status-fusion.svg and status-inventor.svg, one per system, each with its PNG beside it
(tools/svgpng.py).
"""
import argparse, collections, datetime, json, os, subprocess, sys
import svgpng                               # the PNG beside each chart of docs/img

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
DATA = os.path.join(ROOT, "docs", "results.json")
TABLE = os.path.join(ROOT, "docs", "RESULTS.md")
CHART = os.path.join(ROOT, "docs", "img", "status-inventor.svg")
# Fusion's picture, beside Inventor's (the README shows each system's apart).
fusion_chart_path = lambda: os.path.join(os.path.dirname(CHART), "status-fusion.svg")
# Fusion's runs: a system's numbers are its own (tools/check_fusion.py; --system fusion).
FUSION_DATA = os.path.join(ROOT, "docs", "results-fusion.json")
FUSION_VERDICTS = [("solids", "SOLIDS"), ("incomplete", "INCOMPLETE"), ("no_reference", "NO REFERENCE"),
                   ("no_solid", "NO SOLID"), ("timeout", "TIMEOUT"), ("error", "ERROR")]
VERDICTS = [("exact", "EXACT"), ("within_tolerance", "WITHIN TOLERANCE"), ("import_only", "IMPORT ONLY"),
            ("differs", "DIFFERS"), ("no_reference", "NO REFERENCE"), ("no_solid", "NO SOLID")]
# What the plugin would give (the check's second measurement, `plugin.gives` of each part).
PLUGIN = [("history", "history"), ("import_only", "import only"), ("exact_body", "exact body"),
          ("history_unchecked", "history unchecked"), ("not_known", "not known")]
MEANING = """
## What the results mean

Each part's rebuilt history is compared with the solid stored in the file: body count, volume,
surface area, bounding box and centre of mass.

- **Exact**: the rebuilt history equals the stored solid.
- **Within tolerance**: equal within the accuracy of approximated faces stored in the file.
- **Import only**: equal, but the part has no history of its own (its body was imported whole or
  derived from another part in Inventor). Counted in Differs before run 8.
- **Correct** = exact + within tolerance + import only + no solid: what the user gets right.
- **Differs**: the history does not match yet; the plugin gives the exact solid as one body.
- **No reference**: the stored solid cannot be read yet, so the part is not checked.
- **No solid**: the file holds no solid body (sketches, skeletons, surfaces only) and the rebuilt
  history builds none, so there is nothing to compare; counted as correct (never as exact). Older runs
  counted these parts in No reference (a dash).
- **Other**: the check timed out, the rebuild failed, or the file could not be read.
- **Plugin gives history**: the results above are measured on the command script, which is run
  again without what SolidCraft refuses. The plugin writes a design document and has no second
  try; this column is the share of parts whose document, measured once, equals the stored solid
  with no feature lost, so that the plugin hands the user the history (measured since it has a
  number; a dash before).

Runs 1 to 6 used 4979 parts; from run 7 on, 2231 parts from public GitHub projects were added.

Assemblies (`.iam`) are counted on their own, never added to the parts. An assembly has no
stored solid of its own: each placed body is compared with its part's stored solid moved by the
composed placement (docs/inventor/MAPPING.md "Checking an assembly").

- **Exact**: every occurrence of the file is placed and every body is where its part and
  placement put it.
- **Incomplete**: what is placed is right, but occurrences are left out (file not found, no solid
  that can be carried over, ...) or placements not compared.
- **Differs**: a body is elsewhere, missing or extra, or SolidCraft did not open the design.
- **No reference**: nothing could be compared (nothing placed, or no part measured).
- **Bodies measured**: placed bodies SolidCraft measured in the design; the others are checked
  from the document's placements only (their parts are slow to measure).
- **Constraints**: read from the file, written as SolidCraft constraints, refused by SolidCraft,
  and not imported (refused counted apart).
- **Plugin exact**: the same check on the design the plugin would give (only the files below the
  opened assembly's folder); a dash when it was not measured.

Runs 1 to 41 measured parts only.
"""
# The assemblies' verdicts (tools/check_assembly.py) under the keys of their block.
ASSEMBLY_VERDICTS = [("exact", "ASSEMBLY EXACT"), ("incomplete", "ASSEMBLY INCOMPLETE"), ("differs", "ASSEMBLY DIFFERS"),
                     ("no_reference", "NO REFERENCE"), ("timeout", "TIMEOUT"), ("error", "ERROR")]
REFUSED = "assembly-constraint-refused"
def pct(n, total):
    return round(100 * n / total, 2) if total else 0.0


def measure(report):
    parts = json.load(open(report))
    n = len(parts)
    run = {"parts": n}
    for key, verdict in VERDICTS:
        run[key] = sum(1 for p in parts if p["result"] == verdict)
    run["other"] = n - sum(run[k] for k, _ in VERDICTS)
    names = {}
    for p in parts:
        names.setdefault(os.path.basename(p["part"]), []).append(p["result"] == "EXACT")
    run["distinct_parts"] = len(names)
    run["distinct_exact"] = sum(1 for v in names.values() if all(v))
    run["percent"] = {k: pct(run[k], n) for k in [k for k, _ in VERDICTS] + ["other"]}
    run["percent"]["distinct_exact"] = pct(run["distinct_exact"], len(names))
    gives = [p["plugin"]["gives"] for p in parts if p.get("plugin")]
    if gives:      # the check measured the document route too
        run["plugin"] = {key: gives.count(name) for key, name in PLUGIN}
        run["plugin"]["exact_but_exact_body"] = sum(1 for p in parts if p["result"] == "EXACT" and p.get("plugin", {}).get("gives") == "exact body")
        run["percent"]["plugin_history"] = pct(run["plugin"]["history"], n)
    try: took = json.load(open(report[:-len(".json")] + ".run.json")).get("seconds")
    except (OSError, ValueError): took = None
    if took is not None: run["seconds"] = took      # the parts' phase of the full run, without its retries
    return run


def measure_assemblies(rows, record):
    """The block `assemblies` of a run: the rows of check-assemblies.json counted, with its record."""
    n = len(rows)
    b = {"assemblies": n}
    for key, verdict in ASSEMBLY_VERDICTS:
        b[key] = sum(1 for r in rows if r["result"] == verdict)
    b["percent"] = {k: pct(b[k], n) for k, _ in ASSEMBLY_VERDICTS}
    total = lambda key, sub="totals", rs=rows: sum((r.get(sub) or {}).get(key, 0) for r in rs)
    left = collections.Counter()
    for r in rows: left.update(r.get("left_out") or {})
    b["occurrences"] = {"read": total("occurrences"), "placed": total("placed"), "suppressed": sum(r.get("suppressed", 0) for r in rows),
                        "left_out": sum(left.values()), "left_out_by_reason": dict(left.most_common(8))}
    b["bodies"] = {k: total(k, "bodies") for k in ("expected", "measured", "placement_only", "not_compared")}
    c = [r["constraints"] for r in rows if r.get("constraints")]
    read, written = sum(x.get("read") or 0 for x in c), sum(x.get("written") or 0 for x in c)
    refused = sum((x.get("left_out") or {}).get(REFUSED, 0) for x in c)
    b["constraints"] = {"read": read, "written": written, "refused": refused, "not_imported": read - written - refused}
    subs = [r["plugin"] for r in rows if r.get("plugin")]
    if subs:       # the check measured what the plugin would give (--plugin)
        b["plugin"] = {k: sum(1 for s in subs if s["result"] == v) for k, v in ASSEMBLY_VERDICTS}
        b["plugin"]["placed"] = total("placed", rs=subs)
        b["percent"]["plugin_exact"] = pct(b["plugin"]["exact"], n)
    if record.get("seconds") is not None: b["seconds"] = record["seconds"]
    return b


# The second stage of Fusion's check: each file written as a design and opened, counted in files.
FUSION_OPENED = [("exact", "DESIGN EXACT"), ("incomplete", "DESIGN INCOMPLETE"), ("differs", "DESIGN DIFFERS"),
                 ("no_reference", "NO REFERENCE"), ("no_solid", "NO SOLID"), ("timeout", "TIMEOUT"), ("error", "ERROR")]


# The third stage (check_fusion.py --plugin): each file imported through the installed plugin, counted in files.
FUSION_PLUGIN = [("exact", "PLUGIN EXACT"), ("incomplete", "PLUGIN INCOMPLETE"), ("unchecked", "PLUGIN UNCHECKED"), ("differs", "PLUGIN DIFFERS"),
                 ("no_reference", "NO REFERENCE"), ("no_solid", "NO SOLID"), ("refused", "REFUSED"), ("timeout", "TIMEOUT"), ("error", "ERROR")]


def measure_fusion(report):
    """The counts of a report of tools/check_fusion.py, and why it is not to be recorded (a
    sample) or None."""
    got = json.load(open(report))
    rows = got["designs"]
    run = {"designs": len(rows), "files": got["files"]}
    for key, verdict in FUSION_VERDICTS:
        run[key] = sum(1 for r in rows if r["result"] == verdict)
    run["bodies"] = sum(r.get("solids", 0) for r in rows)
    run["not_solids"] = sum(r.get("others", 0) for r in rows)
    if got.get("solidcraft"): run["solidcraft"] = got["solidcraft"]
    opened = [r["opened"] for r in rows if r.get("opened")]
    if opened:                                # the run wrote each file as a design and opened it
        o = {"files": len(opened)}
        for key, verdict in FUSION_OPENED:
            o[key] = sum(1 for x in opened if x["result"] == verdict)
        t = lambda name: sum((x.get("totals") or {}).get(name, 0) for x in opened)
        o["bodies"] = {"distinct": t("bodies"), "places": t("bodies_placed")}      # a body of a component placed n times is in n places
        o["occurrences"] = {"read": t("occurrences"), "placed": t("placed")}
        run["opened"] = o
    through = [x["plugin"] for x in opened if x.get("plugin")]
    if through:                               # the run imported each file through the plugin (--plugin)
        run["plugin"] = dict({"files": len(through)}, **{key: sum(1 for x in through if x["result"] == verdict) for key, verdict in FUSION_PLUGIN})
    if got.get("seconds") is not None: run["seconds"] = got["seconds"]      # the run, without the pass over its timeouts
    return run, got.get("sample")


# The plugin stage's verdicts as RESULTS.md names them.
FUSION_PLUGIN_NAMES = [(k, v.replace("PLUGIN ", "").capitalize()) for k, v in FUSION_PLUGIN]


def fusion_runs():
    try: return json.load(open(FUSION_DATA))
    except (OSError, ValueError): return []


def fusion_section(runs):
    """Fusion's part of RESULTS.md: the latest run and every run, counted in designs."""
    if not runs:
        return ["\n## Fusion designs (.f3d, .f3z)\n\nNo run yet: their solids are read, and nothing opens.\n"]
    r = runs[-1]; n = r["designs"]
    date = datetime.date.fromisoformat(r["date"]).strftime("%-d %B %Y")
    out = [f"\n## Fusion designs (.f3d, .f3z)\n\nA run measures the solids the importer reads from each design, as SolidCraft reads them, then each file "
           f"written as a design on the command line and opened, and, when the run has that stage, what the plugin gives for each file. "
           f"Latest: run {r['run']}, {date}, {n} designs in {r['files']} files.\n\n",
           "| Result | Designs | Share |\n|---|---:|---:|\n"]
    out += [f"| {'**' if k == 'solids' else ''}{v.capitalize()}{'**' if k == 'solids' else ''} | {r.get(k, 0)} | {share(r.get(k, 0), n)} |\n" for k, v in FUSION_VERDICTS]
    out.append(f"\n{r['bodies']} solid bodies carried over and read by SolidCraft as written.\n\n"
               "| Run | Date | Designs | Solids | Incomplete | No reference | No solid | Timeout | Error |\n|---:|---|---:|---:|---:|---:|---:|---:|---:|\n")
    for r in reversed(runs):
        n = r["designs"]
        out.append(f"| {r['run']} | {r['date']} | {n} | **{share(r['solids'], n)}** | " + " | ".join(share(r.get(k, 0), n) for k, _ in FUSION_VERDICTS[1:]) + " |\n")
    done = [r for r in runs if r.get("opened")]
    if done:
        o = done[-1]["opened"]; f = o["files"]
        out.append(f"\n### Opened as designs\n\nEach file written as one design (a `.f3z` with its member designs) and opened in SolidCraft: "
                   f"{o['bodies']['distinct']:,} solid bodies in {o['bodies']['places']:,} places, {o['occurrences']['placed']:,} of "
                   f"{o['occurrences']['read']:,} occurrences placed in run {done[-1]['run']}.\n\n"
                   "| Run | Date | Files | Exact | Incomplete | Differs | No reference | No solid | Timeout | Error |\n|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|\n")
        for r in reversed(done):
            o = r["opened"]; f = o["files"]
            out.append(f"| {r['run']} | {r['date']} | {f} | **{share(o['exact'], f)}** | " + " | ".join(share(o.get(k, 0), f) for k, _ in FUSION_OPENED[1:]) + " |\n")
        out.append("\n- **Exact**: every body and occurrence of the file is in the design, each body where its chain of occurrences has it "
                   "(volume, area and centre of mass of its stored solid).\n"
                   "- **Incomplete**: what is placed is right; bodies or occurrences are left out, each named.\n"
                   "- **Differs**: a body is not where the file has it, or SolidCraft did not open the design.\n")
    done = [r for r in runs if r.get("plugin")]
    if done:
        p = done[-1]["plugin"]; f = p["files"]
        out.append(f"\n### Through the plugin\n\nEach file imported by the installed plugin and its bodies compared with those the command line places, "
                   f"counted apart from the files opened as designs: {p['exact']:,} of {f:,} files exact in run {done[-1]['run']}"
                   + "".join(f", {p.get(k, 0):,} {v.lower()}" for k, v in FUSION_PLUGIN_NAMES[1:] if p.get(k, 0)) + ".\n\n"
                   "| Run | Date | Files | " + " | ".join(v for _, v in FUSION_PLUGIN_NAMES) + " |\n|---:|---|---:|" + "---:|" * len(FUSION_PLUGIN_NAMES) + "\n")
        for r in reversed(runs):
            p = r.get("plugin"); f = p["files"] if p else 0
            cells = [f"**{share(p['exact'], f)}**"] + [share(p.get(k, 0), f) for k, _ in FUSION_PLUGIN_NAMES[1:]] if p else ["–"] * len(FUSION_PLUGIN_NAMES)
            out.append(f"| {r['run']} | {r['date']} | {f if p else '–'} | " + " | ".join(cells) + " |\n")
        out.append("\n- **Exact**: every body the command line places is in the plugin's design, nothing else, nothing left out.\n"
                   "- **Incomplete**: what is in the design is right; bodies are left out, each named.\n"
                   "- **Unchecked**: as exact or incomplete, but SolidCraft confirmed no body inside the plugin; the import report says so first.\n"
                   "- **Differs**: a body that is not the command line's, or one missing that the report does not name.\n"
                   "- **Refused**: the import ended with a message and no design.\n")
    out.append("\n")
    out += [f"- **Fusion run {r['run']}** (`{r['commit']}`): {r['change']}\n" for r in reversed(runs)]
    out.append("\n- **Solids**: every solid body of the design is carried over, and SolidCraft reads each as it was written "
               "(closed, the same number of bodies, no face left out or turned over).\n"
               "- **Incomplete**: what is carried over is read as written; solid bodies are left out.\n"
               "- **No reference**: SolidCraft does not read a solid as written, or it cannot be read at all.\n"
               "- **No solid**: the design holds no solid body (sketches, surfaces, or only other designs).\n")
    return out


def beside(report):
    """The blocks of the other kinds measured with the parts' report: {key: block}. A kind's report
    is taken when its record names the same importer binary and SolidCraft build."""
    import check                  # the kinds and their report files
    folder = os.path.dirname(os.path.abspath(report))
    try: parts = json.load(open(os.path.join(folder, os.path.basename(report)[:-len(".json")] + ".run.json")))
    except (OSError, ValueError): parts = {}
    blocks = {}
    for kind in check.KINDS[1:]:
        base = os.path.join(folder, kind["report"])
        try: rows, record = json.load(open(base + ".json")), json.load(open(base + ".run.json"))
        except (OSError, ValueError):
            print(f"{kind['title']}: no report with its record beside {report}; not recorded", file=sys.stderr); continue
        other = [k for k in ("importer", "solidcraft") if parts.get(k) != record.get(k)]
        if other:
            print(f"{kind['title']}: their report was written with another {' and '.join(other)} than the parts'; not recorded", file=sys.stderr); continue
        blocks[kind["key"]] = dict(MEASURE[kind["key"]](rows, record), sample=True) if record.get("sample") else MEASURE[kind["key"]](rows, record)
    return blocks


MEASURE = {"assemblies": measure_assemblies}      # a kind's block, by its key in tools/check.py KINDS


def solidcraft_of(report):
    """The SolidCraft version the parts' report was measured with ("0.49.1" of the record's build
    "0.49.1-258289760-1795608472"), or None without a record."""
    try: build = json.load(open(report[:-len(".json")] + ".run.json")).get("solidcraft") or ""
    except (OSError, ValueError): return None
    return build.split("-")[0] or None


def sampled(report, blocks):
    """The kinds whose report is of a sample."""
    try: parts = json.load(open(report[:-len(".json")] + ".run.json"))
    except (OSError, ValueError): parts = {}
    return (["parts"] if parts.get("sample") else []) + [k for k, b in blocks.items() if b.get("sample")]


def share(n, total):
    p = 100 * n / total if total else 0.0
    return "<0.1 %" if 0 < p < 0.05 else f"{p:.1f} %"


def latest_assemblies(runs):
    """The latest run's assemblies (or the last run that measured them) as a table of their own."""
    a = next((r for r in reversed(runs) if "assemblies" in r), None)
    out = ["\n### Assemblies (.iam)\n\n"]
    if not a:
        return out + ["No run has measured the assemblies yet (runs 1 to 41 measured parts only).\n"]
    b, n = a["assemblies"], a["assemblies"]["assemblies"]
    row = lambda name, v, sub=False: (f"| &emsp;{name} | {v} | {share(v, n)} |\n" if sub else f"| **{name}** | **{v}** | **{share(v, n)}** |\n")
    o, bd, c = b["occurrences"], b["bodies"], b["constraints"]
    reasons = ", ".join(f"`{k}` {v}" for k, v in o["left_out_by_reason"].items()) or "none"
    out += ([f"Measured in run {a['run']}, not in run {runs[-1]['run']}.\n\n"] if a is not runs[-1] else []) + [
        f"{n} assemblies{' (a sample)' if b.get('sample') else ''}, counted apart from the parts.\n\n",
        "| Result | Assemblies | Share |\n|---|---:|---:|\n",
        row("Exact", b["exact"]), row("Incomplete (occurrences left out)", b["incomplete"]), row("Differs", b["differs"]),
        row("Unchecked or failed", b["no_reference"] + b["timeout"] + b["error"]), row("No reference", b["no_reference"], True),
        row("Timeout", b["timeout"], True), row("Error", b["error"], True),
        f"\nOccurrences: {o['read']} read, {o['placed']} placed, {o['suppressed']} suppressed (not placed, as Inventor shows them), "
        f"{o['left_out']} left out; the most by reason: {reasons}.\n\n",
        f"Placed bodies: {bd['expected']}; {bd['measured']} measured, {bd['placement_only']} placement only, {bd['not_compared']} not compared.\n\n",
        f"Constraints: {c['read']} read, {c['written']} written, {c['refused']} refused by SolidCraft, {c['not_imported']} not imported.\n"]
    if "plugin" in b:
        p = b["plugin"]
        out.append(f"\nThe plugin would give: {p['exact']} exact ({share(p['exact'], n)}), {p['incomplete']} incomplete, {p['differs']} differ, "
                   f"{p['no_reference'] + p['timeout'] + p['error']} unchecked or failed; {p['placed']} occurrences placed.\n")
    return out


def all_assemblies(runs):
    """Every run that measured the assemblies, newest first."""
    done = [r for r in reversed(runs) if "assemblies" in r]
    out = ["\n### Assemblies (.iam)\n\n"]
    if not done:
        return out + ["None yet: runs 1 to 41 measured parts only.\n"]
    out += ["Newest first. Shares of all assemblies in that run; runs without a row measured parts only.\n\n",
            "| Run | Date | Assemblies | Exact | Incomplete | Differs | No reference | Timeout | Error | Occurrences placed | Bodies measured | Constraints written | Plugin exact |\n",
            "|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|\n"]
    for r in done:
        b = r["assemblies"]; n = b["assemblies"]
        cell = lambda k: share(b[k], n)
        out.append(f"| {r['run']} | {r['date']} | {n} | **{cell('exact')}** | {cell('incomplete')} | {cell('differs')} | {cell('no_reference')} | "
                   f"{cell('timeout')} | {cell('error')} | {b['occurrences']['placed']} of {b['occurrences']['read']} | "
                   f"{b['bodies']['measured']} of {b['bodies']['expected']} | {b['constraints']['written']} of {b['constraints']['read']} | "
                   f"{share(b['plugin']['exact'], n) if 'plugin' in b else '–'} |\n")
    return out


def render(runs):
    out = ["<!-- Written by tools/record_run.py from docs/results.json; do not edit by hand. -->\n",
           "# Test results\n\n",
           "How the importer does on the test corpus, measured after every full run: Inventor's parts and\n"
           "assemblies first, Fusion's designs after them. Each system has its own files, runs and numbers.\n"]
    if runs:
        r = runs[-1]
        n = r["parts"]
        date = datetime.date.fromisoformat(r["date"]).strftime("%-d %B %Y")
        get = lambda k: r.get(k, 0)
        correct = get("exact") + get("within_tolerance") + get("import_only") + get("no_solid")
        unchecked = get("no_reference") + get("other")
        row = lambda name, v, sub=False: (f"| &emsp;{name} | {v} | {share(v, n)} |\n" if sub
                                          else f"| **{name}** | **{v}** | **{share(v, n)}** |\n")
        out += [f"\n## Latest: run {r['run']}, {date}\n\n",
                f"{r['change'][0].upper() + r['change'][1:]}.\n\n### Parts (.ipt)\n\n",
                f"{n} parts.\n\n",
                "| Result | Parts | Share |\n|---|---:|---:|\n",
                row("Correct", correct), row("Exact", get("exact"), True),
                row("Within tolerance", get("within_tolerance"), True), row("Import only", get("import_only"), True),
                row("No solid in the file", get("no_solid"), True) if "no_solid" in r else "",
                row("Differs (exact solid, no history)", get("differs")),
                row("Unchecked or failed", unchecked), row("No reference", get("no_reference"), True),
                row("Other", get("other"), True),
                f"\nCounted by file name instead ({r['distinct_parts']} distinct parts, each exact only when "
                f"every copy is): {r['distinct_exact']} exact ({share(r['distinct_exact'], r['distinct_parts'])}).\n",
                *latest_assemblies(runs),
                "\n## All runs\n\n### Parts (.ipt)\n\nNewest first. Shares of all parts in that run.\n\n",
                "| Run | Date | Parts | Correct | Exact | Import only | Differs | No reference | No solid | Other | Plugin gives history |\n",
                "|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|\n"]
        for r in reversed(runs):
            n = r["parts"]
            c = r["exact"] + r["within_tolerance"] + r.get("import_only", 0) + r.get("no_solid", 0)
            cell = lambda k: share(r[k], n) if k in r else "–"
            out.append(f"| {r['run']} | {r['date']} | {n} | **{share(c, n)}** | {cell('exact')} | "
                       f"{cell('import_only')} | {cell('differs')} | {cell('no_reference')} | {cell('no_solid')} | {cell('other')} | "
                       f"{share(r['plugin']['history'], n) if 'plugin' in r else '–'} |\n")
        out.append("\nBefore run 8, import-only parts were counted in Differs, so Correct is lower there. "
                   "Before run 26, files with no solid body were counted in No reference.\n")
        out += all_assemblies(runs)
        out.append("\n## What changed\n\n")
        for r in reversed(runs):
            out.append(f"- **Run {r['run']}** (`{r['commit']}`): {r['change']}\n")
    out.append(MEANING)
    out += fusion_section(fusion_runs())
    open(TABLE, "w").write("".join(out))
    if runs:
        svgpng.write_svg(CHART, chart(runs[-1], next((x for x in reversed(runs) if "assemblies" in x), None)))
    svgpng.write_svg(fusion_chart_path(), fusion_chart())


# The README's pictures, one per system: the last run as one bar, in three groups as the user sees
# them. A file with no solid body counts as correct (owner's decision, 2026-11-21): the user gets
# all it holds. Inventor's bar adds its parts and assemblies (chart()); everywhere else they are
# counted apart. Fusion's picture uses the same colours.
# (key, label, verdicts, fill light, fill dark, text in fill light, text in fill dark)
GROUPS = [("good", "Correct", ["exact", "within_tolerance", "import_only", "no_solid"], "#0ca30c", "#0ca30c", "#fff", "#fff"),
          ("solid", "Exact solid, no history", ["differs"], "#c3c2b7", "#5d5c58", "#0b0b0b", "#f0efec"),
          ("bad", "Unchecked or failed", ["no_reference", "other"], "#d03b3b", "#d03b3b", "#fff", "#fff")]
# The assemblies' bar (from the first run that measured them). The colours are the parts' groups of
# the same key.
ASSEMBLY_GROUPS = [("good", "Exact", ["exact"]), ("solid", "Incomplete (parts left out)", ["incomplete"]),
                   ("bad", "Differs, unchecked or failed", ["differs", "no_reference", "timeout", "error"])]
# The legend: one line for both bars.
LEGEND = {"good": "Opens correctly", "solid": "Exact solid without history", "bad": "Not yet"}
LEGEND_WITH_ASSEMBLIES = {"solid": "Exact solid without history, or parts left out"}
FUSION_LEGEND = {"good": "Opens correctly", "solid": "Bodies left out", "bad": "Not yet"}
# The systems whose files do not open yet: a row with no bar (title, its files, where it stands).
NOT_MEASURED = [("Fusion designs", ".f3d and .f3z files", "In work: the solids are read, designs do not open yet")]


def fusion_release():
    """Where the plugin stands for Fusion: the newest release tag when its plugin.json names the
    Fusion importer (f3d), False when that release does not, None when git cannot say."""
    try:
        tag = subprocess.run(["git", "-C", ROOT, "describe", "--tags", "--abbrev=0", "--match", "v*"],
                             capture_output=True, text=True, timeout=10)
        if tag.returncode != 0:
            return None
        tag = tag.stdout.strip()
        manifest = subprocess.run(["git", "-C", ROOT, "show", f"{tag}:autodesk-import/plugin.json"],
                                  capture_output=True, text=True, timeout=10)
    except (OSError, subprocess.TimeoutExpired):
        return None
    return tag if manifest.returncode == 0 and '"f3d"' in manifest.stdout else False


def fusion_plugin_words(release):
    """fusion_release() in words: whether a user gets Fusion files from the plugin today."""
    if release:
        return f"in the plugin since {release}"
    return "in the plugin from the next release" if release is False else "the plugin's release not known"


# Fusion's bar, once a release's plugin opens Fusion files: what the plugin gives for each file.
# A file with no solid body counts as correct, as for the parts.
FUSION_GROUPS = [("good", "Exact", ["exact", "no_solid"]), ("solid", "Incomplete (bodies left out)", ["incomplete"]),
                 ("bad", "Refused, unchecked or failed", ["unchecked", "differs", "no_reference", "refused", "timeout", "error"])]


def fusion_row():
    """Fusion's latest run as a bar (the run, the row), or None while no release's plugin opens
    Fusion files or no run measured the plugin."""
    runs = fusion_runs()
    if not runs or not runs[-1].get("plugin") or not fusion_release():
        return None
    r, p = runs[-1], runs[-1]["plugin"]
    return r, ("Fusion designs", f"{p['files']:,} .f3d and .f3z files", "files", p["files"],
               [(k, name, sum(p.get(v, 0) for v in verdicts)) for k, name, verdicts in FUSION_GROUPS])


def not_open():
    """NOT_MEASURED with what Fusion's latest run says: the share of designs whose solids are
    all read, since that is measured although nothing opens. Nothing once Fusion has its bar."""
    runs = fusion_runs()
    if not runs:
        return NOT_MEASURED
    if fusion_row():
        return []
    r = runs[-1]
    if r.get("opened"):
        o = r["opened"]
        return [("Fusion designs", f"{o['files']:,} files",
                 f"In work: {100 * o['exact'] / o['files']:.0f} % open exact as designs; {fusion_plugin_words(fusion_release())}")]
    return [("Fusion designs", f"{r['designs']:,} designs",
             f"In work: all solids read in {100 * r['solids'] / r['designs']:.0f} % of the designs; they do not open yet")]


def chart(r, a=None):
    """The Inventor picture of run `r`: one bar for its files, parts and, with `a` (the latest run
    that measured the assemblies), the assemblies added in (owner, 2026-12-05: the README shows
    one bar per system; RESULTS.md keeps them apart)."""
    count = lambda run, groups: {k: sum(run.get(v, 0) for v in verdicts) for k, _name, verdicts, *_ in groups}
    segs, n = count(r, GROUPS), r["parts"]
    sub, when = f"{n:,} .ipt files", f"Inventor run {r['run']}, {day(r)}"
    label = f"Inventor run {r['run']}: {segs['good']} of {n} Inventor parts open correctly"
    if a:
        b = a["assemblies"]
        more = count(b, ASSEMBLY_GROUPS)
        label += f"; with the assemblies (run {a['run']}): {segs['good'] + more['good']} of {n + b['assemblies']} files"
        segs = {k: segs[k] + more[k] for k in segs}
        n += b["assemblies"]
        sub = f"{r['parts']:,} .ipt and {b['assemblies']:,} .iam files"
        if a["run"] != r["run"]:
            when += f" · assemblies: run {a['run']}, {day(a)}"
    names = dict(LEGEND, **(LEGEND_WITH_ASSEMBLIES if a else {}))
    row = ("Inventor files", sub, "files", n, [(k, names[k], segs[k]) for k, *_ in GROUPS])
    return picture("Inventor: opens correctly", [row], [], when, label, names)


def fusion_chart():
    """The Fusion picture: its latest run as a bar once a release's plugin opens Fusion files,
    before that a row that says where it stands."""
    fusion, pending = fusion_row(), not_open()
    rows, label, when = [], "Fusion designs", "no run yet"
    if fusion:
        rows = [fusion[1]]
        label = f"Fusion run {fusion[0]['run']}: {good(rows[0][4])} of {rows[0][3]} files open exact through the plugin"
        when = f"Fusion run {fusion[0]['run']}, {day(fusion[0])}"
    elif fusion_runs():
        when = f"Fusion run {fusion_runs()[-1]['run']}, {day(fusion_runs()[-1])}"
    label += "".join(f"; {title}: {where[0].lower() + where[1:]}" for title, _sub, where in pending)
    return picture("Fusion: opens correctly", rows, pending, when, label, FUSION_LEGEND)


good = lambda segs: segs[0][2] if segs and segs[0][0] == "good" else 0
day = lambda x: datetime.date.fromisoformat(x["date"]).strftime("%-d %B %Y")


def picture(title, rows, pending, when, label, names):
    """One system's picture under `title`: a bar per kind of file (title, files, unit, count, segments), a row
    with no bar for each of `pending`, the legend `names` for the groups the bars use."""
    W, PAD, GAP, ROW, BAR_H = 760, 24, 2, 54, 26
    BAR_X = 250
    rows = [(t, sub, unit, n, [s for s in segs if s[2]]) for t, sub, unit, n, segs in rows]
    used = [g for g in GROUPS if any(s[0] == g[0] for *_, segs in rows for s in segs)]
    var = lambda i: "".join(f"--{g[0]}:{g[3 + i]};--{g[0]}-t:{g[5 + i]};" for g in used)
    top, head = 36, 76          # the title's baseline; the rows start below the header's rule
    H = head + ROW * (len(rows) + len(pending)) + (30 if used else 0)
    out = [f'<svg xmlns="http://www.w3.org/2000/svg" width="{W}" height="{H}" viewBox="0 0 {W} {H}" '
           f'role="img" aria-label="{label}">',
           "<style>",
           "svg{--bg:#fcfcfb;--ink:#0b0b0b;--ink2:#52514e;--line:rgba(11,11,11,.10);" + var(0) + "}",
           "@media (prefers-color-scheme:dark){svg{--bg:#1a1a19;--ink:#f0efec;--ink2:#c3c2b7;"
           "--line:rgba(255,255,255,.10);" + var(1) + "}}",
           "text{font-family:system-ui,-apple-system,'Segoe UI',sans-serif;fill:var(--ink)}",
           ".s{fill:var(--ink2);font-size:13px}",
           "</style>",
           f'<rect x="0.5" y="0.5" width="{W - 1}" height="{H - 1}" rx="8" fill="var(--bg)" stroke="var(--line)"/>',
           f'<text x="{PAD}" y="{top}" font-size="20" font-weight="700" letter-spacing="-.2">{title}</text>',
           f'<text x="{W - PAD}" y="{top}" class="s" text-anchor="end">{when}</text>',
           f'<line x1="{PAD}" y1="{top + 18}" x2="{W - PAD}" y2="{top + 18}" stroke="var(--line)"/>']
    y = head
    for title, sub, unit, n, segs in rows:
        out += [f'<text x="{PAD}" y="{y + 12}" font-size="15" font-weight="600">{title}</text>',
                f'<text x="{PAD}" y="{y + 30}" class="s">{sub}</text>']
        usable = W - PAD - BAR_X - GAP * (len(segs) - 1)
        x = BAR_X
        for k, name, v in segs:
            w = usable * v / n
            share = f"{100 * v / n:.0f} %"
            out.append(f'<rect x="{x:.1f}" y="{y}" width="{max(w, 1):.1f}" height="{BAR_H}" rx="4" fill="var(--{k})">'
                       f'<title>{name}: {v} {unit} ({100 * v / n:.1f} %)</title></rect>')
            if w >= 8 * len(share) + 16:
                out.append(f'<text x="{x + 8:.1f}" y="{y + 17.5}" font-size="12" font-weight="600" '
                           f'style="fill:var(--{k}-t)">{share}</text>')
            x += w + GAP
        y += ROW
    for title, sub, where in pending:
        out += [f'<text x="{PAD}" y="{y + 12}" font-size="15" font-weight="600">{title}</text>',
                f'<text x="{PAD}" y="{y + 30}" class="s">{sub}</text>',
                f'<rect x="{BAR_X + .5}" y="{y + .5}" width="{W - PAD - BAR_X - 1}" height="{BAR_H - 1}" rx="4" fill="none" '
                f'stroke="var(--ink2)" stroke-opacity=".45" stroke-dasharray="4 4"/>',
                f'<text x="{BAR_X + 10}" y="{y + 17.5}" class="s">{where}</text>']
        y += ROW
    lx, ly = PAD, y + 8         # the legend flows: each entry takes the room its text needs
    for g in used:
        out.append(f'<rect x="{lx:.1f}" y="{ly - 10}" width="12" height="12" rx="3" fill="var(--{g[0]})"/>'
                   f'<text x="{lx + 20:.1f}" y="{ly}" font-size="13">{names[g[0]]}</text>')
        lx += 20 + 6.6 * len(names[g[0]]) + 22
    out.append("</svg>\n")
    return "\n".join(out)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("change", nargs="?")
    ap.add_argument("report", nargs="?", default=os.path.join(ROOT, "out", "check-report.json"))
    ap.add_argument("--commit")
    ap.add_argument("--date")
    ap.add_argument("--render", action="store_true", help="only rewrite RESULTS.md from results.json")
    ap.add_argument("--docs", help="the folder of results.json, RESULTS.md and the pictures in img/ (default docs/)")
    ap.add_argument("--system", choices=("inventor", "fusion"), default="inventor",
                    help="the system whose run is recorded: fusion reads out/fusion/check-fusion.json and writes docs/results-fusion.json")
    a = ap.parse_args()
    global DATA, TABLE, CHART, FUSION_DATA
    if a.docs:
        DATA, TABLE, CHART, FUSION_DATA = (os.path.join(os.path.abspath(a.docs), *f) for f in (["results.json"], ["RESULTS.md"], ["img", "status-inventor.svg"], ["results-fusion.json"]))
    runs = json.load(open(DATA)) if os.path.exists(DATA) else []
    if a.system == "fusion" and not a.render:
        if not a.change:
            ap.error("say what changed since the last run")
        report = a.report if a.report != os.path.join(ROOT, "out", "check-report.json") else os.path.join(ROOT, "out", "fusion", "check-fusion.json")
        counts, sample = measure_fusion(report)
        if sample and not a.docs:
            sys.exit("the report is %s: a sample is not recorded in docs/ (give --docs DIR for a scratch record)" % sample)
        fruns = fusion_runs()
        now = datetime.datetime.now()
        commit = a.commit or subprocess.check_output(["git", "-C", ROOT, "rev-parse", "--short", "HEAD"], text=True).strip()
        run = dict({"run": len(fruns) + 1, "date": a.date or now.date().isoformat(), "time": now.strftime("%H:%M"), "commit": commit, "change": a.change}, **counts)
        fruns.append(run)
        with open(FUSION_DATA, "w") as f:
            json.dump(fruns, f, indent=1)
            f.write("\n")
        print(json.dumps(run))
    elif not a.render:
        if not a.change:
            ap.error("say what changed since the last run")
        commit = a.commit or subprocess.check_output(
            ["git", "-C", ROOT, "rev-parse", "--short", "HEAD"], text=True).strip()
        now = datetime.datetime.now()       # the time the run is recorded (runs 1 to 3 have none)
        run = {"run": len(runs) + 1, "date": a.date or now.date().isoformat(), "time": now.strftime("%H:%M"),
               "commit": commit, "change": a.change}
        run.update(measure(a.report))
        sc = solidcraft_of(a.report)
        if sc: run["solidcraft"] = sc       # tools/release.py verifies a release on this run's version
        blocks = beside(a.report)
        if sampled(a.report, blocks) and not a.docs:
            sys.exit("the report of %s is a sample: a sample is not recorded in docs/ (give --docs DIR for a scratch record)"
                     % " and ".join(sampled(a.report, blocks)))
        run.update(blocks)
        runs.append(run)
        with open(DATA, "w") as f:
            json.dump(runs, f, indent=1)
            f.write("\n")
        print(json.dumps(run))
    render(runs)
    import progress            # the progress page shows the new run
    progress.write(**({"out": os.path.dirname(os.path.abspath(a.report)), "data": DATA} if a.docs else {}))


if __name__ == "__main__":
    main()
