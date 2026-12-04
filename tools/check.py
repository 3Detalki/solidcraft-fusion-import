#!/usr/bin/env python3
"""Check the importer's rebuild of each Inventor part against the solid stored in the part.

usage: python3 tools/check.py [DIR_OR_FILE ...] [--sample N | --percent P [--seed S]] [--jobs J] [--timeout SECONDS] [--out DIR] [--pictures | --no-pictures]
                              [--no-cache] [--retry-timeouts | --only-timeouts] [--no-document]
                              [--no-assemblies | --only-assemblies] [--assembly-sample N] [--keep-assemblies] [--plugin | --plugin-history] [--recheck]
       (default: tests/fixtures/; --sample takes the same N parts every time; --percent P takes
        the same P percent of the parts and of the assemblies every time, each file judged by its
        path, so 10 holds every file of 5 and new files move no other; --seed S another draw; runs in parallel;
        --timeout limits each part, default 300 s; --out DIR writes the reports and the per-part
        files there, leaving out/ as it is)

For every .ipt the `autodesk2sc` program imports the part, writes the stored solid as STEP, rebuilds
the history headless with solidcraft-cli and measures both (docs/inventor/MAPPING.md "Checking a
rebuild"). The verdict for each part:

  EXACT           the rebuild equals the stored solid: body count, volume, area (relative 1e-5),
                  bounding box and centre of mass (1e-3 mm)
  WITHIN TOLERANCE  not exact, but equal within the limits widened by the stored solid's
                  tolerance (some faces stored only as approximations; docs/inventor/MAPPING.md
                  "Approximated faces"); never counted as exact
  IMPORT ONLY     the rebuild equals the stored solid, but no feature was rebuilt: the part's
                  body is brought in whole by a feature of the part (an imported file, a body
                  derived from another part; docs/inventor/MAPPING.md "Imported and derived bodies").
                  Equal by construction, so never counted as exact
  DIFFERS         it does not; the report says which numbers
  NO REFERENCE    the stored solid cannot be carried over yet (the reasons are listed); only the
                  bounding box of its vertices is compared ("bbox only"), which proves nothing
  NO SOLID        the file holds no solid body (sketches, skeletons, surfaces only) and the
                  rebuild builds none: nothing is compared, never counted as exact. A rebuild
                  that builds a solid where the file has none is DIFFERS
  REBUILD FAILED  SolidCraft could not rebuild the history
  TIMEOUT         no result: the part took longer than --timeout (`autodesk2sc` and every
                  solidcraft-cli it started were killed), or a process was ended by a signal
                  (the kernel's at the run's memory cap; counted apart in the summary): never
                  kept, asked again by --only-timeouts like a timeout
  ERROR           the part could not be read

These verdicts are the command script's: SolidCraft runs it, a refused command is left out and
the script run again, a refused fillet is asked another way. The plugin users install writes a
design document instead and has none of that, so beside each verdict stands a second, separate
measurement (`autodesk2sc --as-plugin`; --no-document leaves it out): the document as the plugin
writes it, opened and measured once and decided by the plugin's own rule. The plugin would give

  history            the document equals the stored solid (or is within its tolerance) and no
                     feature was lost
  import only        as history, but it is nothing but bodies brought in whole
  exact body         the document differs from the stored solid, or a feature was lost: the
                     user gets the stored solid as one body, with parameters and sketches
  history unchecked  there is no reference, or the file holds no solid body (or nothing could
                     be measured and no feature was lost): the user gets the history as it is
  not known          the part could not be read, or its time was used up (the limit covers both
                     routes; the script verdict stays)

The reports count it on a second line, cross it with the script verdict and name the parts on
which the two routes disagree. It changes no verdict.

Writes out/check-report.html (pictures of both bodies when there are at most 60 parts or with
--pictures), out/check-report.md and out/check-report.json; the per-part files go to out/check/.
While it runs, every finished part is a line in out/check-run.log; `python3 tools/progress.py`
(and out/progress.html, rewritten every 20 s) shows how far the run is and compares it with the report of the run before
(out/check-report.prev.json, copied when the run starts).

SolidCraft is asked once for each input. Nearly all of a part's time is solidcraft-cli, and it
answers the same script or STEP the same way, so its answers are kept in out/cache/ (one folder
per solidcraft-cli program) and a run asks only for what the importer now writes differently.
The importer itself runs on every part every time. An input solidcraft-cli did not finish
within the limit is marked there and not tried again: the part is TIMEOUT at once. A part's
route (the script's, the plugin's) that has no result again in --only-timeouts or
--retry-timeouts is marked for the file, whatever importer reads it: the runs after it do not
start that route, until the next retry.
--retry-timeouts tries all of those again; --no-cache asks SolidCraft for everything and keeps nothing
(runs with pictures do that too: a kept answer has no design to draw). Deleting out/cache/ is
always safe. The key of a kept answer leaves out what cannot change it (the file properties;
`autodesk2sc --cache-key`).

--only-timeouts runs only the parts of the last report (check-report.json in the --out folder)
that were TIMEOUT or whose plugin column is "not known" for a timeout, tries their marked inputs
again, and writes the three reports again with those rows replaced; the other rows stay as they
were. An input marked again there is confirmed: the --only-timeouts after it do not ask
SolidCraft for the same bytes a third time (clear_marks), so a retry costs only what is new
or what the importer now writes differently; --retry-timeouts or a longer --timeout ask again. Those parts are the heavy ones: give it few jobs (--jobs 2 to 4), and --timeout to give
them more time. It refuses when the report is of another set of parts, has no record of the
run (check-report.run.json: the importer's hash, the SolidCraft build, whether the plugin
column was measured) or was written by another importer binary or SolidCraft build: rows of
two importers are not mixed.

Only one run at a time writes to an output folder: a run holds the lock out/check.lock (released
when the process ends, also when it is killed) and a second run on the same folder stops at once,
naming the one that runs. Runs with different --out folders can run side by side.

Every .iam under the folders (not in OldVersions) is checked as an assembly after the parts
(tools/check_assembly.py: its verdicts ASSEMBLY EXACT, ASSEMBLY INCOMPLETE, ASSEMBLY DIFFERS, NO
REFERENCE, TIMEOUT, ERROR are counted apart and never in the parts' numbers), each within
--timeout. Each kind of file is reported on its own (KINDS): check-report.md and .html begin with
one summary line per kind, "Parts (.ipt)" and "Assemblies (.iam)", then a section for each;
check-report.json stays the parts' list, check-assemblies.json is the assemblies' (with
check-assemblies.md, .html, .log and .run.json: the importer's hash, the SolidCraft build,
whether --plugin was measured, the time). The parts' reports are written before the assemblies
start and again with them at the end. --no-assemblies leaves them out, --only-assemblies checks
nothing else (the parts' reports stay as they are), --assembly-sample N takes the same N
assemblies every time, --keep-assemblies keeps their designs and STEP files (else only their
reports stay). --only-timeouts also checks again the assemblies of the last report that ran out
of time on either route (refused as for the parts when that report was written by another
importer, SolidCraft build or --plugin setting). An assembly's input that did not finish is
marked as a part's is (a part's measure, the check's opening, the importer's own opening named
in its `running` file, each after one call ran most of the limit; the importer's call itself),
and an assembly that runs out of time again in --only-timeouts or
--retry-timeouts is marked whole: the next run lists it as TIMEOUT with that reason at once,
until the next retry. These marks hold for a rebuilt importer too: a plain run does not try
them again, --only-timeouts and --retry-timeouts do. An assembly whose constraints the importer makes is opened once for the
importer's proof of its joints and the check together (`autodesk2sc --check-also`: the check takes
those replies only for its very document, commands and SolidCraft build); --recheck makes the
check open every design itself. --plugin
also imports each assembly as the plugin does (`autodesk2sc X.iam --as-plugin`: the plugin's reach
and check) and checks that design the same way: a second summary line and a column "plugin
would give" (its verdict and the occurrences it leaves out, by reason). The parts are their stored
solids there, as on the first route (the plugin's option `content` set to `exact`).
--plugin-history is --plugin with the plugin's default for the parts: each part with its feature
history when that gives its stored solid, else as that solid. It asks SolidCraft about every
part's history, so it is for a sample (--assembly-sample N or --percent P with
--only-assemblies), not for the full run; the report then also counts the parts with their
history and those without by reason."""
import base64, collections, datetime, fcntl, glob, hashlib, html, urllib.parse, json, os, random, shutil, signal, subprocess, sys, threading, time
from concurrent.futures import ThreadPoolExecutor
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, ROOT)
import autodesk2sc
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import check_assembly

VERDICTS = ['EXACT', 'WITHIN TOLERANCE', 'IMPORT ONLY', 'DIFFERS', 'NO REFERENCE', 'NO SOLID', 'REBUILD FAILED', 'TIMEOUT', 'ERROR']
DONE = ('EXACT', 'IMPORT ONLY')      # nothing of the part's history is missing
PLUGIN = ['history', 'import only', 'exact body', 'history unchecked', 'not known']      # what the plugin would give
# the script verdicts that say the same as each of them; any other pair is a disagreement
SAME = {'history': ('EXACT', 'WITHIN TOLERANCE'), 'import only': ('IMPORT ONLY',), 'exact body': ('DIFFERS', 'REBUILD FAILED'),
        'history unchecked': ('NO REFERENCE', 'NO SOLID')}
# The kinds of file a run checks. Each is counted, reported and recorded on its own, by its title,
# never in one total with another: `key` names its block in docs/results.json, `report` its files
# in the --out folder (.json, .md, .html, .run.json, .prev.json), `log` its line per file (the
# verdict first, then `fields` words before the file's name), `name` the field of a row that
# names the file. A new kind (drawings) is one more entry, with its checker and its record.
KINDS = [
    {'key': 'parts', 'title': 'Parts (.ipt)', 'noun': 'parts', 'ext': '.ipt', 'report': 'check-report', 'log': 'check-run.log', 'fields': 1,
     'name': 'part', 'verdicts': VERDICTS, 'exact': 'EXACT', 'failed': ('REBUILD FAILED', 'TIMEOUT', 'ERROR')},
    {'key': 'assemblies', 'title': 'Assemblies (.iam)', 'noun': 'assemblies', 'ext': '.iam', 'report': 'check-assemblies', 'log': 'check-assemblies.log', 'fields': 2,
     'name': 'assembly', 'verdicts': check_assembly.VERDICTS, 'exact': 'ASSEMBLY EXACT', 'failed': ('TIMEOUT', 'ERROR')},
]
KIND = {k['key']: k for k in KINDS}
PICTURES_UP_TO = 60
TIMEOUT = 300      # seconds per part
STUCK = 0.8        # an input solidcraft-cli ran on alone for this share of the limit is not tried again
OF_FILES = ('file-', 'assembly-', 'importer-')      # the marks of a whole file's route or call, not of an input's bytes


def project_only(manifest=os.path.join(ROOT, 'corpus', 'inventor', 'github.json')):
    """The GitHub parts fetched only so that their projects' assemblies and drawings are complete
    (corpus/inventor/github.json `project`): the check does not measure them, the thinned `files` it does."""
    if not os.path.exists(manifest): return set()
    top = os.path.join(ROOT, 'corpus', 'inventor', 'files', 'github')
    return {os.path.join(top, r['repo'].replace('/', '__'), f['path']) for r in json.load(open(manifest))['repos']
            for f in r.get('project', []) if f['path'].lower().endswith('.ipt')}


def parts(tops):
    skip = project_only()
    for top in tops:
        if os.path.isfile(top):
            yield os.path.abspath(top); continue
        for d, _, fs in os.walk(top):
            if 'OldVersions' in d: continue
            yield from (p for p in (os.path.join(d, f) for f in sorted(fs) if f.lower().endswith('.ipt'))
                        if os.path.abspath(p) not in skip)


def label(path, tops):
    for top in tops:
        if os.path.isdir(top) and os.path.abspath(path).startswith(os.path.abspath(top) + os.sep):
            return os.path.relpath(path, top)
    return os.path.basename(path)


def picture(src, png):
    """A small isometric picture of a design or STEP file; False when it could not be made."""
    r = subprocess.run([autodesk2sc.CLI, 'snapshot', '--in', src, '--out', png, '--width', '520', '--height', '390', '--view', 'iso', '--no-grid'],
                       capture_output=True, text=True)
    return r.returncode == 0 and os.path.exists(png)


def run_limited(cmd, timeout):
    """(returncode, stdout, stderr) of `cmd`, or None when it ran longer than `timeout` seconds.
    The child gets its own process group, and on timeout the whole group is killed, so no
    solidcraft-cli it started keeps running."""
    group = {'creationflags': subprocess.CREATE_NEW_PROCESS_GROUP} if os.name == 'nt' else {'start_new_session': True}
    proc = subprocess.Popen(cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, encoding='utf-8', errors='replace', **group)
    try:
        out, err = proc.communicate(timeout=timeout)
        return proc.returncode, out, err
    except subprocess.TimeoutExpired:
        if os.name == 'nt': proc.kill()
        else:
            try: os.killpg(proc.pid, signal.SIGKILL)
            except ProcessLookupError: pass
        proc.communicate()
        return None


def answers_folder():
    """The folder with solidcraft-cli's answers for the program installed now, made when it is not
    there (None with no solidcraft-cli). The tests read and fill it too (tests/test_starter.py)."""
    build = solidcraft_build()
    if build == 'none': return None
    folder = os.path.join(ROOT, 'out', 'cache', build)
    os.makedirs(folder, exist_ok=True)
    return folder


def cache_folder(limit, retry=False, keep_parts=False):
    """The folder with solidcraft-cli's answers for the program installed now. Answers of another
    version or build are deleted, and so are the marks of inputs that did not finish when
    `retry` is set or the limit is now longer than they were given; with `keep_parts`
    (--only-timeouts) a retry keeps the marks of parts measured alone for an assembly."""
    folder = answers_folder()
    if not folder: return None
    top = os.path.dirname(folder)
    for other in os.listdir(top):
        if os.path.join(top, other) != folder: shutil.rmtree(os.path.join(top, other), ignore_errors=True)
    clear_marks(folder, limit, retry, keep_parts)
    return folder


def clear_marks(cache, limit, retry=False, keep_parts=False):
    """Forget which inputs did not finish: all of them (`retry`), or those given less time than `limit` allows now.
    `keep_parts` (--only-timeouts without --retry-timeouts) keeps two kinds of mark:
    - of the parts measured alone for assemblies (`part-*`): such a measure is one call that keeps
      nothing between attempts, so a retry would only repeat it, and an assembly placing the part
      has it "not compared" instead (tools/check_assembly.py);
    - of an input that was marked, tried again in such a retry and marked again there
      (`KEY.confirmed` beside it, mark_input): the same bytes on the same SolidCraft build are the
      same work, whatever importer wrote them, so only a longer limit or --retry-timeouts asks
      again. A mark it does forget leaves `KEY.tried`: the input is on its second attempt.
    The marks of whole files (OF_FILES) are never confirmed: a retry is where a new importer gets
    its try at them."""
    folders = (cache, os.path.join(cache, 'assemblies'))
    for mark in (m for f in folders for m in glob.glob(os.path.join(f, '*.timeout'))):
        key = mark[:-len('.timeout')]
        try: longer = float(open(mark).read().split()[0]) < STUCK * limit
        except (ValueError, IndexError): longer = True
        kept = keep_parts and ((os.path.basename(os.path.dirname(mark)) == 'assemblies' and os.path.basename(mark).startswith('part-'))
                               or os.path.exists(key + '.confirmed'))
        if not (longer or (retry and not kept)): continue
        os.remove(mark)
        # an input tried again in this retry, at the limit it was marked at
        again = keep_parts and not longer and not os.path.basename(mark).startswith(OF_FILES)
        for note, wanted in (('.tried', again), ('.confirmed', False)):
            if wanted: open(key + note, 'w').close()
            elif os.path.exists(key + note): os.remove(key + note)
    if retry and not keep_parts:      # --retry-timeouts: also what is known of inputs with no mark now
        for note in (n for f in folders for e in ('.tried', '.confirmed') for n in glob.glob(os.path.join(f, '*' + e))): os.remove(note)


def mark_input(cache, key, ran, confirm=False):
    """Mark the input `key` as not finishing: solidcraft-cli ran `ran` seconds on it alone.
    `confirm` (--only-timeouts): when it was marked before and is tried again now (`KEY.tried`,
    clear_marks), the mark is confirmed and the retries after this one keep it."""
    with open(os.path.join(cache, key + '.timeout'), 'w') as f: f.write('%d' % ran)
    if confirm and os.path.exists(os.path.join(cache, key + '.tried')): open(os.path.join(cache, key + '.confirmed'), 'w').close()


def mark_stuck(folder, cache, timeout, confirm=False):
    """After a part was killed: when solidcraft-cli had run on one input for most of the limit,
    mark that input (named in the part's `running` file) so the next run does not try it again."""
    try:
        running = os.path.join(folder, 'running')
        with open(running) as f: ran, key = time.time() - os.path.getmtime(running), f.read().strip()
    except OSError: return
    if key.isalnum() and ran >= STUCK * timeout: mark_input(cache, key, ran, confirm)


def ended(cmd, run):
    """Why `run` (run_limited's) of `cmd` gave no result because a process was ended by a signal,
    or None (check_assembly.ended)."""
    return run and check_assembly.ended(cmd, run[0], run[2])


def importer_hash():
    """The sha256 of the importer binary, to tell which importer wrote a report."""
    import hashlib
    h = hashlib.sha256()
    with open(autodesk2sc.tool(), 'rb') as f:
        for chunk in iter(lambda: f.read(1 << 20), b''): h.update(chunk)
    return h.hexdigest()


def solidcraft_build():
    """The solidcraft-cli program installed now, as the cache folder names it ('none' when there is none)."""
    cli = shutil.which(autodesk2sc.CLI)
    if not cli: return 'none'
    version = subprocess.run([cli, '--version'], capture_output=True, text=True).stdout.split()[-1:] or ['unknown']
    info = os.stat(cli)
    return '%s-%d-%d' % (version[0], info.st_size, info.st_mtime)


def timed_out(row):
    """Whether the part ran out of time on either route: the script route is TIMEOUT, or the
    plugin column is "not known" because of a timeout."""
    return row['result'] == 'TIMEOUT' or plugin_timed_out(row.get('plugin') or {})


def plugin_timed_out(p):
    return p.get('gives') == 'not known' and (p.get('reason', '').startswith('timeout') or check_assembly.is_ended(p.get('reason', '')))


def again_mark(cache, path, route):
    """The file that marks a part's `route` ('script', 'plugin') as having no result within the
    limit again when the timeouts of an earlier run were retried (--only-timeouts,
    --retry-timeouts); None without a cache. While it is there a run does not start that route:
    the part is paid for in the retries only, where a new importer gets its try (clear_marks
    removes the marks then). The rule of check_assembly.retried, for a part."""
    if not cache: return None
    try: return os.path.join(cache, check_assembly.again_key('file', path, route) + '.timeout')
    except OSError: return None


def write_mark(mark, seconds, ended=False):
    with open(mark, 'w') as f: f.write(check_assembly.again_mark(seconds, ended))


def again_why(mark):
    """The reason of a route its mark holds back (check_assembly.again_why)."""
    with open(mark) as f: return str(check_assembly.again_why(f.read()))


def blank(path, tops):
    """A part's row before anything is known of it."""
    return {'part': label(path, tops), 'file': path, 'release': '?', 'result': 'ERROR', 'differences': [], 'blocked': [],
            'features': {}, 'losses': 0, 'loss_items': [], 'loss_codes': {}}


def assembly_timed_out(row):
    """Whether the assembly ran out of time on either route (the command line's or the plugin's)."""
    return row['result'] == 'TIMEOUT' or (row.get('plugin') or {}).get('result') == 'TIMEOUT'


PARTS_RUN = (('importer', 'importer binary'), ('solidcraft', 'SolidCraft build'), ('document', 'plugin column setting (--no-document)'))
ASSEMBLIES_RUN = (('importer', 'importer binary'), ('solidcraft', 'SolidCraft build'), ('plugin', 'plugin column setting (--plugin)'))


def last_run(base, paths, run, keys=PARTS_RUN, noun='parts'):
    """The rows of the last report `base`.json for --only-timeouts, or exit with why they cannot
    be mixed with rows measured now: another set of parts (or of `noun`), no record of the run,
    another importer binary or SolidCraft build, or the plugin column measured in one and not the other."""
    try:
        rows = json.load(open(base + '.json', encoding='utf-8'))
        was = json.load(open(base + '.run.json', encoding='utf-8'))
    except (OSError, ValueError) as e:
        sys.exit('--only-timeouts needs the last report and its record (%s): %s; run the whole set' % (os.path.basename(base) + '.run.json', e))
    if sorted(os.path.abspath(r['file']) for r in rows) != sorted(os.path.abspath(p) for p in paths):
        sys.exit('--only-timeouts: the last report (%d %s) is of another set of %s than this run (%d); run the whole set' % (len(rows), noun, noun, len(paths)))
    for key, what in keys:
        if was.get(key) != run[key]:
            sys.exit('--only-timeouts: the last report was written with another %s (%s, now %s): its rows cannot be mixed with new ones; run the whole set'
                     % (what, was.get(key), run[key]))
    return rows, was


def verdict(report):
    """The part's verdict and its differences or reasons, from the report `autodesk2sc` wrote."""
    ref, rebuild = report.get('reference') or {}, report.get('rebuild') or {}
    if not rebuild.get('ok'):
        return 'REBUILD FAILED', [rebuild.get('message') or 'not rebuilt']
    if ref.get('kind') == 'stored solid':
        v = {'exact': 'EXACT', 'within tolerance': 'WITHIN TOLERANCE'}.get(ref.get('verdict'), 'DIFFERS')
        if ref.get('import_only') and v != 'DIFFERS': v = 'IMPORT ONLY'      # equal, with no feature rebuilt
        return v, ref.get('differences') or []
    if ref.get('kind') == 'no solid':      # the file holds no solid body: nothing to compare
        if ref.get('verdict') == 'no solid': return 'NO SOLID', ['the file holds no solid body and the history builds none']
        return 'DIFFERS', ref.get('differences') or []
    return 'NO REFERENCE', ref.get('blocked') or []


def plugin_gives(path, folder, row, left, timeout, cache=None, confirm=False):
    """What the plugin would hand the user for the part (`autodesk2sc --as-plugin`, docs/inventor/MAPPING.md
    "Checking a rebuild"): `gives` (one of PLUGIN), the `reason`, and what stands behind it.
    `left` seconds remain of the part's `timeout`; `row` holds the script route's result."""
    unknown = lambda reason: {'gives': 'not known', 'reason': reason}
    if row['result'] == 'ERROR': return unknown('the part could not be read')
    if left <= 0: return unknown('timeout: the script route took the whole limit of %g s' % timeout)
    cmd = [autodesk2sc.tool(), path, '--as-plugin', '-o', folder] + (['--cache', cache] if cache else [])
    run = run_limited(cmd, left)
    if ended(cmd, run): return unknown(ended(cmd, run))
    if run is None:
        if cache: mark_stuck(folder, cache, timeout, confirm)
        return unknown('timeout: no result in the %.0f s the script route left of %g s (killed)' % (left, timeout))
    if run[0] == 4: return unknown('timeout: ' + autodesk2sc._last_line(run[2])[:200])
    name = os.path.splitext(os.path.basename(path))[0]
    try: r = json.load(open(os.path.join(folder, name + '.plugin.json'), encoding='utf-8'))
    except (OSError, ValueError): return unknown(autodesk2sc._last_line(run[2], run[1])[:200])
    keys = ('gives', 'reason', 'verdict', 'differences', 'notes', 'lost_features', 'lost_that_count', 'failed_features', 'unmeasured_bodies', 'left_out', 'fillet_ways', 'stopped', 'blocked', 'not_measured', 'document')
    return {k: r[k] for k in keys if r.get(k) not in (None, [])}


def check_one(n, path, tops, out, pictures, timeout=TIMEOUT, cache=None, document=False, retry=False, confirm=False):
    """The part's row: the script route's verdict and, with `document`, what the plugin would
    give (`plugin`), both within `timeout` seconds. `retry`: the timeouts of an earlier run are
    checked again; a route with no result again is marked and not started by the runs after it
    (again_mark). The plugin's route is marked also when the script route left it no time: with
    the script route not started, a run would give it the whole limit and pay it every time.
    `confirm` (--only-timeouts): an input marked again is kept by the retries after this one
    (mark_input)."""
    start = time.time()
    mark = again_mark(cache, path, 'script')
    if mark and not retry and os.path.exists(mark): row = dict(blank(path, tops), result='TIMEOUT', differences=[again_why(mark)])
    else:
        row = check_script(n, path, tops, out, pictures, timeout, cache, confirm)
        if mark and retry and row['result'] == 'TIMEOUT': write_mark(mark, timeout, check_assembly.is_ended(row['differences'][0]))
    row['seconds'] = round(time.time() - start, 2)
    if document:
        began = time.time()
        mark = again_mark(cache, path, 'plugin')
        if mark and not retry and os.path.exists(mark):
            why = again_why(mark)
            row['plugin'] = {'gives': 'not known', 'reason': why if check_assembly.is_ended(why) else 'timeout: ' + why}
        else:
            row['plugin'] = plugin_gives(path, os.path.join(out, 'parts', '%05d' % n), row, timeout - (began - start), timeout, cache, confirm)
            if mark and retry and plugin_timed_out(row['plugin']): write_mark(mark, timeout, check_assembly.is_ended(row['plugin']['reason']))
        row['plugin']['seconds'] = round(time.time() - began, 2)
    return row


def times(rows, timeout):
    """Where the parts' time went, in one line: each part's seconds on both routes, and what the
    parts that took the whole limit of `timeout` seconds cost ('' when no row carries a time)."""
    s = sorted((r['seconds'] + (r.get('plugin') or {}).get('seconds', 0) for r in rows if 'seconds' in r), reverse=True)
    if not s or not sum(s): return ''
    top = max(1, len(s) // 100)
    limit = [t for t in s if t >= STUCK * timeout]
    return ('time per part: median %.2f s, 90 %% %.1f s, max %.0f s; %.0f s in all, %.0f %% of it in the slowest %d'
            % (s[len(s) // 2], s[len(s) // 10], s[0], sum(s), 100 * sum(s[:top]) / sum(s), top)
            + ('; the %d at the limit took %.0f s' % (len(limit), sum(limit)) if limit else ''))


def check_script(n, path, tops, out, pictures, timeout=TIMEOUT, cache=None, confirm=False):
    name = os.path.splitext(os.path.basename(path))[0]
    folder = os.path.join(out, 'parts', '%05d' % n)
    shutil.rmtree(folder, ignore_errors=True)
    row = blank(path, tops)
    cmd = [autodesk2sc.tool(), path, '-o', folder] + (['--cache', cache] if cache else [])
    run = run_limited(cmd, timeout)
    if ended(cmd, run):      # a process ended by a signal: no result, as a timeout (check_assembly.ended)
        row.update(result='TIMEOUT', differences=[ended(cmd, run)])
        return row
    if run is None:
        row.update(result='TIMEOUT', differences=['no result after %g s (killed)' % timeout])
        if cache: mark_stuck(folder, cache, timeout, confirm)
        return row
    if run[0] == 4:      # an input marked as not finishing in an earlier run
        row.update(result='TIMEOUT', differences=[autodesk2sc._last_line(run[2])[:200]])
        return row
    report_file = os.path.join(folder, name + '.report.json')
    if not os.path.exists(report_file):
        row['differences'] = [autodesk2sc._last_line(run[2], run[1])[:200]]
        return row
    r = json.load(open(report_file, encoding='utf-8'))
    ref = r.get('reference') or {}
    row.update(release=r['release']['year'], features=r.get('features', {}), losses=len(r.get('loss', [])), loss_items=r.get('loss', []),
               loss_codes=dict(collections.Counter(l['code'] for l in r.get('loss', []))),
               stored=ref.get('stored'), built=ref.get('rebuilt'), bbox_only=ref.get('bbox_only'), tolerance_mm=ref.get('tolerance_mm') or 0,
               blocked=ref.get('blocked') or [] if ref.get('kind') not in ('stored solid', 'no solid') else [], notes=ref.get('notes') or [])
    row['result'], row['differences'] = verdict(r)
    if pictures:
        step, design = os.path.join(folder, name + '.step'), os.path.join(folder, name + '.sc')
        if os.path.exists(step) and picture(step, os.path.join(folder, 'stored.png')): row['picture_stored'] = os.path.relpath(os.path.join(folder, 'stored.png'), os.path.dirname(out))
        if os.path.exists(design) and picture(design, os.path.join(folder, 'built.png')): row['picture_built'] = os.path.relpath(os.path.join(folder, 'built.png'), os.path.dirname(out))
    return row


def because(p):
    """The plugin's reason in a few words, with what its check did to the document: the features
    left out because SolidCraft could not build them (`left_out`), the fillets asked another
    way (`fillet_ways`), the features that still fail in the design it has (`failed_features`:
    only when the check ended early, `stopped`)."""
    failed, refused, ways = p.get('failed_features') or [], p.get('left_out') or [], p.get('fillet_ways') or []
    left_out = len(p.get('lost_features') or []) - len(p.get('lost_that_count') or [])       # proven not to change the solid
    count = lambda n, one: '%d %s%s' % (n, one, 's' * (n > 1))
    return (p.get('reason', '') + (', %s SolidCraft could not build left out' % count(len(refused), 'feature') if refused else '')
            + (', %s asked another way' % count(len(ways), 'fillet') if ways else '')
            + (', %s failed in the document' % count(len(failed), 'feature') if failed else '')
            + (', %s did not change the solid' % count(left_out, 'lost feature') if left_out else '')
            + (', the check ended early' if p.get('stopped') else ''))


def routes(rows):
    """The script verdict against what the plugin would give: (the cross table as a Counter of
    (verdict, gives), the parts the check calls done or equal while the plugin gives the exact
    body, the parts whose document equals the stored solid while the script does not, every
    other pair that does not say the same). Empty when the document route was not measured."""
    table, body, history, other = collections.Counter(), [], [], []
    for r in rows:
        p = r.get('plugin')
        if not p: continue
        table[(r['result'], p['gives'])] += 1
        if p['gives'] == 'not known' or r['result'] in SAME[p['gives']] or r['result'] == 'ERROR': continue
        if r['result'] == 'TIMEOUT' and p['gives'] in ('exact body', 'history unchecked'): continue      # nothing to set against it
        if p['gives'] == 'exact body' and r['result'] in ('EXACT', 'WITHIN TOLERANCE', 'IMPORT ONLY'): body.append(r)
        elif p['gives'] in ('history', 'import only') and r['result'] in ('DIFFERS', 'REBUILD FAILED', 'TIMEOUT', 'NO REFERENCE'): history.append(r)
        else: other.append(r)
    return table, body, history, other


def plugin_line(rows):
    """'plugin would give: N history, ...', or None when the document route was not measured."""
    gives = collections.Counter(r['plugin']['gives'] for r in rows if r.get('plugin'))
    late = sum(1 for r in rows if check_assembly.is_ended((r.get('plugin') or {}).get('reason', '')))
    return 'plugin would give: ' + ', '.join('%d %s' % (gives[g], g) + (' (%d of them a process ended by a signal)' % late if g == 'not known' and late else '')
                                             for g in PLUGIN if gives[g]) if gives else None


def blockers(rows):
    """(loss codes counted over the parts that are neither EXACT nor IMPORT ONLY, reasons counted over the parts without a reference)."""
    codes, reasons = collections.Counter(), collections.Counter()
    for r in rows:
        if r['result'] not in DONE: codes.update(set(r['loss_codes']))
        reasons.update(set(r['blocked']))
    return codes, reasons


# The look shared by check-report.html and out/progress.html (tools/progress.py): dark, colour only
# where it means something. Each verdict has one colour on both pages (class v-...): greens and blue
# correct, amber the exact solid without its history (an assembly with parts left out), violet not
# checked, orange wrong, red failed.
# The favicon of every page the project writes: the project's icon, docs/img/icon.svg (embedded the
# same way in batch/batch-import.sh, batch/batch-import.cmd and mapping/inventor-import-mapping.html;
# tests/test_favicon.py keeps them equal).
FAVICON = '<link rel="icon" type="image/svg+xml" href="data:image/svg+xml;base64,%s">' % base64.b64encode(
    open(os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', 'docs', 'img', 'icon.svg'), 'rb').read()).decode()

THEME = """
:root{color-scheme:dark;--bg:#0d0e10;--card:#15171a;--raise:#1c1f23;--line:#25282d;--ink:#e7e5e1;--dim:#8a8e95;--faint:#565a61;
--up:#3ddc84;--down:#f0605a;--note:#e9a23b;--accent:#3ddc84;
--exact:#3ddc84;--tol:#c5e45a;--import:#3cc2d8;--nosolid:#6b7078;--differs:#e9a23b;--noref:#a78bfa;--failed:#ef4f4f;--wrong:#f07a45}
*{box-sizing:border-box}html{scrollbar-gutter:stable;overflow-y:scroll}
body{margin:0;background:var(--bg);color:var(--ink);font:14px/1.5 Inter,system-ui,sans-serif;font-feature-settings:"tnum"}
a{color:var(--accent);text-decoration:none}a:hover{text-decoration:underline}
.v-exact{--c:var(--exact)}.v-tol{--c:var(--tol)}.v-import{--c:var(--import)}.v-nosolid{--c:var(--nosolid)}.v-differs{--c:var(--differs)}
.v-noref{--c:var(--noref)}.v-failed{--c:var(--failed)}.v-wrong{--c:var(--wrong)}
.badge{font-size:.72rem;font-weight:600;padding:2px 9px;border-radius:99px;white-space:nowrap;color:var(--c,var(--dim));background:color-mix(in srgb,var(--c,var(--dim)) 14%,transparent)}
"""
# The class of each verdict's colour (parts and assemblies).
VCLASS = {'EXACT': 'v-exact', 'WITHIN TOLERANCE': 'v-tol', 'IMPORT ONLY': 'v-import', 'NO SOLID': 'v-nosolid', 'DIFFERS': 'v-differs',
          'NO REFERENCE': 'v-noref', 'REBUILD FAILED': 'v-failed', 'TIMEOUT': 'v-failed', 'ERROR': 'v-failed',
          'ASSEMBLY EXACT': 'v-exact', 'ASSEMBLY INCOMPLETE': 'v-differs', 'ASSEMBLY DIFFERS': 'v-wrong'}
CSS = THEME + """
main{max-width:1040px;margin:0 auto;padding:28px 20px 60px}
.top{display:flex;align-items:baseline;justify-content:space-between;gap:12px}
h1{font-size:1.05rem;font-weight:650;margin:0;letter-spacing:-.01em}
h2{font-size:.78rem;font-weight:600;text-transform:uppercase;letter-spacing:.06em;color:var(--dim);margin:32px 0 6px}
h3{font-size:.85rem;font-weight:600;margin:16px 0 6px}
.back{font-size:.82rem;color:var(--dim)}.sub{color:var(--dim);font-size:.82rem;margin:4px 0 14px}
.kinds{list-style:none;margin:16px 0 0;padding:0;display:grid;gap:8px}
.kinds li{background:var(--card);border:1px solid var(--line);border-radius:10px;padding:10px 14px;font-size:.82rem;color:var(--dim)}
.kinds a{color:var(--ink);font-weight:600;margin-right:6px}
.tally{display:flex;gap:8px;flex-wrap:wrap;margin:14px 0}
.tally button{font:inherit;font-size:.78rem;text-align:left;border:1px solid var(--line);background:var(--card);color:var(--dim);border-radius:9px;padding:8px 14px;cursor:pointer;
display:grid;grid-template-columns:auto 1fr;column-gap:7px;align-items:center;transition:border-color .15s,background .15s}
.tally button::before{content:"";width:8px;height:8px;border-radius:50%;background:var(--c,var(--dim));grid-row:2}
.tally button b{font-size:1.25rem;font-weight:650;color:var(--ink);grid-column:1/3}
.tally button:hover{border-color:var(--faint)}.tally button.on{border-color:var(--c,var(--ink));background:color-mix(in srgb,var(--c,var(--dim)) 8%,var(--card))}
input{font:inherit;font-size:.85rem;width:100%;max-width:340px;padding:7px 12px;border:1px solid var(--line);border-radius:8px;background:var(--card);color:var(--ink);margin-bottom:14px;outline:none}
input:focus{border-color:var(--faint)}
.part{background:var(--card);border:1px solid var(--line);border-radius:10px;margin-bottom:6px;overflow:hidden}
.part[open]{border-color:var(--faint)}.part:target{border-color:var(--accent)}
.part summary{display:flex;gap:12px;align-items:center;padding:9px 14px;cursor:pointer;list-style:none;flex-wrap:wrap}.part summary::-webkit-details-marker{display:none}
.part summary:hover{background:var(--raise)}
.name{font-weight:500;flex:1;min-width:140px;overflow-wrap:anywhere}.name .dir{color:var(--faint);font-weight:400}
.part summary .copy{opacity:0;transition:opacity .15s}.part summary:hover .copy,.part[open] summary .copy{opacity:1}.meta{color:var(--dim);font-size:.78rem}
.plug{color:var(--dim);background:var(--raise);font-weight:500}
.body{padding:4px 14px 14px;border-top:1px solid var(--line);font-size:.85rem}.body>p{margin:8px 0}
.pics{display:grid;grid-template-columns:1fr 1fr;gap:12px;margin:14px 0}
.pics figure{margin:0}.pics img{width:100%;border:1px solid var(--line);border-radius:8px;display:block;background:#fff}.pics figcaption{font-size:.75rem;color:var(--dim);margin-top:4px}
.nopic{border:1px dashed var(--line);border-radius:8px;padding:40px 10px;text-align:center;color:var(--faint)}
table{border-collapse:collapse;width:100%;font-size:.8rem;margin:8px 0}th,td{text-align:left;padding:5px 8px;border-top:1px solid var(--line)}
th{color:var(--faint);font-weight:600;font-size:.7rem;text-transform:uppercase;letter-spacing:.05em;border:0}
tr:hover td{background:var(--raise)}td.n,th.n{text-align:right}
td.off{color:var(--down);font-weight:600}ul{margin:4px 0;padding-left:20px}li{margin:2px 0}.sev{font-size:.72rem;color:var(--faint)}
.block{background:var(--card);border:1px solid var(--line);border-radius:10px;padding:16px 18px;margin-top:14px}
.block h3{margin-top:0}
@media (max-width:600px){.pics{grid-template-columns:1fr}}
"""
JS = """
const parts=[...document.querySelectorAll('.part')],q=document.querySelector('input');let kind='';
function show(){const t=q.value.toLowerCase();parts.forEach(p=>{p.hidden=!((!kind||p.dataset.kind===kind)&&p.dataset.name.includes(t))})}
q.addEventListener('input',show);document.querySelectorAll('.tally button').forEach(b=>b.addEventListener('click',()=>{kind=kind===b.dataset.kind?'':b.dataset.kind;
document.querySelectorAll('.tally button').forEach(x=>x.classList.toggle('on',x.dataset.kind===kind&&kind));show()}));
function jump(){const p=location.hash&&document.getElementById(location.hash.slice(1));if(p){p.open=true;p.scrollIntoView()}}
addEventListener('hashchange',jump);jump();
"""


def copy_button(path):
    """A button that copies the part's full path (to paste into File > Open); COPY_JS does the copying."""
    return '<button class="copy" data-path="%s">Copy path</button>' % html.escape(os.path.abspath(path))


# Copies a button's data-path to the clipboard (with a fallback where the Clipboard API is refused).
COPY_JS = """document.addEventListener('click',ev=>{const b=ev.target.closest('button.copy');if(!b)return;ev.preventDefault();
const t=b.dataset.path,done=()=>{b.textContent='Copied ✓';setTimeout(()=>b.textContent='Copy path',1500)};
const old=()=>{const a=document.createElement('textarea');a.value=t;document.body.append(a);a.select();document.execCommand('copy');a.remove();done()};
navigator.clipboard?navigator.clipboard.writeText(t).then(done,old):old()});"""
COPY_CSS = "button.copy{font:inherit;font-size:.72rem;border:1px solid var(--line);background:var(--raise);color:var(--dim);border-radius:6px;padding:1px 9px;margin-left:8px;cursor:pointer;white-space:nowrap;transition:color .15s,border-color .15s}button.copy:hover{color:var(--ink);border-color:var(--faint)}"


def progress_page(top):
    """Rewrite out/progress.html with tools/progress.py as it is now (a process of its own, so that a
    change to the page shows during a long run, not only in the next one). Not waited for: the
    page takes seconds, and the run's workers would stand still for them."""
    try:
        subprocess.Popen([sys.executable, os.path.join(ROOT, 'tools', 'progress.py'), '--out', top], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    except OSError:
        pass


def anchor(part):
    """The id of a part's entry in check-report.html (tools/progress.py links to it)."""
    return 'p' + hashlib.sha1(part.encode('utf-8')).hexdigest()[:10]


def page(rows, codes, reasons, others=()):
    """The report's page: a summary line per kind at the top (the parts', then `others`: (title,
    summary, anchor) of the other kinds of this run), then the section of the parts."""
    e = html.escape
    tally = collections.Counter(r['result'] for r in rows)
    out = ['<!doctype html><html lang="en"><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">',
           '<meta name="color-scheme" content="dark">' + FAVICON + '<title>Import check</title><style>%s</style><main><div class="top"><h1>Import check</h1><a class="back" href="progress.html">← Progress</a></div>' % (CSS + COPY_CSS),
           '<ul class="kinds">%s</ul>' % ''.join('<li><a href="#%s"><b>%s</b></a>: %s</li>' % (e(a), e(t), e(line)) for t, line, a in
                                                 [(KIND['parts']['title'], '%d parts: ' % len(rows) + check_assembly.counts(rows, VERDICTS), 'parts')] + list(others)),
           '<h2 id="parts">%s</h2>' % e(KIND['parts']['title']),
           '<p class="sub">%d Inventor parts rebuilt in SolidCraft and compared with the solid stored in each part. '
           'Without a reference only the bounding box of the stored vertices is compared (bbox only), which does not show that a part is correct.</p><div class="tally">' % len(rows)]
    out += ['<button class="%s" data-kind="%s"><b>%d</b>%s</button>' % (VCLASS[v], e(v), tally[v], e(v.capitalize())) for v in VERDICTS if tally[v] or v in ('EXACT', 'WITHIN TOLERANCE', 'DIFFERS', 'NO REFERENCE')]
    out.append('</div>')
    if plugin_line(rows): out.append('<p class="sub">%s (the design document as the plugin writes it, a second measurement beside the verdicts)</p>' % e(plugin_line(rows).capitalize()))
    out.append('<input type="search" placeholder="Filter by part name" aria-label="Filter by part name">')
    def num(v, digits=2): return '' if v is None else '{:,.{}f}'.format(v, digits)
    for r in sorted(rows, key=lambda r: (VERDICTS.index(r['result']), r['part'])):
        k = VCLASS[r['result']]; w, g = r.get('stored') or {}, r.get('built') or {}
        out.append('<details class="part" id="%s" data-kind="%s" data-name="%s"%s><summary><span class="name">%s</span>%s<span class="meta">Inventor %s · %d losses</span>%s<span class="badge %s">%s</span></summary><div class="body">'
                   % (anchor(r['part']), e(r['result']), e(r['part'].lower()), ' open' if r['result'] in ('DIFFERS', 'REBUILD FAILED', 'TIMEOUT', 'ERROR') and len(rows) < 12 else '',
                      '<span class="dir">%s</span>%s' % (e(os.path.dirname(r['part']) + '/') if os.path.dirname(r['part']) else '', e(os.path.basename(r['part']))), copy_button(r['file']), r['release'], r['losses'],
                      '<span class="badge plug">plugin: %s</span>' % e(r['plugin']['gives']) if r.get('plugin') else '', k, e(r['result'].capitalize())))
        if r.get('plugin'):
            p = r['plugin']
            out.append('<p class="meta">The plugin would give: %s (%s)%s</p>' % (e(p['gives']), e(because(p)), e(': ' + '; '.join(p['differences'] + p.get('notes', [])) if p.get('differences') else '')))
        if r.get('tolerance_mm'): out.append('<p class="meta">The stored solid may be up to %s mm off the true part (approximated faces or tolerant edges)%s.</p>'
                                             % (e('%.4g' % r['tolerance_mm']), '; these numbers are within the limits widened by it' if r['result'] == 'WITHIN TOLERANCE' else ''))
        if r['differences']: out.append('<p>%s</p>' % e('; '.join(r['differences'])))
        if r.get('notes'): out.append('<p class="meta">%s</p>' % e('; '.join(r['notes'])))
        if r['result'] == 'NO REFERENCE' and r.get('bbox_only'): out.append('<p class="meta">%s (weak)</p>' % e(r['bbox_only']))
        if r.get('picture_stored') or r.get('picture_built'):
            out.append('<div class="pics">')
            for key, cap in (('picture_stored', 'Stored in the part'), ('picture_built', 'Rebuilt in SolidCraft')):
                out.append('<figure>%s<figcaption>%s</figcaption></figure>' % ('<img loading="lazy" src="%s" alt="%s">' % (e(r[key]), e(cap)) if r.get(key) else '<div class="nopic">no picture</div>', cap))
            out.append('</div>')
        if w:
            out.append('<table><tr><th></th><th class="n">Stored</th><th class="n">Rebuilt</th></tr>')
            for name, key, dg in (('Bodies', 'bodies', 0), ('Volume mm³', 'volume', 2), ('Surface mm²', 'area', 2), ('Faces', 'faces', 0)):
                a, b = w.get(key), g.get(key)
                off = b is None or abs(a - b) > (1e-5 * max(abs(a), 1) if key in ('volume', 'area') else 0)
                out.append('<tr><td>%s</td><td class="n">%s</td><td class="n%s">%s</td></tr>' % (name, num(a, dg), ' off' if off and key != 'faces' else '', num(b, dg) or '—'))
            out.append('</table>')
        if r.get('loss_items'):
            out.append('<h3>Not carried over</h3><ul>')
            grouped = collections.Counter((l['severity'], l['subject'], l['message']) for l in r['loss_items'])
            out += ['<li><span class="sev">%s</span> <b>%s</b>: %s%s</li>' % (e(s), e(sub), e(m), ' (×%d)' % c if c > 1 else '') for (s, sub, m), c in grouped.items()]
            out.append('</ul>')
        out.append('</div></details>')
    for title, head, counter in (('What blocks the most parts', 'Kind of loss', codes), ('What blocks the reference', 'What the stored-solid reader cannot carry over', reasons)):
        if counter:
            out.append('<div class="block"><h3>%s</h3><table><tr><th>%s</th><th class="n">Parts</th></tr>' % (title, head))
            out += ['<tr><td>%s</td><td class="n">%d</td></tr>' % (e(c), n) for c, n in counter.most_common(20)]
            out.append('</table></div>')
    table, body, history, other = routes(rows)
    if table:
        cols = [g for g in PLUGIN if any(table[(v, g)] for v in VERDICTS)]
        out.append('<div class="block"><h3>Script verdict and what the plugin would give</h3><table><tr><th>Script verdict</th>%s</tr>' % ''.join('<th class="n">%s</th>' % e(g) for g in cols))
        out += ['<tr><td>%s</td>%s</tr>' % (e(v), ''.join('<td class="n">%s</td>' % (table[(v, g)] or '') for g in cols)) for v in VERDICTS if any(table[(v, g)] for g in cols)]
        out.append('</table><h3>Routes disagree</h3>')
        for title, found in (('The check calls the part equal, the plugin would give the exact body', body), ('The document equals the stored solid, the script does not', history), ('Other pairs', other)):
            if found:
                out.append('<p>%s (%d):</p><ul>' % (title, len(found)))
                out += ['<li><b>%s</b>: %s, plugin %s (%s)</li>' % (e(r['part']), e(r['result']), e(r['plugin']['gives']), e(because(r['plugin']))) for r in sorted(found, key=lambda r: r['part'])]
                out.append('</ul>')
        if not (body or history or other): out.append('<p>On no part.</p>')
        out.append('</div>')
    out.append('</main><script>%s%s</script></html>' % (JS, COPY_JS))
    return '\n'.join(out)


def markdown(rows, codes, reasons, others=(), timeout=TIMEOUT):
    """The report's lines: the parts' summary at the top, beside it the summary lines of the other
    kinds of this run (`others`; never added to the parts'), then the section of the parts."""
    took = times(rows, timeout)
    lines = ['# Import check', '', '%s: %d parts: ' % (KIND['parts']['title'], len(rows)) + check_assembly.counts(rows, VERDICTS), '',
             ] + ([plugin_line(rows) + ' (the design document as the plugin writes it; a second measurement, no verdict)', ''] if plugin_line(rows) else []) + [
             line for o in others for line in (o, '')] + ['## ' + KIND['parts']['title'], '',
             'EXACT: equals the stored solid. WITHIN TOLERANCE: equals it only within the limits widened by its tolerance '
             '(faces stored as approximations), never exact. IMPORT ONLY: equals it, but no feature was rebuilt: the body is '
             'brought in whole by a feature of the part (imported or derived), never exact. NO REFERENCE: the stored solid cannot be carried over yet; '
             'only the bounding box of its vertices is compared (bbox only, weak). NO SOLID: the file holds no solid body and the history builds none; '
             'nothing is compared, never exact.', ''] + ([took[0].upper() + took[1:] + ' (both routes, limit %g s).' % timeout, ''] if took else []) + [
             '| Release | Parts | ' + ' | '.join(VERDICTS) + ' |', '|---' * (len(VERDICTS) + 2) + '|']
    by = collections.defaultdict(list)
    for r in rows: by[r['release']].append(r)
    for y in sorted(by, key=str):
        c = collections.Counter(r['result'] for r in by[y])
        lines.append('| %s | %d | ' % (y, len(by[y])) + ' | '.join(str(c[v]) for v in VERDICTS) + ' |')
    table, body, history, other = routes(rows)
    if table:
        cols = [g for g in PLUGIN if any(table[(v, g)] for v in VERDICTS)]
        lines += ['', '### Script verdict and what the plugin would give', '',
                  'Rows: the verdict of the command script (with its retries). Columns: what the plugin, which writes the design document and has no retries, would hand the user.', '',
                  '| Script verdict | ' + ' | '.join(cols) + ' |', '|---' * (len(cols) + 1) + '|']
        lines += ['| %s | ' % v + ' | '.join(str(table[(v, g)] or '') for g in cols) + ' |' for v in VERDICTS if any(table[(v, g)] for g in cols)]
        lines += ['', 'Routes disagree on %d parts: %d the check calls equal while the plugin would give the exact body, %d whose document equals the stored solid while the script does not, %d other (named below, before the parts).'
                  % (len(body) + len(history) + len(other), len(body), len(history), len(other))]
    lines += ['', '### What blocks the most parts', '', 'Loss codes by number of parts that are neither EXACT nor IMPORT ONLY they appear in:', '']
    lines += ['- `%s`: %d' % kv for kv in codes.most_common(20)]
    lines += ['', '### What blocks the reference', '', 'Why the stored solid cannot be carried over, by number of parts:', '']
    lines += ['- `%s`: %d' % kv for kv in reasons.most_common(20)]
    fails = collections.Counter(r['differences'][0][:120] for r in rows if r['result'] in ('REBUILD FAILED', 'TIMEOUT', 'ERROR') and r['differences'])
    if fails:
        lines += ['', '### Most common failures', '', '| Parts | Message |', '|---|---|'] + ['| %d | %s |' % (n, m.replace('|', '/')) for m, n in fails.most_common(20)]
    feats = collections.Counter()
    for r in rows: feats.update(r['features'])
    lines += ['', '### Features seen', '', ', '.join('%s: %d' % kv for kv in feats.most_common()), '',
              ]
    if table:
        lines += ['### Routes disagree', '']
        for title, found in (('The check calls the part equal, the plugin would give the exact body', body), ('The document equals the stored solid, the script does not', history), ('Other pairs', other)):
            lines += ['%s (%d):' % (title, len(found)), '']
            lines += ['- `%s`: %s, plugin %s (%s%s)' % (r['part'], r['result'], r['plugin']['gives'], because(r['plugin']), ': ' + '; '.join(r['plugin']['differences'])[:200] if r['plugin'].get('differences') else '')
                      for r in sorted(found, key=lambda r: r['part'])] + ['']
    gives = lambda r: ' %s (%s) |' % (r['plugin']['gives'], because(r['plugin']).replace('|', '/')[:120]) if table else ''
    lines += ['### Every part', '', '| Part | Release | Result | Differences or reasons | Losses |' + (' Plugin gives |' if table else ''), '|---|---|---|---|---|' + ('---|' if table else '')]
    lines += ['| %s | %s | %s | %s | %d |' % (r['part'].replace('|', '/'), r['release'], r['result'], '; '.join(r['differences'] + r.get('notes', [])).replace('|', '/')[:300], r['losses']) + gives(r)
              for r in sorted(rows, key=lambda r: (VERDICTS.index(r['result']), r['part']))]
    return lines


def take_lock(top, what):
    """Hold top/check.lock for the life of this process; exit if another run holds it."""
    os.makedirs(top, exist_ok=True)
    f = open(os.path.join(top, 'check.lock'), 'a+', encoding='utf-8')
    try:
        fcntl.flock(f, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except BlockingIOError:
        f.seek(0); held = f.read().strip() or 'unknown'
        sys.exit('another check is running on %s (%s); wait for it, or give this run its own --out DIR' % (top, held))
    f.seek(0); f.truncate(); f.write(what); f.flush()
    return f      # keep it open: closing it releases the lock


def in_percent(path, percent, seed='1'):
    """Whether the file belongs to the PERCENT sample of SEED. Each file is judged alone, by its
    path below the project, so the same files are taken every time, a larger percentage holds
    every file of a smaller one, and files added to the corpus do not move the others."""
    rel = os.path.relpath(os.path.abspath(path), ROOT).replace(os.sep, '/')
    number = int.from_bytes(hashlib.sha256((seed + '\n' + rel).encode('utf-8')).digest()[:8], 'big')
    return number < percent / 100 * 2 ** 64


def main(argv):
    args, opt = list(argv), {'sample': 0, 'jobs': 6, 'timeout': TIMEOUT}
    for flag, kind in (('--sample', int), ('--jobs', int), ('--timeout', float), ('--assembly-sample', int), ('--percent', float), ('--seed', str)):
        if flag in args:
            k = args.index(flag); opt[flag[2:]] = kind(args[k + 1]); del args[k:k + 2]
    top = os.path.join(ROOT, 'out')
    if '--out' in args:
        k = args.index('--out'); top = os.path.abspath(args[k + 1]); del args[k:k + 2]
    pictures = None
    for flag, value in (('--pictures', True), ('--no-pictures', False)):
        if flag in args: args.remove(flag); pictures = value
    no_cache, retry, document, only = '--no-cache' in args, '--retry-timeouts' in args, '--no-document' not in args, '--only-timeouts' in args
    no_asm, only_asm, keep_asm = '--no-assemblies' in args, '--only-assemblies' in args, '--keep-assemblies' in args
    opt['plugin'] = 'history' if '--plugin-history' in args else '--plugin' in args
    opt['recheck'], opt['retry'], opt['confirm'] = '--recheck' in args, '--retry-timeouts' in args or '--only-timeouts' in args, only
    args = [a for a in args if a not in ('--no-cache', '--retry-timeouts', '--no-document', '--only-timeouts', '--no-assemblies', '--only-assemblies', '--keep-assemblies', '--plugin', '--plugin-history', '--recheck')]
    if any(a.startswith('-') for a in args): sys.exit(__doc__)
    tops = args or [os.path.join(ROOT, 'tests', 'fixtures')]
    asm = [] if no_asm else sorted(set(check_assembly.assemblies(tops)))
    percent = opt.get('percent')
    if percent is not None and not 0 < percent <= 100: sys.exit('--percent takes a number above 0, up to 100')
    if percent is not None and percent < 100: asm = [a for a in asm if in_percent(a, percent, opt.get('seed', '1'))]
    opt['assembly-sampled'] = bool(opt.get('assembly-sample') and opt['assembly-sample'] < len(asm))
    if percent is not None and percent < 100: opt['assembly-sampled'] = True
    elif opt['assembly-sampled']:
        asm = sorted(random.Random(1).sample(asm, opt['assembly-sample']))      # the same assemblies every time
    if only_asm:
        if not asm: sys.exit('no .iam found in ' + ', '.join(tops))
        return assemblies_only(asm, tops, top, opt, no_cache, retry or only, keep_asm, only, only and not retry)
    paths = sorted(set(parts(tops)))
    sampled = bool(opt['sample'] and opt['sample'] < len(paths))
    if percent is not None and percent < 100:
        paths, sampled = [q for q in paths if in_percent(q, percent, opt.get('seed', '1'))], True
    elif sampled:
        paths = sorted(random.Random(1).sample(paths, opt['sample']))      # the same parts every time
    if not paths: sys.exit('no .ipt found in ' + ', '.join(tops))
    if pictures is None: pictures = len(paths) <= PICTURES_UP_TO
    held = take_lock(top, 'pid %d, %d parts, %d assemblies, started %s' % (os.getpid(), len(paths), len(asm), datetime.datetime.now().isoformat(timespec='seconds')))
    out = os.path.join(top, 'check'); os.makedirs(out, exist_ok=True)
    base = os.path.join(top, 'check-report')
    # what tells this run's rows from another's: --only-timeouts mixes rows only of the same
    run = {'importer': importer_hash(), 'solidcraft': solidcraft_build(), 'document': document, 'timeout': opt['timeout']}
    old = last_run(base, paths, run) if only else None
    asm_old = assemblies_again(asm, top, opt) if only else None      # before any work: it exits when the rows cannot be mixed
    title = KIND['assemblies']['title']
    not_checked = ('%s: not checked in this run (--no-assemblies)' % title if no_asm
                   else '%s: none in the folders checked' % title if not asm
                   else '%s: not checked (--only-timeouts: no assembly report with its record to take them from)' % title if only and asm_old is None else None)
    if not_checked and only: asm = []
    asm_todo = len(asm_old[2]) if asm_old else len(asm)
    # the marks are cleared once, here: what the parts' phase marks holds for the assemblies' and the runs after
    kept = None if no_cache else cache_folder(opt['timeout'], retry or only, only and not retry)
    cache = None if pictures else kept
    if os.path.exists(base + '.json'): shutil.copyfile(base + '.json', base + '.prev.json')      # tools/progress.py compares with it
    log, lock = open(os.path.join(top, 'check-run.log'), 'w', encoding='utf-8'), threading.Lock()

    shown = [0.0]

    def say(line, last=False):
        with lock:
            print(line, flush=True); log.write(line + '\n'); log.flush()
            if top == os.path.join(ROOT, 'out') and (last or time.time() - shown[0] > 20):      # the progress page follows the run
                shown[0] = time.time()
                progress_page(top)
    todo = list(enumerate(paths))
    if old:      # each part keeps its number (its folder in check/parts/): the set and its order are the report's
        was = {os.path.abspath(r['file']): r for r in old[0]}
        old = [was[os.path.abspath(p)] for p in paths], old[1]
        todo = [(n, p) for n, p in todo if timed_out(old[0][n])]
    # the assemblies come after the parts: the header says how many, so that tools/progress.py reckons with them
    say('# check: %d parts%s, %s%d jobs, limit %g s, started %s' % (len(todo), ' (then %d assemblies)' % asm_todo if asm else '',
                                                                   'only the timeouts of the last report (%d parts), ' % len(paths) if old else '',
                                                                   opt['jobs'], opt['timeout'], datetime.datetime.now().isoformat(timespec='seconds')))
    answers = lambda: len(glob.glob(os.path.join(cache, '*.json')))
    before, started = answers() if cache else 0, time.time()

    def one(item):
        try: row = check_one(item[0], item[1], tops, out, pictures, opt['timeout'], cache, document, opt['retry'], opt['confirm'])
        except Exception as e: row = dict(blank(item[1], tops), differences=['%s: %s' % (type(e).__name__, str(e)[:160])])
        detail = (row['differences'] + row.get('notes', [])) or row['blocked']
        say('%-14s %-6s %s%s' % (row['result'], row['release'], row['part'], '  (' + '; '.join(detail)[:160] + ')' if detail else ''))
        return row

    with ThreadPoolExecutor(opt['jobs']) as pool:      # the work is in child processes, so threads do
        rows = list(pool.map(one, todo))
    # the parts' phase, as the assemblies' record has theirs
    run.update(started=datetime.datetime.fromtimestamp(started).isoformat(timespec='seconds'), seconds=round(time.time() - started))
    retried = ''
    if old:      # the rows of the parts run now replace theirs; the others stay as they were
        again = dict(zip((n for n, _ in todo), rows))
        rows = [again.get(n, r) for n, r in enumerate(old[0])]
        still = sum(timed_out(r) for r in again.values())
        retried = '\nretried %d parts that ran out of time: %d no longer do, %d still do' % (len(again), len(again) - still, still)
        run = dict(old[1], retries=old[1].get('retries', []) + [{'parts': len(again), 'timeout': opt['timeout'], 'still': still,
                                                                  'started': run['started'], 'seconds': run['seconds']}])
    codes, reasons = blockers(rows)
    json.dump(rows, open(base + '.json', 'w', encoding='utf-8'), indent=1)
    json.dump(dict(run, parts=len(rows), pictures=bool(pictures), sample=sampled, assemblies=len(asm)), open(base + '.run.json', 'w', encoding='utf-8'), indent=1)
    # the parts' reports now, so that they can be read while the assemblies run; written again with them after
    waiting = not_checked or '%s: %d being checked after the parts (%s)' % (title, asm_todo, KIND['assemblies']['log'])
    write_report(base, rows, codes, reasons, [waiting], [(title, waiting.split(': ', 1)[1], 'assemblies')], None, run['timeout'])
    where = os.path.relpath(base, ROOT) if top.startswith(ROOT + os.sep) else base
    asked = '\nSolidCraft was asked for %d new inputs; the other answers came from out/cache' % (answers() - before) if cache else ''
    lines = markdown(rows, codes, reasons)
    took = times(again.values() if old else rows, opt['timeout'])
    say('\n' + lines[2] + ('\n' + plugin_line(rows) if plugin_line(rows) else '') + ('\n' + took if took else '') + retried + asked + '\nreport: %s.html, %s.md' % (where, where), last=True)
    if not asm: return
    section, arows = check_assemblies(asm, tops, top, opt, kept, keep_asm, asm_old)
    write_report(base, rows, codes, reasons, kind_lines(arows), [(title, check_assembly.summary(arows), 'assemblies')], section, run['timeout'])
    print('\n' + lines[2] + '\n%s: %s' % (title, check_assembly.summary(arows)) + '\nreport: %s.html, %s.md (a section per kind)' % (where, where))


def kind_lines(arows):
    """The assemblies' summary lines at the top of check-report.md, each named by its kind."""
    title = KIND['assemblies']['title']
    return ['%s: %s' % (title, check_assembly.summary(arows))] + (['%s, %s' % (title, check_assembly.plugin_summary(arows))] if check_assembly.plugin_summary(arows) else [])


def write_report(base, rows, codes, reasons, others_md, others_html, section, timeout=TIMEOUT):
    """check-report.md and .html: the summary of each kind at the top, the parts' section, then the
    assemblies' (`section`: their Markdown lines and HTML, or None). `timeout`: the limit the
    parts were given."""
    open(base + '.md', 'w', encoding='utf-8').write('\n'.join(markdown(rows, codes, reasons, others_md, timeout) + (section[0] if section else [])) + '\n')
    open(base + '.html', 'w', encoding='utf-8').write(page(rows, codes, reasons, others_html).replace('</main>', (section[1] if section else '') + '</main>', 1))


def assemblies_again(asm, top, opt):
    """--only-timeouts: (the rows of the last assemblies' report in the order of `asm`, its record,
    the numbers of the assemblies that ran out of time); None when there is no such report with
    its record (the assemblies are not checked then); exits when its rows cannot be mixed with new
    ones (as last_run for the parts)."""
    base = os.path.join(top, KIND['assemblies']['report'])
    if not asm or not (os.path.exists(base + '.json') and os.path.exists(base + '.run.json')): return None
    rows, was = last_run(base, asm, {'importer': importer_hash(), 'solidcraft': solidcraft_build(), 'plugin': opt['plugin']}, ASSEMBLIES_RUN, 'assemblies')
    by = {os.path.abspath(r['file']): r for r in rows}
    rows = [by[os.path.abspath(p)] for p in asm]
    return rows, was, [n for n, r in enumerate(rows) if assembly_timed_out(r)]


def check_assemblies(asm, tops, top, opt, cache, keep, old=None):
    """Checks the assemblies `asm` (tools/check_assembly.py) and writes check-assemblies.md, .html,
    .json and .run.json in `top`: ((the Markdown section, the HTML section) for check-report, the
    rows). `old` (assemblies_again): only those that ran out of time are checked again, the other
    rows stay as they were."""
    out = os.path.join(top, 'check')
    base = os.path.join(top, KIND['assemblies']['report'])
    if os.path.exists(base + '.json'): shutil.copyfile(base + '.json', base + '.prev.json')      # tools/progress.py compares with it
    log = open(os.path.join(top, KIND['assemblies']['log']), 'w', encoding='utf-8')     # not check-run.log: tools/progress.py reads each kind's log apart
    numbers = old[2] if old else list(range(len(asm)))
    started, shown = time.time(), [0.0]

    def tell(line, last=False):
        print(line, flush=True); log.write(line + '\n'); log.flush()
        if top == os.path.join(ROOT, 'out') and (last or time.time() - shown[0] > 20):      # the progress page follows the run
            shown[0] = time.time()
            progress_page(top)
    tell('# assemblies: %d, %s%d jobs, limit %g s, started %s' % (len(numbers), 'only the timeouts of the last report (%d assemblies), ' % len(asm) if old else '',
                                                                 opt['jobs'], opt['timeout'], datetime.datetime.now().isoformat(timespec='seconds')))
    rows, new, work = check_assembly.run_all([asm[n] for n in numbers], tops, out, opt['jobs'], opt['timeout'], os.path.join(cache, 'assemblies') if cache else None,
                                             tell, keep, opt.get('plugin', False), numbers, opt.get('recheck', False), opt.get('retry', False), opt.get('confirm', False))
    record = {'importer': importer_hash(), 'solidcraft': solidcraft_build(), 'plugin': opt.get('plugin', False), 'timeout': opt['timeout'],
              'started': datetime.datetime.fromtimestamp(started).isoformat(timespec='seconds'), 'seconds': round(time.time() - started), 'work': work}
    where = check_assembly.work_line(work, opt['jobs'], record['seconds'])
    retried = ''
    if old:
        again = dict(zip(numbers, rows))
        rows = [again.get(n, r) for n, r in enumerate(old[0])]
        still = sum(assembly_timed_out(r) for r in again.values())
        retried = '\nretried %d assemblies that ran out of time: %d no longer do, %d still do' % (len(again), len(again) - still, still)
        record = dict(old[1], retries=old[1].get('retries', []) + [{'assemblies': len(again), 'timeout': opt['timeout'], 'still': still,
                                                                    'started': record['started'], 'seconds': record['seconds']}])
    md, section = check_assembly.markdown(rows, opt['timeout']), check_assembly.page(rows, opt['timeout'])
    open(base + '.md', 'w', encoding='utf-8').write('# Assembly check\n\n' + '\n'.join(md[2:]) + '\n')
    json.dump(rows, open(base + '.json', 'w', encoding='utf-8'), indent=1)
    json.dump(dict(record, assemblies=len(rows), sample=opt.get('assembly-sampled', False)), open(base + '.run.json', 'w', encoding='utf-8'), indent=1)
    open(base + '.html', 'w', encoding='utf-8').write('<!doctype html><html lang="en"><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">'
                                                      '%s<title>Assembly check</title><style>%s</style><main>%s</main></html>' % (FAVICON, CSS, section))
    tell('\n' + KIND['assemblies']['title'] + ': ' + check_assembly.summary(rows) + ('\n' + check_assembly.plugin_summary(rows) if check_assembly.plugin_summary(rows) else '') + '\n' + check_assembly.times(rows)
         + retried + ('\nSolidCraft was asked for %d new part measures' % new if cache else '') + ('\n' + where if where else '') + '\nreport: %s.html, %s.md' % (base, base), last=True)
    return ([''] + md, section), rows


def assemblies_only(asm, tops, top, opt, no_cache, retry, keep, only=False, keep_parts=False):
    """--only-assemblies: the assemblies' check alone; the parts' reports stay as they are."""
    held = take_lock(top, 'pid %d, %d assemblies, started %s' % (os.getpid(), len(asm), datetime.datetime.now().isoformat(timespec='seconds')))
    old = assemblies_again(asm, top, opt) if only else None
    if only and old is None: sys.exit('--only-timeouts needs the last assemblies\' report and its record (check-assemblies.run.json); run the whole set')
    check_assemblies(asm, tops, top, opt, None if no_cache else cache_folder(opt['timeout'], retry, keep_parts), keep, old)


if __name__ == '__main__':
    main(sys.argv[1:])
