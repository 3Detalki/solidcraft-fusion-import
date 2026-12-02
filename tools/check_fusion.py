#!/usr/bin/env python3
"""Check the solids the importer reads from each Fusion design against SolidCraft's reading of them.

usage: python3 tools/check_fusion.py [DIR_OR_FILE ...] [--sample N | --percent P [--seed S]] [--jobs J]
                                     [--timeout SECONDS] [--out DIR] [--no-cache] [--keep]
       (default: corpus/fusion/files; --sample takes the same N files every time; --percent P the
        same P percent, each file judged by its path as tools/check.py does; --timeout limits each
        design, default 300 s; --out DIR writes the reports there, default out/fusion; --keep leaves
        the STEP files of every design in DIR/designs)

For every .f3d and .f3z the `autodesk2sc` program reads the designs in it (one in a .f3d, several in
a .f3z), writes the closed bodies of each solid blob that holds a design's bodies as STEP and has
solidcraft-cli measure each (`autodesk2sc FILE --check`; docs/fusion/MAPPING.md "Checking a
design"). The unit counted is the design. The verdict for each:

  SOLIDS        every solid body of the design is carried over, and SolidCraft reads each STEP as
                it was written: closed, the same number of bodies, no face left out or turned over
  INCOMPLETE    what is carried over is read as written, but solid bodies are left out (the
                reader's reasons are listed). A body that is no solid body (a surface, a wire) is
                left out and counted, and does not make a design incomplete
  NO REFERENCE  SolidCraft does not read a blob's solids as written, or a blob cannot be read
  NO SOLID      the design holds no solid body (no blob, or only sketches and surfaces)
  TIMEOUT       the design took longer than --timeout (each design of a file is checked on its
                own)
  ERROR         the file, or the design in it, is no archive the importer can read

Nothing is imported yet and no history is compared: SOLIDS says the exact solids are there to
import, not that the design opens. Fusion's numbers are its own, never added to Inventor's.

The report is DIR/check-fusion.md (summary, what blocks the most designs, every design that is
not SOLIDS) and DIR/check-fusion.json (every design); the report of the run before is kept as
check-fusion.prev.json and the summary says what changed against it. While it runs, every
finished file is a line in DIR/check-fusion.log. SolidCraft's answers are kept in out/cache/
as for Inventor (--no-cache asks everything again). A .f3z is unpacked once into
out/fusion-extracted/ (`autodesk2sc FILE.f3z --designs`) and its designs are read from there by
every later run; the files of the corpus stay as they were fetched."""
import collections, datetime, hashlib, json, os, shutil, sys, time
from concurrent.futures import ThreadPoolExecutor

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, ROOT)
sys.path.insert(0, os.path.join(ROOT, 'tools'))
import autodesk2sc
import check

FILES = os.path.join(ROOT, 'corpus', 'fusion', 'files')
VERDICTS = ['SOLIDS', 'INCOMPLETE', 'NO REFERENCE', 'NO SOLID', 'TIMEOUT', 'ERROR']
EXTENSIONS = ('.f3d', '.f3z')
TIMEOUT = 300
UNPACK = 900                              # seconds a .f3z may take to be unpacked
# The designs of each .f3z, unpacked once and kept between runs (the corpus files stay as fetched).
EXTRACTED = os.path.join(ROOT, 'out', 'fusion-extracted')


def files(tops):
    """Every Fusion file under `tops`, sorted; the resource forks macOS leaves in archives
    (`._NAME`, `__MACOSX/`) are no designs."""
    out = []
    for top in tops:
        if os.path.isfile(top):
            out.append(os.path.abspath(top))
            continue
        for d, dirs, names in os.walk(top):
            dirs[:] = sorted(x for x in dirs if x != '__MACOSX')
            out += [os.path.join(d, n) for n in sorted(names) if n.lower().endswith(EXTENSIONS) and not n.startswith('._')]
    return sorted(set(out))


def label(path, tops):
    for top in tops:
        if os.path.isdir(top) and os.path.abspath(path).startswith(os.path.abspath(top) + os.sep):
            return os.path.relpath(path, top)
    return os.path.basename(path)


def unpacked(path, timeout):
    """The designs of the .f3z `path` as files of their own: [(name in the file, path)], unpacked
    once by `autodesk2sc --designs` into EXTRACTED and found there by later runs (the folder is
    named by the file's path, size and time). Raises with the importer's words when it cannot."""
    st = os.stat(path)
    mark = hashlib.sha1(('%s|%d|%d' % (os.path.relpath(path, ROOT), st.st_size, st.st_mtime_ns)).encode()).hexdigest()[:20]
    folder = os.path.join(EXTRACTED, mark)
    names = os.path.join(folder, 'designs.json')
    if not os.path.exists(names):
        part = '%s.%d.part' % (folder, os.getpid())
        shutil.rmtree(part, ignore_errors=True)
        run = check.run_limited([autodesk2sc.tool(), path, '--designs', '-o', part], timeout)
        if run is None or run[0] != 0 or not os.path.exists(os.path.join(part, 'designs.json')):
            shutil.rmtree(part, ignore_errors=True)
            words = ('no result after %g s' % timeout if run is None else (run[2] or run[1] or 'not unpacked')).strip().splitlines()
            raise RuntimeError(words[-1][:300])
        os.makedirs(EXTRACTED, exist_ok=True)
        try: os.rename(part, folder)
        except OSError: shutil.rmtree(part, ignore_errors=True)      # another job unpacked it meanwhile
    return [(name, os.path.join(folder, '%d.f3d' % n)) for n, name in enumerate(json.load(open(names, encoding='utf-8')), 1)]


def check_file(n, path, tops, out, timeout, cache, keep):
    """The rows of one file: one for each design in it, each checked on its own with its own
    time limit (a .f3z is unpacked first, unpacked()), or one row for the file when it could
    not be read."""
    folder = os.path.join(out, 'designs', '%05d' % n)
    shutil.rmtree(folder, ignore_errors=True)
    name, size = label(path, tops), os.path.getsize(path)
    row = lambda result, design='', **more: dict({'file': name, 'design': design, 'result': result, 'reasons': [], 'solids': 0, 'others': 0, 'bytes': size}, **more)
    if path.lower().endswith('.f3z'):
        try: designs = unpacked(path, max(timeout, UNPACK))
        except (RuntimeError, OSError, ValueError) as x:
            return [row('ERROR', reasons=[str(x)], seconds=0)]
    else:
        designs = [('', path)]
    rows = []
    for number, (design, file) in enumerate(designs, 1):
        start, sub = time.time(), os.path.join(folder, str(number))
        os.makedirs(sub)
        run = check.run_limited([autodesk2sc.tool(), file, '--check', '-o', sub] + (['--cache', cache] if cache else []), timeout)
        seconds = round(time.time() - start, 1)
        if run is None:
            rows.append(row('TIMEOUT', design, reasons=['no result after %g s' % timeout], seconds=seconds, bytes=os.path.getsize(file)))
            continue
        try:
            d = json.load(open(os.path.join(sub, 'fusion.report.json'), encoding='utf-8'))['designs'][0]
            rows.append(row(d['result'], design, reasons=d['reasons'], solids=d['solids'], others=d['others'], seconds=seconds,
                            bytes=os.path.getsize(file), blobs=len(d['blobs']), blobs_in_file=d['blobs_in_file'],
                            tolerance_mm=max([b.get('tolerance_mm', 0) for b in d['blobs']] or [0])))
        except (OSError, ValueError, KeyError, IndexError):
            words = (run[2] or run[1] or 'no report').strip().splitlines()
            rows.append(row('ERROR', design, reasons=[(words[-1] if words else 'no report')[:300]], seconds=seconds, bytes=os.path.getsize(file)))
    if not keep:
        shutil.rmtree(folder, ignore_errors=True)
    return rows


def key(row):
    return row['file'] + ('!' + row['design'] if row['design'] else '')


def changes(rows, before):
    """What moved against the report of the run before ([rows]): (became SOLIDS, no longer
    SOLIDS, other moves as a Counter of (from, to)), over the designs both hold."""
    old = {key(r): r['result'] for r in before}
    gained = [key(r) for r in rows if r['result'] == 'SOLIDS' and old.get(key(r), 'SOLIDS') != 'SOLIDS']
    lost = [key(r) for r in rows if r['result'] != 'SOLIDS' and old.get(key(r)) == 'SOLIDS']
    moves = collections.Counter((old[key(r)], r['result']) for r in rows if key(r) in old and old[key(r)] != r['result'])
    return gained, lost, moves


def blockers(rows):
    """Why designs are not SOLIDS: for each reason the designs that have it and the smallest
    file among them (the one to study)."""
    by = collections.defaultdict(list)
    for r in rows:
        if r['result'] in ('INCOMPLETE', 'NO REFERENCE', 'ERROR', 'TIMEOUT'):
            for why in r['reasons'] or ['no reason given']:
                by[why].append(r)
    return sorted(((why, len(rs), min(rs, key=lambda r: r['bytes'])) for why, rs in by.items()), key=lambda x: (-x[1], x[0]))


def summary(rows, nfiles):
    counts = collections.Counter(r['result'] for r in rows)
    return 'Fusion designs (.f3d, .f3z): %d designs in %d files: %s' % (
        len(rows), nfiles, ', '.join('%d %s' % (counts[v], v) for v in VERDICTS if counts[v]) or 'none')


def markdown(rows, nfiles, before, note):
    out = ['# Fusion check', '', summary(rows, nfiles), '']
    solids = sum(r['solids'] for r in rows)
    out += ['%d solid bodies carried over and read by SolidCraft as written; %d bodies that are no solid bodies (surfaces, wires) left out.' % (solids, sum(r['others'] for r in rows)), '']
    if before is not None:
        gained, lost, moves = changes(rows, before)
        out += ['Against the run before: %d became SOLIDS, %d no longer SOLIDS%s.' % (
            len(gained), len(lost), ''.join('; %d %s -> %s' % (n, a, b) for (a, b), n in moves.most_common() if 'SOLIDS' not in (a, b))), '']
        for title, found in (('Became SOLIDS', gained), ('No longer SOLIDS', lost)):
            if found:
                out += ['%s:' % title, ''] + ['- %s' % k for k in sorted(found)[:40]] + ['']
    if note:
        out += [note, '']
    out += ['SOLIDS: every solid body of the design carried over and read by SolidCraft as written. INCOMPLETE: solid bodies left out. '
            'NO REFERENCE: SolidCraft does not read a blob as written, or a blob cannot be read. NO SOLID: the design holds no solid body. '
            'Nothing is imported yet; no history is compared.', '']
    found = blockers(rows)
    if found:
        out += ['## What blocks the most designs', '', '| Reason | Designs | Smallest file that shows it |', '|---|---:|---|']
        out += ['| %s | %d | `%s` (%d KB) |' % (why.replace('|', '/'), n, key(r).replace('|', '/'), r['bytes'] // 1024) for why, n, r in found[:40]]
        out += ['']
    out += ['## Designs that are not SOLIDS', '']
    for v in VERDICTS[1:]:
        these = sorted((r for r in rows if r['result'] == v), key=key)
        if these:
            out += ['### %s (%d)' % (v, len(these)), '']
            out += ['- `%s`%s' % (key(r), ': ' + '; '.join(r['reasons']) if r['reasons'] else '') for r in these]
            out += ['']
    return '\n'.join(out)


def main(argv):
    args, opt = list(argv), {'sample': 0, 'jobs': 6, 'timeout': TIMEOUT, 'percent': 0.0, 'seed': '1', 'out': os.path.join(ROOT, 'out', 'fusion')}
    for flag, kind in (('--sample', int), ('--jobs', int), ('--timeout', float), ('--percent', float), ('--seed', str), ('--out', str)):
        if flag in args:
            i = args.index(flag)
            if i + 1 >= len(args): sys.exit(__doc__)
            opt[flag[2:]] = kind(args[i + 1])
            del args[i:i + 2]
    no_cache, keep = '--no-cache' in args, '--keep' in args
    args = [a for a in args if a not in ('--no-cache', '--keep')]
    if any(a.startswith('--') for a in args): sys.exit(__doc__)
    tops = [os.path.abspath(a) for a in args] or [FILES]
    out = os.path.abspath(opt['out'])
    os.makedirs(out, exist_ok=True)
    todo = files(tops)
    part = None                               # what makes the run a sample, for the report
    if opt['percent']:
        todo = [p for p in todo if check.in_percent(os.path.relpath(p, ROOT), opt['percent'], opt['seed'])]
        part = '%g percent of the files' % opt['percent']
    if opt['sample']:
        step = max(1, len(todo) // opt['sample'])
        todo = todo[::step][:opt['sample']]
        part = 'a sample of %d files' % len(todo)
    if not todo: sys.exit('no .f3d or .f3z file under %s' % ', '.join(tops))
    cache = None if no_cache else check.answers_folder()
    base = os.path.join(out, 'check-fusion')
    before = None
    if os.path.exists(base + '.json'):
        shutil.copyfile(base + '.json', base + '.prev.json')
        try: before = json.load(open(base + '.prev.json', encoding='utf-8'))['designs']
        except (OSError, ValueError, KeyError): before = None
    log = open(base + '.log', 'w', encoding='utf-8')
    def say(text):
        print(text, flush=True)
        log.write(text + '\n'); log.flush()
    say('# fusion check: %d files, %d jobs, limit %g s, started %s' % (len(todo), opt['jobs'], opt['timeout'], datetime.datetime.now().isoformat(timespec='seconds')))
    rows = []
    page = out == os.path.join(ROOT, 'out', 'fusion')      # the progress page (out/progress.html) follows the corpus's check only
    shown = [time.time()]
    def one(item):
        try: found = check_file(item[0], item[1], tops, out, opt['timeout'], cache, keep)
        except Exception as x:                # a file that breaks the tool is a row, not the end of the run
            found = [{'file': label(item[1], tops), 'design': '', 'result': 'ERROR', 'reasons': ['%s: %s' % (type(x).__name__, x)], 'solids': 0, 'others': 0, 'seconds': 0, 'bytes': 0}]
        for r in found:
            say('%-13s %s%s' % (r['result'], key(r), '  (%s)' % '; '.join(r['reasons']) if r['reasons'] else ''))
        if page and time.time() - shown[0] > 20:
            shown[0] = time.time()
            check.progress_page(os.path.join(ROOT, 'out'))
        return found
    with ThreadPoolExecutor(opt['jobs']) as pool:      # the work is in child processes, so threads do
        for found in pool.map(one, enumerate(todo, 1)):
            rows += found
    rows.sort(key=key)
    note = 'This run is %s: its numbers are not the corpus\'s.' % part if part else ''
    record = {'files': len(todo), 'sample': part, 'solidcraft': check.solidcraft_build(), 'importer': check.importer_hash(),
              'finished': datetime.datetime.now().isoformat(timespec='seconds'), 'designs': rows}
    with open(base + '.json', 'w', encoding='utf-8') as f:
        json.dump(record, f, indent=1)
    with open(base + '.md', 'w', encoding='utf-8') as f:
        f.write(markdown(rows, len(todo), before, note) + '\n')
    say('')
    say(summary(rows, len(todo)))
    if before is not None:
        gained, lost, _ = changes(rows, before)
        say('against the run before: %d became SOLIDS, %d no longer SOLIDS' % (len(gained), len(lost)))
    say('report: %s.md, %s.json' % (base, base))
    if page: check.progress_page(os.path.join(ROOT, 'out'))
    return rows


if __name__ == '__main__':
    main(sys.argv[1:])
