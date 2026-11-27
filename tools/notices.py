#!/usr/bin/env python3
"""Writes THIRD-PARTY-NOTICES.md: the crates built into what a release carries (the plugin and
inventor2sc), each with its version, licence and source, read from `cargo metadata` (Cargo.lock).

    python3 tools/notices.py            write the file
    python3 tools/notices.py --check    exit 1 when the file is not what would be written

Run it after a change to Cargo.lock; tests/test_notices.py fails when the file is stale."""
import json
import os
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
FILE = os.path.join(ROOT, 'THIRD-PARTY-NOTICES.md')


def crates():
    """The crates the workspace's own crates are built with (not build tools, not test crates):
    [(name, version, licence, source)], sorted."""
    meta = json.loads(subprocess.run(['cargo', 'metadata', '--format-version', '1', '--locked', '--offline'],
                                     cwd=ROOT, capture_output=True, text=True, check=True).stdout)
    package = {p['id']: p for p in meta['packages']}
    node = {n['id']: n for n in meta['resolve']['nodes']}
    own, seen = set(meta['workspace_members']), set()
    todo = list(own)
    while todo:
        for dep in node[todo.pop()]['deps']:
            if dep['pkg'] not in seen and any(k['kind'] in (None, 'normal') for k in dep['dep_kinds']):
                seen.add(dep['pkg'])
                todo.append(dep['pkg'])
    return sorted((p['name'], p['version'], (p['license'] or 'see its source').replace('/', ' OR '),
                   p.get('repository') or f'https://crates.io/crates/{p["name"]}')
                  for p in (package[i] for i in seen - own))


def text():
    rows = crates()
    out = ['# Third-party notices', '',
           'The plugin (`inventor-import.zip`) and the command-line importer (`inventor2sc`) are built',
           f'with the {len(rows)} Rust crates below, each under the licence named, whose text is in the',
           "crate's source. Not every crate ends up in every file: the plugin holds fewer than the",
           'command-line importer. This file is written by `tools/notices.py` from `Cargo.lock`.', '',
           '| Crate | Version | Licence | Source |', '|---|---|---|---|']
    out += [f'| {n} | {v} | {lic} | <{src}> |' for n, v, lic, src in rows]
    return '\n'.join(out) + '\n'


def main(argv=None):
    argv = sys.argv[1:] if argv is None else argv
    new = text()
    if '--check' in argv:
        old = open(FILE, encoding='utf-8').read() if os.path.exists(FILE) else ''
        if old != new:
            print('THIRD-PARTY-NOTICES.md is stale: run python3 tools/notices.py')
            return 1
        return 0
    with open(FILE, 'w', encoding='utf-8') as f:
        f.write(new)
    print(f'{os.path.relpath(FILE, ROOT)}: {len(crates())} crates')
    return 0


if __name__ == '__main__':
    sys.exit(main())
