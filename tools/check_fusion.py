#!/usr/bin/env python3
"""Check the solids the importer reads from each Fusion design against SolidCraft's reading of them.

usage: python3 tools/check_fusion.py [DIR_OR_FILE ...] [--sample N | --percent P [--seed S]] [--jobs J]
                                     [--timeout SECONDS] [--out DIR] [--no-cache] [--keep]
       python3 tools/check_fusion.py --only-timeouts [--jobs J] [--timeout SECONDS]
       (--only-timeouts measures the designs again that the report holds as TIMEOUT, on a machine
        that does nothing else, and writes the report with their new rows)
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
finished design is a line in DIR/check-fusion.log (the archives are unpacked first; `# designs: N`
then says how many the run holds). SolidCraft's answers are kept in out/cache/
as for Inventor (--no-cache asks everything again). A .f3z is unpacked once into
out/fusion-extracted/ (`autodesk2sc FILE.f3z --designs`) and its designs are read from there by
every later run; the files of the corpus stay as they were fetched."""
import collections, datetime, hashlib, json, os, re, shutil, sys, time
from concurrent.futures import ThreadPoolExecutor

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, ROOT)
sys.path.insert(0, os.path.join(ROOT, 'tools'))
import threading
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


def designs_of(path, tops, timeout):
    """The designs of one file as tasks ({file, design, path}: one for a .f3d, one for each
    design of a .f3z, unpacked first, unpacked()), and the row that stands for the file when it
    could not be read."""
    name = label(path, tops)
    if not path.lower().endswith('.f3z'):
        return [{'file': name, 'design': '', 'path': path}], []
    try:
        return [{'file': name, 'design': design, 'path': file} for design, file in unpacked(path, max(timeout, UNPACK))], []
    except (RuntimeError, OSError, ValueError) as x:
        why = str(x).replace(path + ': ', '')              # the file is named by the row
        return [], [{'file': name, 'design': '', 'result': 'ERROR', 'reasons': [why], 'solids': 0, 'others': 0, 'seconds': 0, 'bytes': os.path.getsize(path)}]


def check_design(n, task, out, timeout, cache, keep):
    """The row of one design, checked on its own with its own time limit."""
    folder, file = os.path.join(out, 'designs', '%05d' % n), task['path']
    shutil.rmtree(folder, ignore_errors=True)
    os.makedirs(folder)
    row = lambda result, **more: dict({'file': task['file'], 'design': task['design'], 'result': result, 'reasons': [], 'solids': 0, 'others': 0,
                                       'bytes': os.path.getsize(file)}, **more)
    start = time.time()
    try:
        run = check.run_limited([autodesk2sc.tool(), file, '--check', '-o', folder] + (['--cache', cache] if cache else []), timeout)
        seconds = round(time.time() - start, 1)
        if run is None:
            return row('TIMEOUT', reasons=['no result after %g s' % timeout], seconds=seconds)
        try:
            d = json.load(open(os.path.join(folder, 'fusion.report.json'), encoding='utf-8'))['designs'][0]
            return row(d['result'], reasons=d['reasons'], solids=d['solids'], others=d['others'], seconds=seconds,
                       blobs=len(d['blobs']), blobs_in_file=d['blobs_in_file'], tolerance_mm=max([b.get('tolerance_mm', 0) for b in d['blobs']] or [0]),
                       losses=d.get('losses', []))            # of the choice of the design's bodies (docs/fusion/MAPPING.md "A design's structure")
        except (OSError, ValueError, KeyError, IndexError):
            words = (run[2] or run[1] or 'no report').strip().splitlines()
            return row('ERROR', reasons=[(words[-1] if words else 'no report')[:300]], seconds=seconds)
    finally:
        if not keep:
            shutil.rmtree(folder, ignore_errors=True)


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


def kind(why):
    """A reason without what belongs to one design only, so that the same refusal counts once:
    SolidCraft's words for a STEP it does not import name the file, the solid and the faces."""
    if why.startswith('SolidCraft cannot measure the stored solid'):
        m = re.search(r'not imported: (.*?)(?: on \d+ of \d+ faces|: |;|\(|$)', why)
        return 'SolidCraft cannot measure the stored solid' + (': ' + m.group(1).strip() if m and m.group(1).strip() else '')
    return why


def blockers(rows):
    """Why designs are not SOLIDS: for each reason (kind()) the designs that have it and the
    smallest file among them (the one to study)."""
    by = collections.defaultdict(list)
    for r in rows:
        if r['result'] in ('INCOMPLETE', 'NO REFERENCE', 'ERROR', 'TIMEOUT'):
            for why in sorted({kind(w) for w in r['reasons']}) or ['no reason given']:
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
    lost = collections.Counter(); where = collections.Counter()
    for r in rows:
        for l in r.get('losses') or []:
            lost[l['code']] += l['count']; where[l['code']] += 1
    if lost:
        out += ['## What the choice of the bodies lost', '', '| Loss | Designs | Cases |', '|---|---:|---:|']
        out += ['| %s | %d | %d |' % (code, where[code], n) for code, n in lost.most_common()] + ['']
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
    no_cache, keep, again = '--no-cache' in args, '--keep' in args, '--only-timeouts' in args
    args = [a for a in args if a not in ('--no-cache', '--keep', '--only-timeouts')]
    if any(a.startswith('--') for a in args): sys.exit(__doc__)
    tops = [os.path.abspath(a) for a in args] or [FILES]
    out = os.path.abspath(opt['out'])
    os.makedirs(out, exist_ok=True)
    base = os.path.join(out, 'check-fusion')
    todo = files(tops)
    part = None                               # what makes the run a sample, for the report
    kept = None                               # --only-timeouts: the report whose TIMEOUT rows are measured again
    if again:
        try: kept = json.load(open(base + '.json', encoding='utf-8'))
        except (OSError, ValueError): sys.exit('--only-timeouts needs the report of a run: %s.json' % base)
        late = {key(r) for r in kept['designs'] if r['result'] == 'TIMEOUT'}
        names = {r['file'] for r in kept['designs'] if r['result'] == 'TIMEOUT'}
        todo = [p for p in todo if label(p, tops) in names]
    elif opt['percent']:
        todo = [p for p in todo if check.in_percent(os.path.relpath(p, ROOT), opt['percent'], opt['seed'])]
        part = '%g percent of the files' % opt['percent']
    if opt['sample'] and not again:
        step = max(1, len(todo) // opt['sample'])
        todo = todo[::step][:opt['sample']]
        part = 'a sample of %d files' % len(todo)
    if not todo: sys.exit('no design timed out in %s.json' % base if again else 'no .f3d or .f3z file under %s' % ', '.join(tops))
    cache = None if no_cache else check.answers_folder()
    before = None
    if os.path.exists(base + ('.prev.json' if again else '.json')):
        if not again: shutil.copyfile(base + '.json', base + '.prev.json')
        try: before = json.load(open(base + '.prev.json', encoding='utf-8'))['designs']
        except (OSError, ValueError, KeyError): before = None
    page = out == os.path.join(ROOT, 'out', 'fusion')      # the progress page (out/progress.html) follows the corpus's check only
    lock, shown = threading.Lock(), [time.time()]
    log = open(base + '.log', 'w', encoding='utf-8')
    def say(text, show=True):
        with lock:
            if show: print(text, flush=True)
            log.write(text + '\n'); log.flush()
            if page and time.time() - shown[0] > 20:
                shown[0] = time.time()
                check.progress_page(os.path.join(ROOT, 'out'))
    line = lambda r: '%-13s %s%s' % (r['result'], key(r), '  (%s)' % '; '.join(r['reasons']) if r['reasons'] else '')
    nfiles = kept['files'] if again else len(todo)
    began = time.time()
    say('# fusion check: %d files, %d jobs, limit %g s, started %s' % (nfiles, opt['jobs'], opt['timeout'], datetime.datetime.now().isoformat(timespec='seconds')))
    rows, tasks = [], []
    with ThreadPoolExecutor(opt['jobs']) as pool:      # the work is in child processes, so threads do
        # every archive unpacked first (kept between runs), so that the run knows its designs
        # and each is a task of its own: the designs of one large archive use every job
        for found, unread in pool.map(lambda p: designs_of(p, tops, opt['timeout']), todo):
            tasks += found; rows += unread
        if again:
            tasks = [t for t in tasks if key(t) in late]
            rows = [r for r in kept['designs'] if key(r) not in {key(t) for t in tasks}]
            for r in rows: say(line(r), show=False)      # the log holds the whole run again
        else:
            for r in rows: say(line(r))
        say('# designs: %d' % (len(tasks) + len(rows)))
        def one(item):
            try: r = check_design(item[0], item[1], out, opt['timeout'], cache, keep)
            except Exception as x:            # a design that breaks the tool is a row, not the end of the run
                r = {'file': item[1]['file'], 'design': item[1]['design'], 'result': 'ERROR', 'reasons': ['%s: %s' % (type(x).__name__, x)], 'solids': 0, 'others': 0, 'seconds': 0, 'bytes': 0}
            say(line(r))
            return r
        rows += pool.map(one, enumerate(tasks, 1))
    rows.sort(key=key)
    note = 'This run is %s: its numbers are not the corpus\'s.' % part if part else ''
    record = {'files': nfiles, 'sample': part, 'solidcraft': check.solidcraft_build(), 'importer': check.importer_hash(),
              'finished': datetime.datetime.now().isoformat(timespec='seconds'), 'designs': rows}
    # how long the whole run took: a pass over its timeouts keeps the run's own time
    took = {'started': datetime.datetime.fromtimestamp(began).isoformat(timespec='seconds'), 'seconds': round(time.time() - began)}
    record.update({k: kept[k] for k in took if k in kept} if again else took)
    with open(base + '.json', 'w', encoding='utf-8') as f:
        json.dump(record, f, indent=1)
    with open(base + '.md', 'w', encoding='utf-8') as f:
        f.write(markdown(rows, nfiles, before, note) + '\n')
    say('')
    say(summary(rows, nfiles))
    if before is not None:
        gained, lost, _ = changes(rows, before)
        say('against the run before: %d became SOLIDS, %d no longer SOLIDS' % (len(gained), len(lost)))
    say('report: %s.md, %s.json' % (base, base))
    if page: check.progress_page(os.path.join(ROOT, 'out'))
    return rows


if __name__ == '__main__':
    main(sys.argv[1:])
