"""A stand-in for `solidcraft-cli` in the tests of the batch import scripts.

It answers `--keep-plugin-approvals run JOB --allow-errors --results --json-out OUT` the way SolidCraft 0.45.0 with the
plugin does (seen 2026-11-21): the reply as JSON with sorted keys and two spaces, the saved
design in the working folder, and on a failure one `error:` line and exit code 1 with no reply.
What the "plugin" gives follows from the part's name: `broken` cannot be opened, `exact` is the
exact body (the kept history with the option `content` set to `history`), `unchecked` has no reference,
`slow` takes a minute, everything else is a history that equals the stored solid.
`STANDIN_NO_PLUGIN` in the environment: no importer is installed.
"""
import json
import os
import sys
import time


def main(argv):
    # the plugin reads the mapping file beside the part with the approval given at Install,
    # which a run uses only with this flag (SolidCraft 0.46.2)
    if argv[:1] != ["--keep-plugin-approvals"]:
        print(f"error: the plugin would run without its approvals: {' '.join(argv)}", file=sys.stderr)
        return 2
    argv = argv[1:]
    if len(argv) < 2 or argv[0] != "run" or "--allow-errors" not in argv or "--results" not in argv:
        print(f"error: the stand-in does not know: {' '.join(argv)}", file=sys.stderr)
        return 2
    out = argv[argv.index("--json-out") + 1]
    with open(argv[1], encoding="utf-8") as f:
        steps = json.load(f)
    load, save = steps
    assert load["command"] == "file.import" and save["command"] == "file.save", steps
    source, target = load["params"]["path"], save["params"]["path"]
    keep = load["params"].get("options", {}).get("content") == "history"
    assert os.path.basename(source) == source and os.path.basename(target) == target, steps
    if os.environ.get("STANDIN_NO_PLUGIN"):
        print("error: step 1 (file.import): invalid parameters for `file.import`: no installed, "
              "enabled importer plugin reads this file", file=sys.stderr)
        return 1
    if not os.path.isfile(source):
        print(f"error: step 1 (file.import): {source}: no such file", file=sys.stderr)
        return 1
    name = source.lower()
    if "slow" in name:
        time.sleep(60)
    if "broken" in name:
        print(f"error: step 1 (file.import): Inventor Import could not open {source}: "
              "not a readable compound file: sector past the end", file=sys.stderr)
        return 1
    if "exact" in name and keep:
        design, status = "feature history, kept on request", "differs"
        summary = "Inventor 2024 part: 6 of 6 features carried over; kept on request, does NOT match the part"
    elif "exact" in name:
        design, status = "exact body", "differs"
        summary = 'Inventor 2024 part: the exact body, not the feature history; "Fillet1" & <more> differ'
    elif "unchecked" in name:
        design, status = "feature history", "no reference"
        summary = "Inventor 2012 part: 2 of 2 features carried over; not checked"
    else:
        design, status = "feature history", "exact"
        summary = "Inventor 2024 part: 1 of 1 features carried over; checked: the history equals the stored solid"
    if os.path.exists(target):
        print(f"error: the stand-in was asked to overwrite {target}", file=sys.stderr)
        return 1
    with open(target, "w", encoding="utf-8") as f:
        f.write(f"{design} of {source}\n")
    reply = [
        {
            "bodies": 1,
            "errors": 0,
            "features": 2,
            "format": "inventor-import.open",
            "loss_report": {
                "details": {
                    "check": {"differences": [], "status": status},
                    "design": design,
                    "features": [{"kind": "extrude", "name": "Extrusion1", "status": "carried over"}],
                },
                "items": [],
                "summary": summary,
            },
            "name": os.path.splitext(source)[0],
            "path": source,
            "plugin": "Inventor Import",
        },
        {"bytes": 1, "name": os.path.splitext(target)[0], "path": target},
    ]
    with open(out, "w", encoding="utf-8") as f:
        json.dump(reply, f, indent=2, sort_keys=True, ensure_ascii=False)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
