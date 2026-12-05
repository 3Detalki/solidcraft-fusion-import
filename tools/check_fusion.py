#!/usr/bin/env python3
"""Check the solids the importer reads from each Fusion design against SolidCraft's reading of them.

usage: python3 tools/check_fusion.py [DIR_OR_FILE ...] [--sample N | --percent P [--seed S]] [--jobs J]
                                     [--timeout SECONDS] [--out DIR] [--no-cache] [--keep] [--no-design]
                                     [--plugin [--plugin-zip FILE]]
       python3 tools/check_fusion.py --only-timeouts [--jobs J] [--timeout SECONDS] [--plugin]
       (--only-timeouts measures the designs again that the report holds as TIMEOUT, on a machine
        that does nothing else, and writes the report with their new rows; with --plugin also the
        files whose plugin stage was TIMEOUT)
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
  TIMEOUT       no result: the design took longer than --timeout (each design of a file is
                checked on its own), or a process was ended by a signal (the kernel's at the
                run's memory cap; counted apart in the summary). Never kept; --only-timeouts
                asks it again
  ERROR         the file, or the design in it, is no archive the importer can read

SOLIDS says the exact solids are there to import, not that the design opens. That is the second
stage, for every file (a .f3d, or a .f3z with its member designs; --no-design leaves it out):
`autodesk2sc FILE -o DIR --check-only` writes the design, each component with its bodies and each
occurrence where the file places it, after SolidCraft measured each body's STEP alone and the
importer left out what it does not read as written. The design is opened once, headless, and
every placed body is compared with its solid measured alone, moved by its chain of occurrences:
volume, area, centre of mass at R·c + t, the number of bodies, and the box as "bbox only"
(tools/check_assembly.py's rules and code: docs/fusion/MAPPING.md "Checking the opened design").

  DESIGN EXACT       every body and occurrence of the file is in the design, every body where
                     it is expected
  DESIGN INCOMPLETE  what is placed is right; bodies or occurrences are left out (by reason)
  DESIGN DIFFERS     a body is missing, extra, elsewhere or of another volume or area, or
                     SolidCraft did not open the design
  NO REFERENCE       nothing is placed though the file holds bodies or occurrences, or no body
                     could be compared
  NO SOLID           the file holds no solid body and nothing was left out
  TIMEOUT, ERROR     as above, for the file

The two stages are counted apart; the row of a file's root design carries the second as `opened`.
Fusion's numbers are its own, never added to Inventor's.

The history is counted apart again and changes no verdict (`opened.history`, and
`opened.plugin.history` with --plugin): whether each component with solid bodies comes in as its
feature history, which the importer gives only when SolidCraft built it and it equals the solids
stored for the component (body count, volume, area, bounding box, centre of mass:
docs/fusion/MAPPING.md "History"), or as its exact solids, with the importer's first reason. A
file is checked history when every such component is, and is counted apart when some are. "What
blocks the most designs (history)" counts the files each reason holds back, a timeline's unread
feature kinds each on its own.

--plugin adds a third stage, counted apart again (`opened.plugin` of the row): the plugin
(out/autodesk-import.zip, or --plugin-zip FILE) is installed headless in a plugins folder of
the run's own (DIR/plugins), each file is imported through it (`file.import`), and every body of
the design SolidCraft then holds is measured where it stands and compared with the bodies the
command line places, by what it is and where it stands (docs/fusion/MAPPING.md "Checking the
plugin"):

  PLUGIN EXACT       every body the command line places, nothing else, nothing left out
  PLUGIN INCOMPLETE  what is in the design is right; bodies are left out and named
  PLUGIN UNCHECKED   as PLUGIN INCOMPLETE or EXACT, but SolidCraft confirmed no body inside the
                     plugin; the report's first item says so
  PLUGIN DIFFERS     a body that is not the command line's, a body missing that the report does
                     not name, or another number of bodies than the report says
  REFUSED            the import ended with a message and no design
  NO REFERENCE, NO SOLID, TIMEOUT, ERROR   as above

The report lists the plugin's verdicts beside the command line's, what the import costs, and
each file where the plugin gives less than the command line with the reason.

The report is DIR/check-fusion.md (summary, what blocks the most designs, every design that is
not SOLIDS) and DIR/check-fusion.json (every design); the report of the run before is kept as
check-fusion.prev.json and the summary says what changed against it. While it runs, every
finished design is a line in DIR/check-fusion.log (the archives are unpacked first; `# designs: N`
then says how many the run holds). SolidCraft's answers are kept in out/cache/
as for Inventor (--no-cache asks everything again). A .f3z is unpacked once into
out/fusion-extracted/ (`autodesk2sc FILE.f3z --designs`) and its designs are read from there by
every later run; the files of the corpus stay as they were fetched."""
import collections, datetime, hashlib, json, math, os, re, shutil, sys, time
from concurrent.futures import ThreadPoolExecutor

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, ROOT)
sys.path.insert(0, os.path.join(ROOT, 'tools'))
import threading
import autodesk2sc
import check
import check_assembly

FILES = os.path.join(ROOT, 'corpus', 'fusion', 'files')
VERDICTS = ['SOLIDS', 'INCOMPLETE', 'NO REFERENCE', 'NO SOLID', 'TIMEOUT', 'ERROR']
OPENED = ['DESIGN EXACT', 'DESIGN INCOMPLETE', 'DESIGN DIFFERS', 'NO REFERENCE', 'NO SOLID', 'TIMEOUT', 'ERROR']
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
        cmd = [autodesk2sc.tool(), path, '--designs', '-o', part]
        run = check.run_limited(cmd, timeout)
        if check.ended(cmd, run):
            shutil.rmtree(part, ignore_errors=True)
            raise check_assembly.Ended(check.ended(cmd, run))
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
    except check_assembly.Ended as x:      # no result: as a timeout, the file's row
        return [], [{'file': name, 'design': '', 'result': 'TIMEOUT', 'reasons': [str(x)], 'solids': 0, 'others': 0, 'seconds': 0, 'bytes': os.path.getsize(path)}]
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
        cmd = [autodesk2sc.tool(), file, '--check', '-o', folder] + (['--cache', cache] if cache else [])
        run = check.run_limited(cmd, timeout)
        seconds = round(time.time() - start, 1)
        if check.ended(cmd, run):      # a process ended by a signal: no result, as a timeout
            return row('TIMEOUT', reasons=[check.ended(cmd, run)], seconds=seconds)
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


# --- the second stage: the file written as a design, opened and compared body by body ---

def open_design(n, path, out, checker):
    """What the file `path` gives as a design (the `opened` of its root design's row): `result`
    (OPENED), `differences`, `left_out` (what is missing, by loss code), `refused` and
    `not_confirmed` (the bodies left out by the reader's and by SolidCraft's reasons), `totals`,
    `bodies`, `seconds`, `root` (the root design's name in the file)."""
    clock = check_assembly.Clock(checker.timeout)
    folder = os.path.join(out, 'opened', '%05d' % n)
    shutil.rmtree(folder, ignore_errors=True); os.makedirs(folder)
    row = {'result': 'ERROR', 'differences': [], 'left_out': {}, 'bodies': {}, 'seconds': 0, 'root': ''}
    try:
        try: _open_design(row, path, folder, checker, clock)
        except check_assembly.OutOfTime as e: row.update(result='TIMEOUT', differences=[check_assembly.timed_out(checker.timeout, e)])
        except Exception as x: row.update(result='ERROR', differences=['%s: %s' % (type(x).__name__, x)])
    finally:
        row['seconds'] = round(clock.used(), 1)
        if not checker.keep: shutil.rmtree(folder, ignore_errors=True)
    return row


def left_lines(left_out, refused=None, not_confirmed=None):
    """What is left out, a line for each loss code and each reason of the bodies."""
    unconfirmed = collections.Counter()
    for why, n in (not_confirmed or {}).items(): unconfirmed['; '.join(confirm_kinds(why))] += n
    return (['%d left out: %s' % (v, k) for k, v in sorted(left_out.items())] +
            ['%d bodies not read: %s' % (v, k) for k, v in sorted((refused or {}).items())] +
            ['%d bodies not confirmed: %s' % (v, k) for k, v in sorted(unconfirmed.items())])


def nothing_placed(left_out):
    """The verdict of a design without a placed body: NO SOLID when nothing of it is known to be
    missing either, else NO REFERENCE."""
    return 'NO REFERENCE' if left_out else 'NO SOLID'


def judged(diffs, known, left_out, no_ref, unmeasurable):
    """(verdict, why) of a design with placed bodies: `diffs` what differs, `known` the bodies
    with an expectation, `left_out` what is missing by loss code, `no_ref` the placements whose
    solid is not measured alone and `unmeasurable` the placed bodies SolidCraft gives no volume
    for, by reason."""
    if diffs: return 'DESIGN DIFFERS', diffs[:20] + (['and %d more' % (len(diffs) - 20)] if len(diffs) > 20 else [])
    if not known: return 'NO REFERENCE', ['no body measured alone: ' + '; '.join('%s (%d placements)' % kv for kv in no_ref.items())]
    if left_out or no_ref or unmeasurable:
        return 'DESIGN INCOMPLETE', (left_lines(left_out) +
                                     ['%d placements not compared: no measure of the body alone (%s)' % (v, k) for k, v in no_ref.items()] +
                                     ['%d placed bodies not compared: SolidCraft could not measure them where they stand (%s)' % (v, k) for k, v in unmeasurable.items()])
    return 'DESIGN EXACT', []


def over_open_limit(diffs, megabytes):
    """(verdict, why) of a design the importer names as over SolidCraft's open limit
    (`design-over-open-limit`): SolidCraft refuses the file for its size before it reads it, so
    the design is not opened and no body is compared. That shows nothing wrong in it, and nothing
    right: NO REFERENCE, unless the document's own placements (`diffs`) differ."""
    if diffs: return judged(diffs, [], {}, {}, {})
    return 'NO REFERENCE', ['no body compared: the design is %d MB, more than SolidCraft opens unless its limit is raised (%s); it is whole, and was not opened'
                            % (megabytes, check_assembly.OVER_OPEN_LIMIT)]


def _open_design(row, path, folder, checker, clock):
    ca = check_assembly
    cmd = [autodesk2sc.tool(), path, '-o', folder, '--check-only'] + (['--cache', checker.answers] if checker.answers else [])
    ran, seconds = checker.run(cmd, clock, kind='prove')
    if ran is None:
        # the importer's call is not marked: each body's measure is kept, so the next run gets further.
        # One body that ran most of the limit alone is (as tools/check.py marks a part's input)
        if checker.answers: check.mark_stuck(folder, checker.answers, checker.timeout)
        raise ca.OutOfTime('the design was not written: its bodies were not all measured alone')
    if ran[0] == 4: raise ca.OutOfTime('the design was not written: ' + autodesk2sc._last_line(ran[2])[:200])
    reports = [f for f in os.listdir(folder) if f.endswith('.report.json')]
    try: rep = ca.load(os.path.join(folder, reports[0]))
    except (OSError, ValueError, IndexError):
        row['differences'] = [autodesk2sc._last_line(ran[2], ran[1]).replace(path + ': ', '')[:300] or 'no report']; return
    totals = rep['totals']
    if rep.get('history'): row['history'] = history_of(rep['history'])
    row.update(root=rep.get('root') or '', write_s=round(seconds, 1), document_bytes=rep['document']['bytes'],
               totals={k: totals.get(k) for k in ('designs', 'components', 'occurrences', 'placed', 'bodies', 'bodies_placed', 'not_solids', 'step_bytes')},
               left_out=dict(totals.get('left_out') or {}), refused=dict(totals.get('bodies_refused') or {}),
               not_confirmed=dict(totals.get('bodies_not_confirmed') or {}),
               loss_codes={l['code']: l['count'] for l in rep.get('loss', [])})
    left_out = row['left_out']
    if not rep['instances']:
        row.update(result=nothing_placed(left_out), differences=['nothing placed'] * bool(left_out) + left_lines(left_out, row['refused'], row['not_confirmed'])); return
    document = os.path.join(folder, rep['document']['file'])
    doc = ca.load(document)
    # each body's measure alone is the importer's (it left out what SolidCraft does not read as written)
    memo = {}
    for q in rep['parts']:
        memo['part-' + hashlib.sha256(ca.read(os.path.join(folder, q['step']))).hexdigest()] = q.get('alone') or {'error': 'the importer gave no measure of the body alone'}
    placed, by_ids, parts, defs, known, no_ref, _ = ca.expect(rep, folder, doc, checker, clock, memo)
    row['_known'] = known                                # what the plugin's design is compared with (--plugin)
    diffs = []
    # placement only, for every placement: the document's transforms composed against the report
    for ins in rep['instances']:
        left = placed.get(ins['path'])
        if not left: diffs.append('%s: not in the document' % ins['path']); continue
        far = lambda got: (max(abs(a - b) for ra, rb in zip(got[0], ins['rotation']) for a, b in zip(ra, rb)), math.dist(got[1], ins['translation_mm']))
        dr, dt = far(min(left, key=lambda g: sum(far(g))))      # of several of one path, the nearest (a component's bodies share theirs)
        if dr > 1e-6 or dt > ca.COM_MM: diffs.append('%s: the document places it %.4g mm, %.2g off the expected placement' % (ins['path'], dt, dr))
    if ca.OVER_OPEN_LIMIT in row['loss_codes']:
        result, why = over_open_limit(diffs, rep['document']['bytes'] >> 20)
        row['bodies'] = {'expected': totals.get('bodies_placed') or 0, 'measured': 0, 'placement_only': len(known), 'not_compared': (totals.get('bodies_placed') or 0) - len(known)}
        row.update(result=result, differences=why + (left_lines(left_out, row['refused'], row['not_confirmed']) if result != 'DESIGN DIFFERS' else []))
        return
    chosen = ca.choose(known, checker.timeout, rep['document']['bytes'])
    got = checker.design(ca.measuring(chosen, []), document, clock, folder)
    if 'error' in got and 'unknown body name' in got['error']:
        got = checker.design(ca.measuring([], []), document, clock, folder)
    if 'error' in got:
        row.update(result='DESIGN DIFFERS', differences=['SolidCraft did not open or measure the design: ' + got['error']]); return
    world = got['replies'][0]['bodies']
    # the names as SolidCraft gave them (check_assembly._check): one with a path is that placement's,
    # the plain one the placement of its definition that no other name has
    paths = {(e['definition'], e['path']) for e in known}
    named = {}
    for b in world:
        d, n = b.get('definition'), b['name']
        if not d: continue
        k = (d, ca.placement_named(n, d, by_ids))
        if k in paths: named.setdefault(k, []).append(n)
    plain = collections.Counter(b['name'] for b in world if b['name'] == b.get('definition'))
    for e in known:
        e['actual'] = (named.get((e['definition'], e['path'])) or [None]).pop(0)
    for e in known:
        if e['actual'] is None and plain[e['definition']]:
            e['actual'] = e['definition']; plain[e['definition']] -= 1
    if any(e['actual'] != e['world'] for e in chosen) or (chosen and len(got['replies']) < 2):
        chosen = [e for e in chosen if e['actual']]
        for e in chosen: e['world'] = e['actual']
        if chosen:
            got = checker.design(ca.measuring(chosen, []), document, clock, folder)
            if 'error' in got:
                row.update(result='DESIGN DIFFERS', differences=['SolidCraft did not open or measure the design: ' + got['error']]); return
    row['open_s'] = got.get('seconds')
    measured = {b['name']: ca.slim(b) for b in got['replies'][1]['bodies']} if chosen else {}
    count_expected = len(known) + sum(parts[ins['part']].get('listed', rep['parts'][ins['part']].get('solids', 1)) for ins in rep['instances'] if 'error' in parts[ins['part']])
    if len(world) != count_expected: diffs.append('%d bodies in the design, %d expected' % (len(world), count_expected))
    missing = [e for e in known if e['actual'] is None]
    if missing: diffs.append('%d expected bodies not in the design, e.g. %s of %s' % (len(missing), missing[0]['definition'], missing[0]['path']))
    bad, within, unmeasurable, loose = [], [], collections.Counter(), []
    for e in chosen:
        if e['world'] not in measured: bad.append((e, ['not measured'])); continue
        how, d = ca.judge(e, measured[e['world']])
        if how == 'within tolerance': within.append(e)
        elif how == 'not measurable': unmeasurable[d[0][:160]] += 1
        elif how == 'differs': bad.append((e, d))
        if how in ('exact', 'within tolerance') and ca.box_slack_used(e, measured[e['world']]): loose.append(e)
    if bad:
        # a body that does not agree may be another placement of its definition: matched by place among them
        pool = collections.defaultdict(list)
        for e in chosen: pool[e['definition']].append(measured.get(e['world']))
        for e, d in bad:
            fits = [ca.judge(e, g)[0] for g in pool[e['definition']] if g]
            if 'exact' in fits: continue
            if 'within tolerance' in fits: within.append(e); continue
            diffs.append('%s (%s): %s' % (e['path'], e['definition'], '; '.join(d)))
    row['bodies'] = {'expected': count_expected, 'measured': len(chosen), 'placement_only': len(known) - len(chosen),
                     'not_compared': count_expected - len(known) + sum(unmeasurable.values())}
    if within: row['bodies']['within_tolerance'] = len(within)
    if loose: row['bodies']['box_slack'] = len(loose)
    if no_ref: row['no_reference'] = dict(no_ref)
    if unmeasurable: row['not_measurable'] = dict(unmeasurable)
    result, why = judged(diffs, known, left_out, no_ref, unmeasurable)
    row.update(result=result, differences=why + (left_lines({}, row['refused'], row['not_confirmed']) if result != 'DESIGN DIFFERS' else []))
    if result != 'DESIGN DIFFERS' and within:
        row.setdefault('notes', []).append('%d bodies equal to their solid alone only within its tolerance (approximated faces)' % len(within))
    if result != 'DESIGN DIFFERS' and loose:
        row.setdefault('notes', []).append(ca.box_note(len(loose)))
    if result != 'DESIGN DIFFERS' and row['bodies']['placement_only']:
        row.setdefault('notes', []).append('%d of %d bodies measured, %d placement only (slow to measure)' % (len(chosen), len(known), len(known) - len(chosen)))


def confirm_kinds(why):
    """The kinds of the reasons SolidCraft's reading of a body was not taken (`why`: the rule's
    reasons joined by '; ', or SolidCraft's own words for a STEP it does not measure, one kind)."""
    return [kind(why)] if why.startswith('SolidCraft cannot measure') else why.split('; ')


def opened_reasons(o):
    """Why a file's design is not DESIGN EXACT, each kind once: what is left out by loss code,
    the bodies left out by the reader's and SolidCraft's reasons, what was not compared, and
    for a design that differs, failed or ran out of time its first difference."""
    out = set(o.get('left_out') or {})
    # the bodies' own reasons say more than their codes
    if o.get('refused'): out.discard('body-not-read'); out.discard('blob-unread'); out.discard('body-not-in-blob')
    if o.get('not_confirmed'): out.discard('body-not-confirmed')
    out |= {'body not read: ' + part for why in o.get('refused') or {} for part in why.split(', ')}
    out |= {'body not confirmed: ' + part for why in o.get('not_confirmed') or {} for part in confirm_kinds(why)}
    out |= {'(not compared) ' + why for why in list(o.get('no_reference') or {}) + list(o.get('not_measurable') or {})}
    if check_assembly.OVER_OPEN_LIMIT in (o.get('loss_codes') or {}): out.add(check_assembly.OVER_OPEN_LIMIT)
    if o['result'] in ('DESIGN DIFFERS', 'ERROR', 'TIMEOUT', 'NO REFERENCE') and not out:
        first = (o.get('differences') or ['no reason given'])[0]
        out.add(re.sub(r'^.*?\): ', '', re.sub(r'[-+]?\d[\d.e+-]*', 'N', first))[:120] if o['result'] == 'DESIGN DIFFERS' else first[:160])
    return sorted(out)


def opened_blockers(rows):
    """Why files do not open as DESIGN EXACT: for each reason (opened_reasons) the files that
    have it and the smallest among them."""
    by = collections.defaultdict(list)
    for r in rows:
        o = r.get('opened')
        if o and o['result'] not in ('DESIGN EXACT', 'NO SOLID'):
            for why in opened_reasons(o) or ['no reason given']: by[why].append(r)
    size = lambda r: r['opened'].get('file_bytes') or r['bytes']
    return sorted(((why, len(rs), min(rs, key=size)) for why, rs in by.items()), key=lambda x: (-x[1], x[0]))


def opened_summary(rows):
    these = [r['opened'] for r in rows if r.get('opened')]
    return 'Fusion files opened as designs: %d files: %s' % (len(these), check_assembly.counts(these, OPENED) or 'none')


# What the importer reports as removed by the timeline (fusion_core::import, `REMOVED`).
REMOVED = ('occurrence-removed', 'component-removed', 'body-removed', 'occurrence-removed-with-component')


def opened_markdown(rows):
    """The report's part on the second stage; empty when no file was opened."""
    these = [r for r in rows if r.get('opened')]
    if not these: return []
    out = ['## Opened as designs', '', opened_summary(rows), '']
    total = lambda k: sum((r['opened'].get('totals') or {}).get(k) or 0 for r in these)
    bodies = lambda k: sum((r['opened'].get('bodies') or {}).get(k) or 0 for r in these)
    out += ['%d bodies in %d places and %d of %d occurrences placed, in %d components; %d placed bodies measured in the design, %d checked by their placement only, '
            '%d not compared; %d bodies that are no solid bodies left out.'
            % (total('bodies'), total('bodies_placed'), total('placed'), total('occurrences'), total('components'), bodies('measured'), bodies('placement_only'),
               bodies('not_compared'), total('not_solids')), '']
    out += ['DESIGN EXACT: every body and occurrence of the file that the timeline did not remove is in the design, every body where its chain of occurrences has it (volume, area and centre '
            'of mass of its solid measured alone; the box "bbox only"). DESIGN INCOMPLETE: what is placed is right, bodies or occurrences are left out. '
            'DESIGN DIFFERS: a body missing, extra, elsewhere or changed, or the design did not open.', '']
    left, where = collections.Counter(), collections.Counter()
    for r in these:
        o = r['opened']
        for code, n in (o.get('left_out') or {}).items(): left[code] += n; where[code] += 1
    if left:
        out += ['### What is left out', '', '| Loss | Files | Cases |', '|---|---:|---:|']
        out += ['| %s | %d | %d |' % (code, where[code], n) for code, n in left.most_common()] + ['']
    gone, files = collections.Counter(), collections.Counter()
    for r in these:
        for code, n in (r['opened'].get('loss_codes') or {}).items():
            if code in REMOVED: gone[code] += n; files[code] += 1
    if gone:
        out += ['### What the timeline removed', '', 'Not in the design, so no loss (docs/fusion/MAPPING.md "Writing a design").', '',
                '| What | Files | Cases |', '|---|---:|---:|']
        out += ['| %s | %d | %d |' % (code, files[code], gone[code]) for code in REMOVED if gone[code]] + ['']
    found = opened_blockers(rows)
    if found:
        out += ['### What blocks the most designs (opened)', '', '| Reason | Files | Smallest file that shows it |', '|---|---:|---|']
        out += ['| %s | %d | `%s` (%d KB) |' % (why.replace('|', '/'), n, r['file'].replace('|', '/'), (r['opened'].get('file_bytes') or r['bytes']) // 1024) for why, n, r in found[:40]]
        out += ['']
    out += ['### Files that are not DESIGN EXACT', '']
    for v in OPENED[1:]:
        if v == 'NO SOLID': continue
        of = sorted((r for r in these if r['opened']['result'] == v), key=key)
        if of:
            out += ['#### %s (%d)' % (v, len(of)), '']
            out += ['- `%s`%s' % (r['file'], ': ' + '; '.join(r['opened']['differences'][:6]) if r['opened']['differences'] else '') for r in of]
            out += ['']
    return out


# --- the third stage (--plugin): the file imported through the installed plugin ---

PLUGIN = ['PLUGIN EXACT', 'PLUGIN INCOMPLETE', 'PLUGIN UNCHECKED', 'PLUGIN DIFFERS', 'NO REFERENCE', 'NO SOLID', 'REFUSED', 'TIMEOUT', 'ERROR']
# The report's first item when SolidCraft confirmed no body (fusion_core::selfcheck).
UNCHECKED = 'solids-unchecked'


def install_plugin(archive, folder):
    """Installs the plugin `archive` headless into the plugins folder `folder`, made new (never
    the user's); the start of every solidcraft-cli command that uses it."""
    import subprocess
    shutil.rmtree(folder, ignore_errors=True); os.makedirs(folder)
    base = [autodesk2sc.CLI, '--plugins-dir', folder, '--keep-plugin-approvals']
    def call(params):
        r = subprocess.run(base + ['exec', 'plugin.install', json.dumps(params)], capture_output=True, text=True)
        if r.returncode: raise RuntimeError('plugin.install: ' + (r.stderr or r.stdout).strip()[:300])
        return json.loads(r.stdout)
    dry = call({'path': archive, 'dry_run': True})
    call({'path': archive, 'approval': dry['approval'], 'archive': dry['archive'], 'approve': {'input_folder': True}})
    return base


def matched(expected, measured):
    """Which bodies of a design (`measured`: check_assembly.slim) are bodies the command line
    expects (`expected`: its placed bodies, each used once): (the pairs found, the measured
    bodies that are none of them, those SolidCraft gives no volume for, the expected not found,
    the pairs equal only within the solid's tolerance). A body is told by what it is and where
    it stands (check_assembly.judge), never by its name: the plugin's design names its bodies
    as the command line's does only while it places the same ones."""
    import bisect
    ca = check_assembly
    order = sorted(range(len(expected)), key=lambda i: expected[i]['volume'])
    volumes = [expected[i]['volume'] for i in order]
    window = max([max(ca.exact_limits(e)['volume'], (e.get('wide') or {}).get('volume', 0.0)) for e in expected] or [0.0])
    used, pairs, within, blind = set(), [], 0, []
    left = [g for g in measured if g.get('volume') is not None]
    blind = [g for g in measured if g.get('volume') is None]
    for want in ('exact', 'within tolerance'):
        rest = []
        for g in left:
            lo, hi = bisect.bisect_left(volumes, g['volume'] - window), bisect.bisect_right(volumes, g['volume'] + window)
            near = sorted((i for i in order[lo:hi] if i not in used), key=lambda i: abs(expected[i]['volume'] - g['volume']))
            hit = next((i for i in near if ca.judge(expected[i], g)[0] == want), None)
            if hit is None: rest.append(g); continue
            used.add(hit); pairs.append((expected[hit], g)); within += want != 'exact'
        left = rest
    return pairs, left, blind, [e for i, e in enumerate(expected) if i not in used], within


def plugin_judged(told, count, measured, expected, line_left_out=None):
    """The plugin's row of a file it imported: `told` its loss report, `count` the bodies of the
    design SolidCraft opened, `measured` those bodies where they stand, `expected` the bodies the
    command line places (None when it gave none to compare with), `line_left_out` what the
    command line left out by loss code. `less`: what the user gets less of than from the command
    line (bodies, and the plugin's own reasons)."""
    details = told.get('details') or {}
    totals = details.get('totals') or {}
    codes = [i.get('code') for i in told.get('items') or []]
    left_out = dict(totals.get('left_out') or {})
    placed = totals.get('bodies_placed') or 0
    # a body of several separate pieces is a body for each in SolidCraft: the report says how many the design shows
    shown = totals.get('solids_placed', placed)
    row = {'result': 'ERROR', 'differences': [], 'left_out': left_out, 'summary': told.get('summary') or '',
           'bodies': {'reported': shown, 'in_design': count}, 'check': details.get('check') or {}, 'memory_mib': details.get('memory_mib'), 'step_bytes': totals.get('step_bytes'),
           'unchecked': codes[:1] == [UNCHECKED]}
    if details.get('history'): row['history'] = history_of(details['history'])
    if UNCHECKED in codes and not row['unchecked']:
        row.update(result='PLUGIN DIFFERS', differences=['the report names %s, but not as its first item' % UNCHECKED]); return row
    if count != shown:
        row.update(result='PLUGIN DIFFERS', differences=['%d bodies in the design, the report says %d placed' % (count, shown)]); return row
    if not placed:
        row.update(result=nothing_placed(left_out), differences=['nothing placed'] * bool(left_out) + left_lines(left_out)); return row
    if expected is None:
        row.update(result='NO REFERENCE', differences=['no body compared: the command line gave none to compare with'] + left_lines(left_out)); return row
    pairs, strange, blind, missing, within = matched(expected, measured)
    row['bodies'].update(expected=len(expected), equal=len(pairs), not_compared=len(blind))
    if within: row['bodies']['within_tolerance'] = within
    more = {k: v - (line_left_out or {}).get(k, 0) for k, v in left_out.items() if v > (line_left_out or {}).get(k, 0)}
    # a body SolidCraft gives no volume for where it stands may be any of the missing ones
    fewer = max(0, len(missing) - len(blind))
    if fewer: row['less'] = {'bodies': fewer, 'why': more or {'not named': fewer}}
    if strange:
        g = strange[0]
        row.update(result='PLUGIN DIFFERS', differences=['%d bodies of the design are no body the command line places, e.g. %s (volume %s, centre %s)'
                                                         % (len(strange), g.get('name'), g.get('volume'), g.get('center'))])
    elif fewer and not left_out:
        row.update(result='PLUGIN DIFFERS', differences=['%d bodies the command line places are not in the design, and the report names nothing left out, e.g. %s of %s'
                                                         % (fewer, missing[0]['definition'], missing[0]['path'])])
    elif row['unchecked']: row.update(result='PLUGIN UNCHECKED', differences=['SolidCraft confirmed no body in the plugin (%s)' % UNCHECKED] + left_lines(left_out))
    elif left_out or blind:
        row.update(result='PLUGIN INCOMPLETE', differences=left_lines(left_out) + ['%d placed bodies not compared: SolidCraft could not measure them where they stand' % len(blind)] * bool(blind))
    else: row['result'] = 'PLUGIN EXACT'
    return row


def plugin_design(n, path, out, checker, base, archive_hash, expected, line_left_out):
    """What the installed plugin gives for the file `path` (the `plugin` of its row): the file
    is imported headless with the plugin (`file.import`), every body of the design SolidCraft
    then holds is measured where it stands, and compared with the bodies the command line
    places (plugin_judged). `seconds`: the import and the measure together."""
    ca = check_assembly
    clock = ca.Clock(checker.timeout)
    folder = os.path.join(out, 'plugin', '%05d' % n)
    shutil.rmtree(folder, ignore_errors=True); os.makedirs(folder)
    row = {'result': 'ERROR', 'differences': [], 'left_out': {}, 'bodies': {}}
    try:
        try:
            local = os.path.join(folder, 'in' + os.path.splitext(path)[1].lower())
            try: os.link(path, local)
            except OSError: shutil.copyfile(path, local)
            script = [{'command': 'file.import', 'params': {'path': local}}, {'command': 'inspect.measure', 'params': {}}]
            h = hashlib.sha256(('%s %s ' % (archive_hash, json.dumps(script[1:]))).encode())
            with open(path, 'rb') as f:
                for chunk in iter(lambda: f.read(1 << 20), b''): h.update(chunk)
            key = 'plugin-' + h.hexdigest()
            got = checker._get(key)
            if got is None:
                if checker._stuck(key): raise ca.OutOfTime('the plugin\'s import did not finish in an earlier run (not tried again)')
                sfile, reply = os.path.join(folder, 's.json'), os.path.join(folder, 'o.json')
                with open(sfile, 'w', encoding='utf-8') as f: json.dump(script, f)
                ran, seconds = checker.run(base + ['run', sfile, '--results', '--json-out', reply, '--quiet'], clock, kind='open')
                if ran is None:
                    checker._mark(key, seconds)
                    raise ca.OutOfTime('the file was not imported and measured within the time (killed)')
                try: replies = ca.load(reply)
                except (OSError, ValueError): replies = None
                if ran[0] == 0 and isinstance(replies, list) and len(replies) == 2:
                    got = {'told': replies[0].get('loss_report') or {}, 'errors': replies[0].get('errors'),
                           'bodies': [ca.slim(b) for b in replies[1].get('bodies') or []], 'seconds': round(seconds, 1)}
                else:
                    got = {'error': autodesk2sc._last_line(ran[2], ran[1]).replace(folder + os.sep, '')[:400] or 'no reply', 'seconds': round(seconds, 1)}
                checker._put(key, got)
            if 'error' in got:
                row.update(result='REFUSED', differences=[got['error']])
            else:
                row = plugin_judged(got['told'], len(got['bodies']), got['bodies'], expected, line_left_out)
            row['seconds'] = got.get('seconds')
        except ca.OutOfTime as e: row.update(result='TIMEOUT', differences=[ca.timed_out(checker.timeout, e)])
        except Exception as x: row.update(result='ERROR', differences=['%s: %s' % (type(x).__name__, x)])
    finally:
        if not checker.keep: shutil.rmtree(folder, ignore_errors=True)
    return row


def plugin_summary(rows):
    these = [r['opened']['plugin'] for r in rows if (r.get('opened') or {}).get('plugin')]
    return 'Fusion files through the plugin: %d files: %s' % (len(these), check_assembly.counts(these, PLUGIN) or 'none')


def plugin_markdown(rows):
    """The report's part on the plugin; empty when no file went through it."""
    these = sorted((r for r in rows if (r.get('opened') or {}).get('plugin')), key=key)
    if not these: return []
    out = ['## Through the plugin', '', plugin_summary(rows), '']
    out += ['Each file imported headless by the installed plugin (`file.import`), every body of the design measured where it stands and compared with the bodies '
            'the command line places. PLUGIN EXACT: every body the command line places, nothing else, nothing left out. PLUGIN INCOMPLETE: what is in the '
            'design is right, bodies are left out and named. PLUGIN UNCHECKED: as before, but SolidCraft confirmed no body in the plugin and the report says so first. '
            'PLUGIN DIFFERS: a body that is not the command line\'s, a body missing without a name, or a count that is not the report\'s. '
            'REFUSED: the import ended with a message and no design.', '']
    cross = collections.Counter((r['opened']['result'], r['opened']['plugin']['result']) for r in these)
    out += ['### Beside the command line', '', '| Command line | Plugin | Files |', '|---|---|---:|']
    out += ['| %s | %s | %d |' % (a, b, n) for (a, b), n in sorted(cross.items(), key=lambda x: (OPENED.index(x[0][0]), PLUGIN.index(x[0][1])))] + ['']
    ps = [r['opened']['plugin'] for r in these]
    mid = lambda xs: sorted(xs)[len(xs) // 2] if xs else 0
    memory = [p['memory_mib'] for p in ps if p.get('memory_mib') is not None]
    seconds = [p['seconds'] for p in ps if p.get('seconds') is not None]
    staged = [p['check'].get('designs_staged') or 0 for p in ps if p.get('check')]
    out += ['### What it costs', '',
            'Memory of the plugin at its end: median %.0f MiB, most %.0f MiB. Import and measure together: median %.0f s, most %.0f s. '
            'Designs staged to confirm the bodies: %d files with one, %d with more (most %d).'
            % (mid(memory), max(memory or [0]), mid(seconds), max(seconds or [0]), sum(1 for x in staged if x == 1), sum(1 for x in staged if x > 1), max(staged or [0])), '']
    less = [(r, p) for r, p in zip(these, ps) if p.get('less') or p['result'] in ('REFUSED', 'TIMEOUT', 'ERROR', 'PLUGIN UNCHECKED')
            or (p['result'] == 'PLUGIN DIFFERS' and r['opened']['result'] != 'DESIGN DIFFERS')]
    out += ['### Files where the plugin gives less than the command line (%d)' % len(less), '']
    for r, p in less:
        if p.get('less'):
            why = '%d bodies fewer: %s' % (p['less']['bodies'], ', '.join('%d %s' % (v, k) for k, v in sorted(p['less']['why'].items())))
        else: why = '%s: %s' % (p['result'], '; '.join(p['differences'][:2]))
        size = '%.0f MB file' % ((r['opened'].get('file_bytes') or 0) / 1e6)
        step = p.get('step_bytes')
        out += ['- `%s` (%s%s): %s' % (r['file'], size, ', %.0f MB of STEP placed' % (step / 1e6) if step else '', why)]
    out += [''] * bool(less)
    out += ['### Files that are not PLUGIN EXACT', '']
    for v in PLUGIN[1:]:
        if v == 'NO SOLID': continue
        of = [(r, p) for r, p in zip(these, ps) if p['result'] == v]
        if of:
            out += ['#### %s (%d)' % (v, len(of)), '']
            out += ['- `%s`%s' % (r['file'], ': ' + '; '.join(p['differences'][:6]) if p['differences'] else '') for r, p in of] + ['']
    return out


# --- the history: counted apart, no verdict ---

def history_of(about):
    """What a row keeps of the importer's `history` (fusion_core::selfcheck::history)."""
    keys = ('outcome', 'checked', 'reason', 'what', 'message', 'sketches', 'extrudes', 'params', 'stored', 'built')
    out = {k: about[k] for k in keys if about.get(k) not in (None, '')}
    parts = [{k: c[k] for k in ('name',) + keys[:4] if c.get(k) not in (None, '')} for c in about.get('components') or []]
    if parts: out['components'] = parts
    return out


def checked_history(h):
    return bool(h) and h.get('outcome') == 'history' and h.get('checked') is True and not h.get('reason')


def history_components(h):
    """(components with solid bodies, those that hold their checked history) of a file."""
    parts = (h or {}).get('components')
    if parts is None: return (1, 1) if checked_history(h) else (1, 0) if h else (0, 0)
    return len(parts), sum(1 for c in parts if checked_history(c))


def is_history(h):
    """The file came in as its feature history, checked equal to the stored solids: every
    component with solid bodies holds its own."""
    return checked_history(h) and history_components(h)[1] == history_components(h)[0]


def is_partly(h):
    """Some components of the file hold their checked history, the others their exact solids."""
    return bool(h) and not is_history(h) and history_components(h)[1] > 0


def history_reasons(h):
    """Why a file, or components of it, have no checked history: the importer's reason for each
    such component (each reason once for the file), with what it names; the unread feature
    kinds of a timeline each on its own."""
    out = []
    for c in [c for c in h.get('components') or [] if not checked_history(c)] or [h]:
        code, what = c.get('reason') or 'no reason given', c.get('what') or ''
        if code == 'feature-kind': whys = ['feature kind: ' + k for k in what.split(', ') if k] or [code]
        else: whys = ['%s: %s' % (code, what) if what else code]
        out += [w for w in whys if w not in out]
    return out


def history_blockers(rows, of=lambda o: o.get('history')):
    by = collections.defaultdict(list)
    for r in rows:
        h = of(r.get('opened') or {})
        if h and not is_history(h):
            for why in history_reasons(h): by[why].append(r)
    size = lambda r: r['opened'].get('file_bytes') or r['bytes']
    return sorted(((why, len(rs), min(rs, key=size)) for why, rs in by.items()), key=lambda x: (-x[1], x[0]))


def history_counts(rows, of=lambda o: o.get('history')):
    """(files, as checked history, with the checked history of some components, components with
    solid bodies, components with their checked history)."""
    these = [h for h in (of(r.get('opened') or {}) for r in rows) if h]
    parts = [history_components(h) for h in these]
    return len(these), sum(1 for h in these if is_history(h)), sum(1 for h in these if is_partly(h)), sum(p[0] for p in parts), sum(p[1] for p in parts)


def history_summary(rows):
    say = lambda c: ('%d files: %d as checked history, %d with the checked history of some components, %d as exact solids '
                     '(%d of their %d components with solid bodies hold their history)' % (c[0], c[1], c[2], c[0] - c[1] - c[2], c[4], c[3]))
    text = 'Fusion files with their feature history: ' + say(history_counts(rows))
    plugin = history_counts(rows, plugin_history)
    if plugin[0]: text += '; through the plugin: ' + say(plugin)
    return text


plugin_history = lambda o: (o.get('plugin') or {}).get('history')


def history_markdown(rows):
    """The report's part on the history; empty when no file's history was asked."""
    if not history_counts(rows)[0]: return []
    out = ['## Feature history', '', history_summary(rows), '']
    out += ['A component with solid bodies comes in as its feature history (parameters, sketches, extrudes) only when SolidCraft built that history and it '
            'gives exactly the solids the file stores for it: body count, volume, area, bounding box and centre of mass; every other component comes in as '
            'its exact solids, with the first reason the importer found. A file is counted as checked history when every such component of it is. '
            'This part changes no verdict above.', '']
    found = history_blockers(rows)
    if found:
        out += ['### What blocks the most designs (history)', '', '| Reason | Files | Smallest file that shows it |', '|---|---:|---|']
        out += ['| %s | %d | `%s` (%d KB) |' % (why.replace('|', '/'), n, r['file'].replace('|', '/'), (r['opened'].get('file_bytes') or r['bytes']) // 1024) for why, n, r in found[:60]]
        out += ['']
    got = sorted((r for r in rows if is_history((r.get('opened') or {}).get('history'))), key=key)
    if got:
        out += ['### Files that come in as checked history (%d)' % len(got), '']
        out += ['- `%s`: %s sketches, %s extrudes, %s parameters' % (r['file'], r['opened']['history'].get('sketches', 0), r['opened']['history'].get('extrudes', 0), r['opened']['history'].get('params', 0)) for r in got] + ['']
    some = sorted((r for r in rows if is_partly((r.get('opened') or {}).get('history'))), key=key)
    if some:
        out += ['### Files with the checked history of some components (%d)' % len(some), '']
        out += ['- `%s`: %d of %d components; the others: %s' % ((r['file'],) + history_components(r['opened']['history'])[::-1] + ('; '.join(history_reasons(r['opened']['history'])),)) for r in some] + ['']
    held = lambda h: (is_history(h), history_components(h))
    apart = sorted((r for r in rows if plugin_history(r.get('opened') or {}) and held(r['opened'].get('history')) != held(plugin_history(r['opened']))), key=key)
    if apart:
        out += ['### Files where the plugin and the command line differ (%d)' % len(apart), '']
        say = lambda h: ('history' if is_history(h) else 'history of %d of %d components (the others: %s)' % (history_components(h)[::-1] + ('; '.join(history_reasons(h)),)) if is_partly(h)
                         else 'exact solids (%s)' % '; '.join(history_reasons(h or {})))
        out += ['- `%s`: command line %s, plugin %s' % (r['file'], say(r['opened'].get('history')), say(plugin_history(r['opened']))) for r in apart] + ['']
    return out


def attach(rows, file, opened, size):
    """Puts the second stage's result of `file` into the row of its root design (the file's own
    row for a .f3d, or when the root is not among the rows: the file's first)."""
    opened['file_bytes'] = size
    mine = [r for r in rows if r['file'] == file]
    if not mine:
        mine = [{'file': file, 'design': '', 'result': 'ERROR', 'reasons': ['no row of the first stage'], 'solids': 0, 'others': 0, 'seconds': 0, 'bytes': size}]
        rows += mine
    for r in mine: r.pop('opened', None)
    root = next((r for r in mine if r['design'] == opened.get('root')), mine[0])
    root['opened'] = opened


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
    return 'Fusion designs (.f3d, .f3z): %d designs in %d files: %s' % (len(rows), nfiles, check_assembly.counts(rows, VERDICTS, 'reasons') or 'none')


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
            'Whether the file opens as a design is the second stage ("Opened as designs"); the history is counted apart ("Feature history").', '']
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
    out += opened_markdown(rows)
    out += plugin_markdown(rows)
    out += history_markdown(rows)
    return '\n'.join(out)


def main(argv):
    args, opt = list(argv), {'sample': 0, 'jobs': 6, 'timeout': TIMEOUT, 'percent': 0.0, 'seed': '1', 'out': os.path.join(ROOT, 'out', 'fusion')}
    opt['plugin-zip'] = os.path.join(ROOT, 'out', 'autodesk-import.zip')
    for flag, kind in (('--sample', int), ('--jobs', int), ('--timeout', float), ('--percent', float), ('--seed', str), ('--out', str), ('--plugin-zip', str)):
        if flag in args:
            i = args.index(flag)
            if i + 1 >= len(args): sys.exit(__doc__)
            opt[flag[2:]] = kind(args[i + 1])
            del args[i:i + 2]
    no_cache, keep, again, opening = '--no-cache' in args, '--keep' in args, '--only-timeouts' in args, '--no-design' not in args
    plugin = '--plugin' in args
    if plugin and not opening: sys.exit('--plugin goes with a run that opens the designs, not with --no-design')
    args = [a for a in args if a not in ('--no-cache', '--keep', '--only-timeouts', '--no-design', '--plugin')]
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
        late_opened = {r['file'] for r in kept['designs'] if (r.get('opened') or {}).get('result') == 'TIMEOUT'
                       or plugin and ((r.get('opened') or {}).get('plugin') or {}).get('result') == 'TIMEOUT'} if opening else set()
        todo = [p for p in todo if label(p, tops) in names | late_opened]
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
        if again:      # a file whose archive was not unpacked (its own row) has all its designs asked
            tasks = [t for t in tasks if key(t) in late or t['file'] in late]
            redo = {key(t) for t in tasks} | {t['file'] for t in tasks} | {key(r) for r in rows}
            rows = [r for r in kept['designs'] if key(r) not in redo] + rows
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
        if again:                             # a design measured again keeps what the second stage found
            old = {key(r): r['opened'] for r in kept['designs'] if r.get('opened')}
            for r in rows:
                if key(r) in old: r.setdefault('opened', old[key(r)])
        if opening:
            # the second stage: each file written as a design, opened and compared body by body
            files_now = [p for p in todo if not again or label(p, tops) in late_opened]
            checker = check_assembly.Checker(opt['jobs'], opt['timeout'], os.path.join(cache, 'fusion-designs') if cache else None, keep, retry=again, confirm=again)
            checker.answers = cache
            say('# opened as designs: %d files' % len(files_now))
            if plugin:
                archive = os.path.abspath(opt['plugin-zip'])
                if not os.path.isfile(archive): sys.exit('--plugin needs the built plugin: %s is missing (sh tools/package-plugin.sh, or --plugin-zip FILE)' % archive)
                archive_hash = hashlib.sha256(check_assembly.read(archive)).hexdigest()
                with_plugin = install_plugin(archive, os.path.join(out, 'plugins'))
                say('# through the plugin: %s installed in %s' % (archive, os.path.join(out, 'plugins')))
            def two(item):
                n, path = item
                o = open_design(n, path, out, checker)
                known = o.pop('_known', None)
                if plugin:
                    p = o['plugin'] = plugin_design(n, path, out, checker, with_plugin, archive_hash, known, o.get('left_out'))
                    say('plugin: %-17s %s%s' % (p['result'], label(path, tops), '  (%s)' % '; '.join(p['differences'][:3]) if p['differences'] else ''))
                # no line of this stage starts with a verdict word: tools/progress.py counts those as designs of the first
                say('opened: %-17s %s%s' % (o['result'], label(path, tops), '  (%s)' % '; '.join(o['differences'][:3]) if o['differences'] else ''))
                return path, o
            for path, o in list(pool.map(two, enumerate(files_now, 1))):
                attach(rows, label(path, tops), o, os.path.getsize(path))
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
    if any(r.get('opened') for r in rows): say(opened_summary(rows))
    if plugin: say(plugin_summary(rows))
    if history_counts(rows)[0]: say(history_summary(rows))
    if before is not None:
        gained, lost, _ = changes(rows, before)
        say('against the run before: %d became SOLIDS, %d no longer SOLIDS' % (len(gained), len(lost)))
    say('report: %s.md, %s.json' % (base, base))
    if page: check.progress_page(os.path.join(ROOT, 'out'))
    return rows


if __name__ == '__main__':
    main(sys.argv[1:])
