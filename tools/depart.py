#!/usr/bin/env python3
"""Find the feature at which a part's rebuild departs from the history kept in the file.

usage: python3 tools/depart.py PART_OR_DIR ... [--all] [--jobs J] [--timeout SECONDS]
                               [--cache DIR | --no-cache] [--out DIR] [--json FILE] [--brief]

An Inventor part keeps, with its stored solid, the bodies as they were after each feature's
own step (docs/inventor/FORMAT.md "The history behind the model"). For every PART the `autodesk2sc` program
rebuilds the command script headless (with its retries, as tools/check.py does), rolls the
rebuilt design to each feature in turn (`timeline.roll_to`, `inspect.measure`) and compares
the bodies there with the file's bodies after that feature's step, written as STEP and
measured the same way: body count, volume, area, bounding box and centre of mass, by the
check's own rule (docs/inventor/MAPPING.md "Where a rebuild departs"). Printed for each part:

  - the first feature after which the two differ, its kind, what was asked of SolidCraft
    for it (extent, radius, edge count, pattern counts, ...), its loss items and the numbers
    on both sides, with what the feature itself changed on each side (after it minus after
    the feature before);
  - the features before it that are equal, and those that cannot be compared and why: a
    feature without a step of its own in that history (a cut that makes no face, a feature
    the file did not build), a body brought in whole, a body of that moment the reader
    cannot carry over.

Features are compared in the file's order up to the first that differs; --all compares
every feature (a later feature can make the bodies equal again). A feature SolidCraft
refused, or one that is not carried over, keeps the bodies of the feature before it, so it
shows as the one that departs. With more than one part a table by kind of the departing
feature follows. --brief prints one line per part. --json FILE writes everything found
(the `NAME.depart.json` of each part) for scripts.

SolidCraft's answers are taken from and kept in the check's cache (out/cache/, the folder
tools/check.py uses; --cache DIR names another, --no-cache asks everything anew). Per-part
files go to a temporary folder (--out DIR keeps them there). --jobs is 4 unless given;
solidcraft-cli can take several GB on a large part. --timeout limits each part (600 s)."""
import collections, json, os, shutil, sys, tempfile
from concurrent.futures import ThreadPoolExecutor
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, ROOT); sys.path.insert(0, os.path.join(ROOT, 'tools'))
import autodesk2sc, check

TIMEOUT = 600


def look(n, path, out, mode='--depart', timeout=TIMEOUT, cache=None, keep=False):
    """What `autodesk2sc --depart` finds for the part: its NAME.depart.json with `file` and `loss`
    (the report's loss items), or `error`."""
    name = os.path.splitext(os.path.basename(path))[0]
    folder = os.path.join(out, '%05d' % n)
    shutil.rmtree(folder, ignore_errors=True)
    found = {'part': name, 'file': path}
    try:
        run = check.run_limited([autodesk2sc.tool(), path, mode, '-o', folder] + (['--cache', cache] if cache else []), timeout)
        if run is None: return dict(found, error='no result after %g s (killed)' % timeout)
        try:
            found.update(json.load(open(os.path.join(folder, name + '.depart.json'), encoding='utf-8')))
        except (OSError, ValueError):
            try: rebuild = json.load(open(os.path.join(folder, name + '.report.json'), encoding='utf-8')).get('rebuild') or {}
            except (OSError, ValueError): rebuild = {}
            return dict(found, error=rebuild.get('message') or autodesk2sc._last_line(run[2], run[1])[:300])
        try: found['loss'] = json.load(open(os.path.join(folder, name + '.report.json'), encoding='utf-8')).get('loss', [])
        except (OSError, ValueError): found['loss'] = []
        return found
    finally:
        if not keep: shutil.rmtree(folder, ignore_errors=True)


def departing(found):
    """(the feature after which the bodies differ or None, the one compared equal before it or
    None, the features between that could not be compared) of a part's result."""
    feats = found.get('features') or []
    by = {f['name']: f for f in feats}
    d = found.get('departs') or {}
    return by.get(d.get('at')), by.get(d.get('equal_after')), [by[n] for n in d.get('not_compared') or [] if n in by]


def kind_of(found):
    """The group a part falls into by where it departs: the kind of the departing feature (with
    its status when it is not built as the file has it), or why there is none."""
    if found.get('error'): return 'not looked at'
    at, _, between = departing(found)
    if at: return at['kind'] + ('' if at['status'] == 'built' else ' (%s)' % at['status'])
    if found.get('verdict') != 'differs': return 'no departure (%s)' % (found.get('verdict') or 'not compared')
    if between: return 'not compared: ' + '/'.join(sorted({f['kind'] for f in between}))
    return 'after the last feature'


def number(v, digits=4, sign=False):
    return '—' if v is None else '{:{}.{}f}'.format(v, '+,' if sign else ',', digits)


def measure_line(label, m):
    if not m: return '    %-8s no body' % label
    box = ' … '.join('(%s)' % ', '.join('%.4f' % c for c in m[k]) for k in ('min', 'max')) if m.get('min') and None not in m['min'] else '—'
    com = '(%s)' % ', '.join('%.4f' % c for c in m['com']) if m.get('com') else '—'
    return '    %-8s bodies %d  volume %s mm³  area %s mm²  box %s  centre %s' % (label, m['bodies'], number(m.get('volume')), number(m.get('area')), box, com)


def inputs_line(inputs):
    show = lambda v: json.dumps(v, ensure_ascii=False) if isinstance(v, (list, dict)) else str(v)
    return ', '.join('%s %s' % (k.replace('_', ' '), show(v)) for k, v in (inputs or {}).items() if v is not None and v is not False)


def delta(after, before, key):
    """What a feature changed: the number after it minus the one after the feature before."""
    if not after: return None
    return after[key] - (before[key] if before else 0.0)


def describe(found, brief=False):
    """The lines printed for one part."""
    name = os.path.basename(found.get('file') or found.get('part') or '?')
    if found.get('error'): return ['%s: not looked at (%s)' % (name, found['error'])]
    at, equal, between = departing(found)
    feats = found.get('features') or []
    verdict = found.get('verdict') or 'not compared'
    head = '%s: %s%s' % (name, verdict, ' (%s)' % ', '.join(found['differences']) if found.get('differences') else '')
    not_compared = '; not compared: %s' % ', '.join(f['name'] for f in between) if between else ''
    if at: where = 'departs at %s (%s%s): %s' % (at['name'], at['kind'], '' if at['status'] == 'built' else ', ' + at['status'], ', '.join(at.get('differences') or []))
    elif verdict == 'differs': where = 'every feature that can be compared is equal%s' % (' up to ' + equal['name'] if equal else ': none can')
    else: where = 'no feature departs'
    if brief: return ['%s | %s%s' % (head, where, not_compared)]
    lines = [head, '  ' + where]
    if at:
        if inputs_line(at.get('inputs')): lines.append('    asked: ' + inputs_line(at['inputs']))
        lines += ['    loss: %s' % l['message'][:300] for l in found.get('loss', []) if l.get('subject') == at['name']]
        lines += [measure_line('rebuilt', at.get('built')), measure_line('file', at.get('stored'))]
        if at.get('unmeasured'): lines.append('    SolidCraft cannot measure a rebuilt body: ' + at['unmeasured'][:200])
        lines += ['    SolidCraft on the file\'s body: ' + n[:300] for n in at.get('stored_notes') or []]
        if equal:
            lines.append('    the feature itself (against %s, equal): rebuilt volume %s, area %s; file volume %s, area %s' % (
                equal['name'], *(number(delta(at.get(side), equal.get(side), key), sign=True) for side in ('built', 'stored') for key in ('volume', 'area'))))
    same = [f['name'] for f in feats if f.get('compared') in ('exact', 'within tolerance') and (not at or feats.index(f) < feats.index(at))]
    if same: lines.append('  equal before it: ' + ', '.join(same) if at else '  equal: ' + ', '.join(same))
    skipped = [f for f in feats if f.get('skipped')]
    lines += ['  not compared: %s (%s%s): %s' % (f['name'], f['kind'], '' if f['status'] == 'built' else ', ' + f['status'], f['skipped']) for f in skipped]
    later = [f for f in feats if at and feats.index(f) > feats.index(at) and f.get('compared')]
    lines += ['  after it: %s (%s) %s%s' % (f['name'], f['kind'], f['compared'], ': ' + ', '.join(f['differences']) if f.get('differences') else '') for f in later]
    return lines


def table(results):
    """Parts and distinct file names by the kind of the departing feature."""
    groups = collections.defaultdict(list)
    for r in results: groups[kind_of(r)].append(os.path.basename(r.get('file') or r.get('part') or '?'))
    lines = ['', '| Departs at | Parts | File names |', '|---|---|---|']
    lines += ['| %s | %d | %d |' % (k, len(v), len(set(v))) for k, v in sorted(groups.items(), key=lambda kv: (-len(kv[1]), kv[0]))]
    return lines


def main(argv):
    args, opt = list(argv), {'jobs': 4, 'timeout': TIMEOUT, 'cache': None, 'out': None, 'json': None}
    for flag, kind in (('--jobs', int), ('--timeout', float), ('--cache', str), ('--out', str), ('--json', str)):
        if flag in args:
            k = args.index(flag); opt[flag[2:]] = kind(args[k + 1]); del args[k:k + 2]
    flags = {f: f in args for f in ('--all', '--no-cache', '--brief')}
    args = [a for a in args if a not in flags]
    if not args or any(a.startswith('-') for a in args): sys.exit(__doc__)
    paths = sorted(set(check.parts(args)))
    if not paths: sys.exit('no .ipt found in ' + ', '.join(args))
    cache = None if flags['--no-cache'] else os.path.abspath(opt['cache']) if opt['cache'] else check.cache_folder(opt['timeout'])
    out = os.path.abspath(opt['out']) if opt['out'] else tempfile.mkdtemp(prefix='depart-')
    os.makedirs(out, exist_ok=True)
    mode = '--depart-all' if flags['--all'] else '--depart'

    def one(item):
        found = look(item[0], os.path.abspath(item[1]), out, mode, opt['timeout'], cache, keep=bool(opt['out']))
        print('\n'.join(describe(found, flags['--brief'])), flush=True)
        return found

    try:
        with ThreadPoolExecutor(max(1, opt['jobs'])) as pool:      # the work is in child processes
            results = list(pool.map(one, enumerate(paths)))
    finally:
        if not opt['out']: shutil.rmtree(out, ignore_errors=True)
    if len(results) > 1: print('\n'.join(table(results)))
    if opt['json']: json.dump(results, open(opt['json'], 'w', encoding='utf-8'), indent=1)


if __name__ == '__main__':
    main(sys.argv[1:])
