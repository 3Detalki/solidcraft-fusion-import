#!/usr/bin/env python3
"""The check of an assembly's design (docs/inventor/MAPPING.md "Assemblies: the design", "Checking an
assembly"), used by tools/check.py for every .iam it is given.

For each assembly `autodesk2sc X.iam -o DIR --root SET --no-run` writes the design, a STEP file per
part placed and the report, whose `instances` name every body placement with its composed
placement. When SolidCraft does not open that design, it is written once more with
`--check-only`: the importer opens it, leaves out the parts whose solids SolidCraft does not
import and names them (`part-solid-refused`), and that design is checked. The reference of each placement is the part's stored solid as SolidCraft measures
the part's STEP file alone (once per STEP text: the answers are kept in the check's cache); at
its placement the body must keep its volume and area and have its centre of mass at R·c + t.
The design is opened once (`solidcraft-cli run SCRIPT --in NAME.document.json --results`) and
measured body by body: the bodies of parts whose own measure is cheap, as many as fit into the
assembly's time (measuring is SolidCraft's mass integration, once per placed body, and a single
spring can take minutes: WORKING-NOTES "Assemblies"); the other placements are checked from the
document's transforms composed down the tree ("placement only"). Every body of the design is
counted (names only, nothing measured). The bounding box of a turned body is compared as "bbox
only": equal when the turn maps axes onto axes, else the body must lie in the moved box of the
part's box.

  ASSEMBLY EXACT       every occurrence of the file is placed (suppressed ones are not placed,
                       as Inventor shows them, nor the bead occurrence of a weldment without
                       beads, which stands for nothing) and every body is where it is expected
  ASSEMBLY INCOMPLETE  what is placed is right, but occurrences are left out (counted by reason:
                       file not found, no solid that can be carried over, no placement, ...)
  ASSEMBLY DIFFERS     a body is not where it is expected, has another volume or area, is
                       missing or extra, or SolidCraft did not open the design
  NO REFERENCE         nothing could be compared (nothing placed, or no part measured)
  TIMEOUT              no result: the assembly took longer than the limit (its processes were
                       killed), or a process of it was ended by a signal (the kernel's at the
                       run's memory cap); the summary counts these apart
  ERROR                the assembly could not be read

What is not imported yet (constraints, assembly features, the parts' history) is a loss code of
the report, not a verdict.

With `plugin` (tools/check.py --plugin) each assembly is also imported as the plugin does it
(`autodesk2sc X.iam --as-plugin`: only the files below the assembly's folder,
checked by the plugin's own code) and that design is checked the same way: the row's
`plugin` holds what the plugin would give (the same verdicts, the occurrences left out by
reason). It changes no verdict of the first route. The parts are their stored solids there
(`--exact-only`, the plugin's option `content` set to `exact`), as on the first route. With
`plugin` = 'history' (tools/check.py --plugin-history, for a sample) they are what the plugin's
default gives: each part with its feature history when that gives its stored solid, else as
that solid. The check is the same, each placed body against its part's stored solid moved by
its placement; a body built by a history has SolidCraft's name (`Body1`, ...), not its part's,
and is found by where it stands. The row's `plugin.histories` counts the parts with their
history and those without by reason."""
import collections, hashlib, json, math, os, shutil, signal, subprocess, sys, threading, time
from pathlib import Path
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.dirname(HERE)); sys.path.insert(0, HERE)
import autodesk2sc
import assembly_refs

VERDICTS = ['ASSEMBLY EXACT', 'ASSEMBLY INCOMPLETE', 'ASSEMBLY DIFFERS', 'NO REFERENCE', 'TIMEOUT', 'ERROR']
NOT_INCOMPLETE = ('occurrence-suppressed',)      # left out as Inventor shows it
REL, COM_MM, BOX_MM = 1e-6, 1e-3, 1e-3           # volume and area relative; centre and box in mm
# Of the box diagonal of a body with spline faces: what its box may be off beyond BOX_MM. SolidCraft's
# box of such a body can stop short of it, differently where the body stands (WORKING-NOTES: 1.5e-5
# of the diagonal seen); an error of orientation that the centre of mass does not show turns the body
# about that centre and moves the box by a share of its size
BOX_SPLINE = 1e-4
MEASURE_SHARE = 0.5      # of the time left after opening, at most this much is spent measuring placed bodies
OPEN_S_PER_MB = 4        # opening a design takes 1 to 3.6 s per MB of document (corpus sample, 0.46.2)
STARTUP_S = 0.4          # of a part's measure alone, what is not measuring (starting, reading the STEP)
PARALLEL = 2             # SolidCraft measures the bodies of one call side by side (about 6 at once seen)
STUCK = 0.8              # as tools/check.py: an input that ran this share of the limit is not tried again
WORK = (('open', 'SolidCraft opened %d designs'), ('measure', 'measured %d parts alone'), ('write', 'the importer wrote %d designs (--no-run)'),
        ('prove', 'wrote and opened %d (--check-only)'), ('plugin', 'wrote %d as the plugin (--as-plugin)'))


def assemblies(tops):
    """Every .iam under `tops` (a file is taken as it is), folders named OldVersions skipped."""
    for top in tops:
        if os.path.isfile(top):
            if top.lower().endswith('.iam'): yield os.path.abspath(top)
            continue
        for d, dirs, fs in os.walk(top):
            dirs[:] = sorted(x for x in dirs if x.lower() != 'oldversions' and x != '.git')
            yield from (os.path.abspath(os.path.join(d, f)) for f in sorted(fs) if f.lower().endswith('.iam'))


def set_root(path, tops):
    """(the root the assembly's files are looked for in, the set's name): the first folder below
    the given folder (two below `github`), as tools/assembly_refs.py lays the corpus out."""
    for top in tops:
        if os.path.isdir(top) and path.startswith(os.path.abspath(top) + os.sep):
            root = assembly_refs.set_of(Path(os.path.abspath(top)), Path(path))
            return str(root), assembly_refs.group(Path(os.path.abspath(top)), root)
    return os.path.dirname(path), os.path.basename(os.path.dirname(path))


class Clock:
    """The assembly's time: wall time from its start, without the time it only waited for one of
    the check's process slots."""
    def __init__(self, limit):
        self.limit, self.start, self.paused, self.since, self.active, self.lock = limit, time.time(), 0.0, None, 0, threading.Lock()

    def used(self):
        with self.lock:
            idle = time.time() - self.since if self.active == 0 and self.since else 0
            return time.time() - self.start - self.paused - idle

    def left(self): return self.limit - self.used()

    def enter(self):
        with self.lock:
            if self.active == 0 and self.since: self.paused += time.time() - self.since
            self.since = None; self.active += 1

    def leave(self):
        with self.lock:
            self.active -= 1
            if self.active == 0: self.since = time.time()

    def wait(self):
        """Waiting for a slot: paused while none of the assembly's work runs."""
        with self.lock:
            if self.active == 0 and self.since is None: self.since = time.time()


def load(path):
    with open(path, encoding='utf-8') as f: return json.load(f)


def read(path):
    with open(path, 'rb') as f: return f.read()


class OutOfTime(Exception):
    pass


class Ended(OutOfTime):
    """No result because a process was ended by a signal: a TIMEOUT in words of its own (ended())."""


ENDED = 5      # autodesk2sc's exit status when a solidcraft-cli it started was ended by a signal
OOM = ' (out of memory at the run\'s cap?)'


def ended(cmd, returncode, stderr):
    """Why the run of `cmd` gave no result when a process of it was ended by a signal (the kernel's
    at the run's memory cap, a kill: a negative return code, or autodesk2sc's ENDED), else None.
    Such a run says nothing about the file: it takes the route of a TIMEOUT, is never kept, and
    the timeout pass asks it again (docs/inventor/MAPPING.md "Checking an assembly")."""
    if returncode is not None and returncode < 0:
        who = 'SolidCraft\'s' if cmd[0] == autodesk2sc.CLI else 'the importer\'s'
        return 'no result: %s process was ended by signal %d%s' % (who, -returncode, OOM if returncode == -signal.SIGKILL else '')
    if returncode == ENDED and cmd[0] != autodesk2sc.CLI:
        line = autodesk2sc._last_line(stderr)
        return line if is_ended(line) else 'no result: SolidCraft\'s process was ended by a signal'
    return None


def is_ended(text):
    """Whether a row's reason is that of a run ended by a signal (ended(), ENDED_AGAIN)."""
    return text.startswith('no result: ') and ' was ended by ' in text


def counts(rows, verdicts, field='differences'):
    """'N VERDICT, ...' of `rows`; the TIMEOUT count says how many of it were ended by a signal."""
    tally = collections.Counter(r['result'] for r in rows)
    late = sum(1 for r in rows if r['result'] == 'TIMEOUT' and any(is_ended(w) for w in r.get(field) or ()))
    return ', '.join('%d %s' % (tally[v], v) + (' (%d of them a process ended by a signal, %d out of time)' % (late, tally[v] - late)
                                                if v == 'TIMEOUT' and late else '') for v in verdicts if tally[v])


class Checker:
    """Checks assemblies side by side: at most `jobs` processes at once over all of them; a part
    measured for one assembly is measured once for all."""
    def __init__(self, jobs, timeout, cache=None, keep=False, plugin=False, recheck=False, retry=False, confirm=False):
        self.slots, self.timeout, self.cache, self.keep, self.plugin = threading.BoundedSemaphore(jobs), timeout, cache, keep, plugin
        self.lock, self.measuring = threading.Lock(), {}
        self.new_parts = 0
        # `recheck`: every design opened by the check itself, none of the importer's replies taken
        self.recheck, self.build = recheck, solidcraft_build()
        # `retry` (--only-timeouts): an assembly that runs out of time again is marked as not finishing
        # `confirm` (--only-timeouts): an input marked again is kept by the retries after this one
        self.retry, self.confirm = retry, confirm
        # the importer's replies taken for the check's first opening, and why not when they were offered
        self.shared, self.not_shared, self.not_shared_at = 0, collections.Counter(), collections.defaultdict(list)
        # where the run's time goes: per kind of work, the processes started, the seconds they ran
        # in their slots, the CPU seconds they and the processes they waited for used, and the
        # answers taken from the cache instead
        self.work = {k: {'calls': 0, 'seconds': 0.0, 'cpu': 0.0, 'kept': 0} for k, _ in WORK}
        if cache: os.makedirs(cache, exist_ok=True)

    def run(self, cmd, clock, limit=None, kind='write'):
        """((returncode, stdout, stderr) of `cmd` in a slot, or None when it ran out of the
        assembly's time (the process group is killed); the seconds it ran). Raises Ended when a
        process was ended by a signal (ended()): no answer to keep. The wait for the slot
        is no part of those seconds: they are what is kept as the input's time and what marks an
        input as not finishing."""
        clock.wait()
        self.slots.acquire()
        clock.enter()
        started, cpu = None, 0.0
        try:
            left = clock.left() if limit is None else min(limit, clock.left())
            if left <= 0: return None, 0.0
            started = time.time()
            proc = subprocess.Popen(cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE, start_new_session=True)
            texts = [b'', b'']
            readers = [threading.Thread(target=lambda i, f: texts.__setitem__(i, f.read()), args=(i, f)) for i, f in enumerate((proc.stdout, proc.stderr))]
            for t in readers: t.start()
            killed = []

            def kill():
                killed.append(True)
                try: os.killpg(proc.pid, signal.SIGKILL)
                except ProcessLookupError: pass
            timer = threading.Timer(left, kill); timer.start()
            # waited for here, not by communicate: the CPU seconds of the process and of those it waited for
            _, status, use = os.wait4(proc.pid, 0)
            timer.cancel()
            proc.returncode, cpu = os.waitstatus_to_exitcode(status), use.ru_utime + use.ru_stime
            if proc.returncode < 0 and not killed:      # what it started may still hold the pipes
                try: os.killpg(proc.pid, signal.SIGKILL)
                except ProcessLookupError: pass
            for t in readers: t.join()
            proc.stdout.close(); proc.stderr.close()
            if killed: return None, time.time() - started
            text = lambda b: b.decode('utf-8', errors='replace')
            why = ended(cmd, proc.returncode, text(texts[1]))
            if why: raise Ended(why)
            return (proc.returncode, text(texts[0]), text(texts[1])), time.time() - started
        finally:
            if started is not None:
                with self.lock: w = self.work[kind]; w['calls'] += 1; w['seconds'] += time.time() - started; w['cpu'] += cpu
            clock.leave(); self.slots.release()

    def summary(self):
        """{kind of work: {calls, seconds, cpu, kept}} of this run so far (WORK names the kinds); the
        check's openings also `shared` (the importer's replies taken instead) and `not_shared` (why not)."""
        with self.lock:
            out = {k: {'calls': w['calls'], 'seconds': round(w['seconds']), 'cpu': round(w['cpu']), 'kept': w['kept']} for k, w in self.work.items()}
            out['open'].update(shared=self.shared, not_shared=dict(self.not_shared), not_shared_at=dict(self.not_shared_at))
            return out

    # --- kept answers ---
    def _get(self, key):
        if not self.cache: return None
        try: return load(os.path.join(self.cache, key + '.json'))
        except (OSError, ValueError): return None

    def _put(self, key, value):
        if not self.cache: return
        part = os.path.join(self.cache, '%s.%d.%d.part' % (key, os.getpid(), threading.get_ident()))
        with open(part, 'w', encoding='utf-8') as f: json.dump(value, f)
        os.replace(part, os.path.join(self.cache, key + '.json'))

    def _stuck(self, key):
        if not self.cache: return None
        try: return read(os.path.join(self.cache, key + '.timeout')).decode().strip()
        except OSError: return None

    def _mark(self, key, ran, of_input=True):
        """Mark `key` as not finishing when it ran most of the limit. `of_input`: the key is the
        bytes SolidCraft was given, so a mark set again in --only-timeouts is confirmed
        (tools/check.py mark_input); the importer's own call is keyed by the file and is not."""
        if self.cache and ran >= STUCK * self.timeout:
            import check
            check.mark_input(self.cache, key, ran, self.confirm and of_input)

    stuck_key = staticmethod(lambda kind, *what: stuck_key(kind, *what))

    def mark_running(self, folder):
        """After the importer was killed in `folder`: when solidcraft-cli had run on one input for
        most of the limit, mark that input (named in the `running` file `autodesk2sc` leaves), as
        tools/check.py's mark_stuck does for a part; the importer ends with exit status 4 on it."""
        try:
            running = os.path.join(folder, 'running')
            ran, key = time.time() - os.path.getmtime(running), read(running).decode().strip()
        except OSError: return
        if key.isalnum(): self._mark(key, ran)

    def part(self, step, clock, memo=None):
        """The part's STEP file measured alone: {'bodies': [...], 'seconds'} or {'error'}; raises
        OutOfTime. Measured once per STEP text, also when several assemblies ask at once; `memo`:
        the answers of the assembly's parts measured already (also without a cache)."""
        data = read(step)
        key = 'part-' + hashlib.sha256(data).hexdigest()
        if memo is not None and key in memo: return memo[key]
        got = self._part(step, key, clock)
        if memo is not None: memo[key] = got
        return got

    def _part(self, step, key, clock):
        with self.lock:
            got = self._get(key)
            if got is not None and 'error' in got and 'listed' not in got and got['error'] != 'no body measured' and got['error'].endswith(NO_VOLUME):
                got = None      # kept before the bodies SolidCraft lists were counted: asked again
            if got is not None and got.get('listed') and 'names' not in got:
                got = None      # kept before their names were: asked again (they name the design's bodies)
            if got is not None:
                self.work['measure']['kept'] += 1
                return got
            # a part whose measure did not finish before: its placements are not compared (as a
            # part SolidCraft does not measure), the rest of the assembly is checked; not kept
            if self._stuck(key): return {'error': UNFINISHED}
            event = self.measuring.get(key)
            mine = event is None
            if mine: event = self.measuring[key] = [threading.Event(), None, None]
        if not mine:
            while not event[0].wait(1):
                if clock.left() <= 0: raise OutOfTime('waiting for the measure of the part %s' % os.path.basename(step))
            if event[1] is None:
                # the other assembly's measure ran out and marked it: not compared here either
                if self._stuck(key): return {'error': UNFINISHED}
                raise event[2] or OutOfTime('the part %s did not finish measuring' % os.path.basename(step))
            return event[1]
        try:
            out = step + '.measure.json'
            try: ran, seconds = self.run([autodesk2sc.CLI, 'eval', step, '--json-out', out], clock, self.timeout, 'measure')
            except Ended as e:
                event[2] = e; raise
            if ran is None:
                self._mark(key, seconds)
                raise OutOfTime('the part %s was not measured within the time left (killed after %.0f s)' % (os.path.basename(step), seconds))
            try: bodies = load(out)['bodies']
            except (OSError, ValueError, KeyError):      # the answer is kept: without the folder it was asked in
                got = {'error': autodesk2sc._last_line(ran[2], ran[1]).replace(step, os.path.basename(step)).replace('error: ', '', 1)[:200] or 'not measured'}
            else:
                got = {'bodies': [slim(b) for b in bodies], 'seconds': round(seconds, 2)}
                bad = [b for b in got['bodies'] if b.get('volume') is None]
                # a body without a volume: the part is not compared, but how many bodies SolidCraft makes
                # of its STEP is known (`listed`; the stored solid's count may differ: pieces made one body)
                # and their names: the part's import feature still takes its names in the design
                if not bodies or bad: got = {'error': 'no body measured' if not bodies else '%s: %s' % (bad[0]['name'], bad[0].get('error') or NO_VOLUME),
                                             'listed': len(bodies), 'names': [b['name'] for b in bodies]}
            self._put(key, got)
            with self.lock: self.new_parts += 1
            event[1] = got
            return got
        finally:
            event[0].set()
            with self.lock: self.measuring.pop(key, None)

    def design(self, script, document, clock, folder, shared=None):
        """The replies of `script` run on the design (one per command), or {'error'}; raises OutOfTime.
        `shared`: the file of the importer's replies to the same commands in its own opening of the
        design (`autodesk2sc --check-also`), taken when it holds them for exactly this document, these
        commands and this SolidCraft build (`shared_replies`)."""
        sfile, out = os.path.join(folder, 'check.script.json'), os.path.join(folder, 'check.measure.json')
        with open(sfile, 'w', encoding='utf-8') as f: json.dump(script, f)
        h, whole = hashlib.sha256(json.dumps(script, sort_keys=True).encode()), hashlib.sha256()
        with open(document, 'rb') as f:
            for chunk in iter(lambda: f.read(1 << 20), b''): h.update(chunk); whole.update(chunk)
        key = 'design-' + h.hexdigest()
        got = self._get(key)
        if got is not None:
            with self.lock: self.work['open']['kept'] += 1
            return got
        if shared:
            got, why = shared_replies(shared, whole.hexdigest(), script, self.build)
            with self.lock:
                if got: self.shared += 1
                else:
                    self.not_shared[why] += 1
                    if len(self.not_shared_at[why]) < 10: self.not_shared_at[why].append(os.path.basename(document))
            if got:
                if 'error' not in got: self._put(key, got)
                return got
        if self._stuck(key): raise OutOfTime('the design did not finish measuring in an earlier run (not tried again)')
        ran, seconds = self.run([autodesk2sc.CLI, 'run', sfile, '--in', document, '--results', '--json-out', out, '--quiet'], clock, kind='open')
        if ran is None:
            self._mark(key, seconds)
            raise OutOfTime('the design was not opened and measured within the time left (killed)')
        try: replies = load(out)
        except (OSError, ValueError): replies = None
        # a step that fails leaves {results: the replies before it, error} in the file: no replies
        if isinstance(replies, list): got = {'replies': replies, 'seconds': round(seconds, 2)}
        else: got = {'error': autodesk2sc._last_line(ran[2], ran[1])[:300] or 'no reply'}
        if 'replies' in got or ran[0] != 0: self._put(key, got)
        return got


def shared_replies(file, document_sha256, script, build):
    """({'replies', 'seconds'} of the importer's opening of the design in `file`, or None; why not).
    They are the same evidence as the check's own opening only when they are SolidCraft's replies
    to the same commands (`script`, in its order) on the same bytes (the document's SHA-256) by
    the same SolidCraft build, run as the check runs them (`solidcraft-cli run --results` without
    `--allow-errors`: autodesk2sc --check-also); anything else, and the check opens the design itself.
    When those commands failed in the importer for a body name the check did not foresee, the
    importer ran the check's next ones (no body measured): then {'error'} for the first."""
    try: got = load(file)
    except OSError: return None, 'no replies from the importer'
    except ValueError: return None, 'unreadable replies'
    if 'why' in got: return None, 'the importer\'s run of them failed'
    if got.get('document_sha256') != document_sha256: return None, 'of another document'
    if got.get('build') != build: return None, 'of another SolidCraft build'
    # the importer ran these first and they failed for a body name not foreseen: so would the check's own run
    failed = got.get('failed') or {}
    if failed.get('commands') == script and 'unknown body name' in str(failed.get('why')): return {'error': failed['why']}, ''
    if got.get('commands') != script: return None, 'of other commands'
    if not isinstance(got.get('replies'), list) or len(got['replies']) != len(script): return None, 'not one reply per command'
    return {'replies': got['replies'], 'seconds': got.get('seconds')}, ''


def solidcraft_build():
    """The solidcraft-cli installed now, as tools/check.py names its cache folder."""
    import check
    return check.solidcraft_build()


# `inspect.measure {bodies}` takes at most this many names (SolidCraft 0.46.2 refuses the call)
MOST_NAMES = 10000
NO_VOLUME = 'no volume (not closed or not consistently oriented)'
UNFINISHED = 'its measure alone did not finish within the limit in an earlier run (not tried again)'
# SolidCraft's words for a part's STEP text it does not import at all: the part's import feature
# fails in the design as well, so the importer leaves it out before its first opening (--refused)
REFUSED_ALONE = ': the operation failed: STEP import:'


def refused_alone(parts):
    """{STEP SHA-256: SolidCraft's words} of the parts measured alone (`memo`: 'part-SHA' -> answer)
    whose STEP text SolidCraft refused to import."""
    out = {}
    for key, got in parts.items():
        why = got.get('error') or ''
        if 'listed' not in got and REFUSED_ALONE in why:
            out[key[len('part-'):]] = why.split(': the operation failed: ', 1)[1][:300]
    return out


def slim(b):
    """What the check compares of a measured body."""
    return {'name': b.get('name'), 'volume': b.get('volume_mm3'), 'area': b.get('area_mm2'), 'center': b.get('center_of_mass'),
            'bbox': [b['bbox']['min'], b['bbox']['max']] if b.get('bbox') else None, 'error': b.get('error')}


# --- geometry ---

def moved(rot, t, p):
    return [sum(rot[r][k] * p[k] for k in range(3)) + t[r] for r in range(3)]


def moved_box(rot, t, box):
    lo, hi = box
    pts = [moved(rot, t, [(lo, hi)[(k >> i) & 1][i] for i in range(3)]) for k in range(8)]
    return [min(p[i] for p in pts) for i in range(3)], [max(p[i] for p in pts) for i in range(3)]


def axis_turn(rot):
    """Whether the turn maps each axis onto an axis (the moved box is then the box of the moved body)."""
    return all(min(abs(x), abs(abs(x) - 1)) < 1e-9 for row in rot for x in row)


def world_placements(doc):
    """({occurrence path: [(rotation by rows, translation mm)]} of every occurrence of the document
    (two occurrences of one name in one assembly have one path),
    composed down the tree from SolidCraft's transforms (rows: images of x, y, z, translation),
    in the tree's order; {path of occurrence ids: path of names})."""
    kids = collections.defaultdict(list)
    for o in doc.get('occurrences', []): kids[o['parent']].append(o)
    out, ids = {}, {}

    def walk(component, path, idp, rot, t):
        for o in kids.get(component, []):
            m = o['transform']
            r = [[m[j][i] for j in range(3)] for i in range(3)]          # rotation by rows: the transpose
            rr = [[sum(rot[i][k] * r[k][j] for k in range(3)) for j in range(3)] for i in range(3)]
            tt = moved(rot, t, m[3][:3])
            p, q = path + [o['name']], idp + [str(o['id'])]
            out.setdefault('/'.join(p), []).append((rr, tt)); ids['/'.join(q)] = '/'.join(p)
            walk(o['component'], p, q, rr, tt)
    walk(0, [], [], [[1, 0, 0], [0, 1, 0], [0, 0, 1]], [0, 0, 0])
    return out, ids


def exact_limits(exp):
    """How far a placed body may be from its part's body (absolute: mm³, mm², mm): unchanged."""
    return {'volume': REL * max(abs(exp['volume']), 1.0), 'area': REL * max(abs(exp['area']), 1.0),
            'com': COM_MM + 1e-9 * max(map(abs, exp['center'])), 'box': BOX_MM}


def history_limits(exp, gap=0.0):
    """The limits for a body built by its part's feature history: those by which the parts'
    check calls a history equal to the stored solid (`oracle::REL` for volume and area,
    `oracle::ABS` for centre and box), since that rule kept it. With `gap` (mm; the report's
    `history.edge_gap_mm`: what SolidCraft says the stored solid's edges lie off their faces)
    the area as that rule widens it (`oracle::Limits::with_edge_gap`: gap·A/V·A)."""
    a, v = abs(exp['area']), abs(exp['volume'])
    return {'volume': 1e-5 * max(v, 1.0), 'area': max(1e-5 * max(a, 1.0), gap * a / v * a if gap > 0 and v > 0 else 0.0),
            'com': COM_MM + 1e-9 * max(map(abs, exp['center'])), 'box': BOX_MM}


def widened_limits(exp, body, tol):
    """The limits for a part whose stored solid may be off the true part (`tol`: the report's
    `tolerance_mm`, `approximated_mm3`, `gap_mm`), by the rule of the parts' check
    (`oracle::Limits::widened`, docs/inventor/MAPPING.md "Approximated faces"): S = min(t·A, approximated
    + gap·A), volume S, area S/V·A, centre of mass S/V·D (D the box diagonal), box t; never
    tighter than exact. SolidCraft measures such a solid differently where it stands (its faces
    do not close exactly, so the integral depends on the origin: WORKING-NOTES). None when the
    stored solid is exact."""
    t = (tol or {}).get('tolerance_mm') or 0.0
    if t <= 0: return None
    exact = exact_limits(exp)
    a, v = abs(body['area'] or 0.0), abs(body['volume'] or 0.0)
    shell = min(t * a, max((tol.get('approximated_mm3') or 0.0), 0.0) + max((tol.get('gap_mm') or 0.0), 0.0) * a)
    rel = shell / v if v > 0 else 0.0
    d = math.dist(body['bbox'][0], body['bbox'][1]) if body.get('bbox') else 0.0
    return {'volume': max(exact['volume'], shell), 'area': max(exact['area'], rel * a), 'com': max(exact['com'], rel * d), 'box': max(BOX_MM, t)}


def compare_body(exp, got, limits=None):
    """The differences of a measured body `got` against the expected `exp` (empty when equal),
    within `limits` (default: exact)."""
    lim = limits or exact_limits(exp)
    off = lambda a, b, l: a is None or b is None or abs(a - b) > l
    d = []
    if off(got['volume'], exp['volume'], lim['volume']): d.append('volume %s, expected %.6g' % (got['volume'], exp['volume']))
    if off(got['area'], exp['area'], lim['area']): d.append('area %s, expected %.6g' % (got['area'], exp['area']))
    dc = math.dist(got['center'], exp['center']) if got.get('center') else None
    if dc is None or dc > lim['com']: d.append('centre of mass %s mm from where expected' % ('?' if dc is None else '%.4g' % dc))
    if got.get('bbox') and exp.get('box'):
        lo, hi, bx = exp['box'][0], exp['box'][1], max(lim['box'], 0.0 if exp.get('by_history') else exp.get('box_slack') or 0.0)
        if exp['axis_turn']: bad = max(abs(a - b) for a, b in zip(got['bbox'][0] + got['bbox'][1], lo + hi)) > bx
        else: bad = any(g < l - bx for g, l in zip(got['bbox'][0], lo)) or any(g > h + bx for g, h in zip(got['bbox'][1], hi))
        if bad: d.append('bbox only: box %s, expected %s %s' % (fmt(got['bbox']), 'equal to' if exp['axis_turn'] else 'within', fmt([lo, hi])))
    return d


def judge(exp, got):
    """('exact' | 'within tolerance' | 'not measurable' | 'differs', differences) of a placed body
    as SolidCraft measured it in the design against the part's body measured alone."""
    if got.get('volume') is None:
        return 'not measurable', [got.get('error') or 'no volume (not closed or not consistently oriented)']
    d = compare_body(exp, got, history_limits(exp) if exp.get('by_history') else None)
    if not d: return 'exact', d
    wide = exp.get('wide')
    if exp.get('by_history'):
        gap = history_limits(exp, exp.get('gap') or 0.0)
        wide = {k: max(v, (wide or {}).get(k, 0.0)) for k, v in gap.items()} if wide or exp.get('gap') else None
    if wide and not compare_body(exp, got, wide): return 'within tolerance', d
    return 'differs', d


def box_slack_used(exp, got):
    """Whether the measured body `got` has the box expected (`exp`) only with the slack of a body
    with spline faces (`box_slack`, BOX_SPLINE), not by the limit every other box is held to."""
    if not exp.get('box_slack') or exp.get('by_history') or got.get('volume') is None: return False
    loose = {'volume': math.inf, 'area': math.inf, 'com': math.inf, 'box': max(BOX_MM, (exp.get('wide') or {}).get('box', 0.0))}
    return bool(compare_body(dict(exp, box_slack=0.0), got, loose))


def box_note(n):
    """The row's note on `n` bodies whose box agrees only with that slack."""
    return ('%d bodies with spline faces whose box is more than %g mm, less than %g of its diagonal, from the box of the solid alone '
            '(bbox only: SolidCraft\'s box of such a body is not always the body\'s)' % (n, BOX_MM, BOX_SPLINE))


def fmt(box): return '[%s]' % ', '.join('%.3f' % x for x in box[0] + box[1])


# --- one assembly ---

def timed_out(limit, why):
    """What a TIMEOUT row says: the check's limit, or a process ended by a signal (Ended); not a
    finding on the design."""
    if isinstance(why, Ended): return str(why)
    return 'no result within %g s (%s): the check\'s time limit (wall clock), not a finding on the design' % (limit, why)


def choose(known, timeout, document_bytes):
    """The expected bodies measured in the design: the cheapest first (each body's `cost` from its
    part's measure time as kept with the answer), one placement of each part before a second of
    any, as many as fit into MEASURE_SHARE of what `timeout` leaves after the opening (reckoned
    from the document's size). Only the assembly decides it, never the time a run has left: the
    parts' own measures are not reckoned in (kept, they take no time; measured now, a first run
    can run out of time instead, which is a TIMEOUT by the wall clock)."""
    open_guess = 5 + OPEN_S_PER_MB * document_bytes / 1e6
    budget = MEASURE_SHARE * (timeout - open_guess)
    firsts, others, seen = [], [], set()
    for e in sorted(known, key=lambda e: e['cost']):
        (others if e['part'] in seen else firsts).append(e); seen.add(e['part'])
    chosen, spent = [], 0.0
    for e in firsts + others:
        if len(chosen) == MOST_NAMES: break
        if spent + e['cost'] <= budget:
            chosen.append(e); spent += e['cost']
    return chosen


def design_names(imports):
    """The names SolidCraft gives the bodies of the design's import features, given in their order
    as the names of each one's bodies alone: each body takes the first free name of `BASE`,
    `BASE (2)`, `BASE (3)`, ..., BASE the import's first body's name alone."""
    used, names = set(), []
    for alone in imports:
        mine, base, n = [], alone[0] if alone else '', 2
        for _ in alone:
            d = base
            while d in used: d, n = '%s (%d)' % (base, n), n + 1
            used.add(d); mine.append(d)
        names.append(mine)
    return names


AGAIN = 'it ran out of time again when the timeouts of an earlier run were retried (not tried again until the next retry)'
ENDED_AGAIN = 'no result: its SolidCraft process was ended by a signal again when the timeouts of an earlier run were retried (not tried again until the next retry)'


def again_mark(seconds, ended=False):
    """The text of the mark of a route with no result again in a retry: the limit, and `ended`
    when a process of it was ended by a signal (again_why)."""
    return '%d' % seconds + (' ended' if ended else '')


def again_why(text):
    """What holds a route back whose mark (again_mark) reads `text`: OutOfTime or Ended."""
    return Ended(ENDED_AGAIN) if text.split()[1:] == ['ended'] else OutOfTime(AGAIN)


def stuck_key(kind, *what):
    """The key of a mark for `what`. It holds for every importer binary, until the next retry
    clears the marks (the cache folder is the SolidCraft build's)."""
    return kind + '-' + hashlib.sha256(json.dumps(list(what)).encode()).hexdigest()


def again_key(kind, path, route):
    """The key of the mark of a file's `route` that ran out of time again in a retry: for the file
    as it is now (its size and time), whatever importer reads it. `kind`: 'assembly', or 'file'
    for a part (tools/check.py)."""
    info = os.stat(path)
    return stuck_key(kind, os.path.abspath(path), route, info.st_size, info.st_mtime_ns)


def retried(checker, path, route, work):
    """`work` (one route's check of the assembly), unless that route ran out of time again in the
    retry of an earlier run (--only-timeouts): then OutOfTime, not tried again until the next
    retry (tools/check.py clears the marks then). In a retry, running out of time again marks it."""
    key = again_key('assembly', path, route)
    mark = None if checker.retry else checker._stuck(key)
    if mark: raise again_why(mark)
    try: work()
    except OutOfTime as e:
        if checker.retry and checker.cache:
            with open(os.path.join(checker.cache, key + '.timeout'), 'w') as f: f.write(again_mark(checker.timeout, isinstance(e, Ended)))
        raise


def check(n, path, tops, out, checker, plan=False, after_write=None):
    """The assembly's row. `plan`: the path is a plan for `autodesk2sc --plan` (tests); `after_write`
    is called with the output folder once the design is written (tests change it there)."""
    clock = Clock(checker.timeout)
    root, group = set_root(path, tops)
    folder = os.path.join(out, 'assemblies', '%05d' % n)
    shutil.rmtree(folder, ignore_errors=True); os.makedirs(folder)
    label = next((os.path.relpath(path, t) for t in tops if os.path.isdir(t) and path.startswith(os.path.abspath(t) + os.sep)), os.path.basename(path))
    row = {'assembly': label, 'file': path, 'set': group, 'result': 'ERROR', 'differences': [], 'left_out': {}, 'loss_codes': {},
           'bodies': {}, 'seconds': 0}
    try:
        try: retried(checker, path, 'command line', lambda: _check(row, path, root, folder, checker, clock, plan, after_write))
        except OutOfTime as e: row.update(result='TIMEOUT', differences=[timed_out(checker.timeout, e)])
        if checker.plugin:
            # what the plugin would give: its design checked the same way, with a limit of its own
            sub = {'result': 'ERROR', 'differences': [], 'left_out': {}, 'loss_codes': {}, 'bodies': {}}
            os.makedirs(os.path.join(folder, 'plugin'))
            own = Clock(checker.timeout)
            try: retried(checker, path, 'plugin %s' % checker.plugin, lambda: _check(sub, path, root, os.path.join(folder, 'plugin'), checker, own, plan, after_write, as_plugin=True))
            except OutOfTime as e: sub.update(result='TIMEOUT', differences=[timed_out(checker.timeout, e)])
            sub['seconds'] = round(own.used(), 1)
            row['plugin'] = sub
    finally:
        row['seconds'], row['wall_s'] = round(clock.used(), 1), round(time.time() - clock.start, 1)
        if not checker.keep:      # the designs and STEP files are large: only the reports stay
            for d in (folder, os.path.join(folder, 'plugin')):
                for f in os.listdir(d) if os.path.isdir(d) else []:
                    if not f.endswith(('.report.json', '.plugin.json')) and os.path.isfile(os.path.join(d, f)): os.remove(os.path.join(d, f))
    return row


def placement_named(name, definition, by_ids):
    """The path of occurrence names of the placement that the body `name` of the design is, as
    SolidCraft names the placements of the body `definition` after the first: `BODY (top:1/pin:2)`
    with the path, or `"BODY"@occ[10/15]` with the path of occurrence ids (`by_ids`: that path ->
    the path of names), BODY there with `\\` before each `"` (seen) and each `\\` of its own
    (assumed). None for the plain name and for a name of another body."""
    if name.startswith(definition + ' (') and name.endswith(')'): return name[len(definition) + 2:-1]
    quoted = '"%s"@occ[' % definition.replace('\\', '\\\\').replace('"', '\\"')
    if name.startswith(quoted) and name.endswith(']'): return by_ids.get(name[len(quoted):-1])
    return None


NAMES_ONLY = {'command': 'inspect.measure', 'params': {'names_only': True}}
JOINT_LIST = {'command': 'joint.list', 'params': {'quiet': True}}


def measuring(chosen, joints):
    """The commands run on a design: every body counted by name, the `chosen` expected bodies
    measured, then `joints` (joint.list when the design has joints)."""
    return [NAMES_ONLY] + ([{'command': 'inspect.measure', 'params': {'bodies': [e['world'] for e in chosen]}}] if chosen else []) + joints


def expect(rep, folder, doc, checker, clock, memo=None):
    """What the design `doc` written with the report `rep` should hold: (the placements of the
    document, its paths of occurrence ids, the parts measured alone, the names of their bodies in
    the design, the expected bodies, the placements not compared by reason, the bodies of
    histories not compared body by body). `memo`: the parts measured for this assembly already."""
    placed, by_ids = world_placements(doc)
    # the parts measured alone (in parallel: each in its own slot); a placement that the design
    # places with the solid its assembly stores (`placed_as`) has that solid as its reference
    parts, errors, threads = {}, [], []
    need = list(dict.fromkeys(source(i) for i in placements(rep)))

    def measure(k):
        try:
            parts[k] = dict(checker.part(os.path.join(folder, facts(rep, k)['step']), clock, memo))
            parts[k]['whole_faces'] = whole_faces(os.path.join(folder, facts(rep, k)['step']))
            parts[k]['spline_faces'] = spline_faces(os.path.join(folder, facts(rep, k)['step']))
        except OutOfTime as e: errors.append(e)
        except Exception as e: parts[k] = {'error': '%s: %s' % (type(e).__name__, e)}
    for k in need:
        if 'step' not in facts(rep, k): parts[k] = {'error': 'no STEP file'}; continue
        t = threading.Thread(target=measure, args=(k,)); t.start(); threads.append(t)
    for t in threads: t.join()
    if errors: raise errors[0]
    # what each placement should be, and the world name SolidCraft gives its body: the first
    # placement of a component (walking the document's tree in its order) by the plain name,
    # every other one `BODY (path)`
    order = {path: i for i, path in enumerate(placed)}
    first = {}
    for ins in placements(rep):
        k = source(ins)
        if k not in first or order.get(ins['path'], 1e9) < order.get(first[k], 1e9): first[k] = ins['path']
    # a body's name in the design (its definition), as SolidCraft gives it: each body of an import
    # feature takes the first free name of `BASE`, `BASE (2)`, `BASE (3)`, ... over the design's
    # import features in their order, BASE the import's own name (its first body's name alone; the
    # part alone names its other bodies so too). A body named `BASE (2)` alone is no base of its own:
    # it never becomes `BASE (2) (2)` (WORKING-NOTES "Body names in an assembly design")
    by_step = {q.get('step'): k for k, q in enumerate(rep['parts']) if q.get('step')}
    by_step.update({c['file']: ('changed', k) for k, c in enumerate(rep.get('changed') or []) if c.get('file')})
    by_step.update({b['file']: ('bead', k) for k, b in enumerate(rep.get('beads') or []) if b.get('file')})
    # A part SolidCraft does not measure alone (a body without a volume) still takes its names in
    # that order: its names are kept with the error (`names`), and it is never compared
    alone = lambda k: [b['name'] for b in parts[k]['bodies']] if 'bodies' in parts.get(k, {}) else parts.get(k, {}).get('names')
    imports = []
    for f in doc.get('features', []):
        k = by_step.get(f.get('file'))
        if k is not None and alone(k) and k not in imports: imports.append(k)
    defs = dict(zip(imports, design_names([alone(k) for k in imports])))
    expected, no_ref = [], collections.Counter()
    other_bodies = 0
    for ins in placements(rep):
        k = source(ins)
        p = parts[k]
        if 'error' in p:
            no_ref[p['error']] += 1; continue
        built = None if isinstance(k, tuple) else (rep['parts'][k].get('history') or {}).get('bodies')
        if built is not None and built != len(p['bodies']):
            # the history builds the part in another number of bodies than the stored solid has (pieces that
            # touch along an edge; the part's own check counts that as equal): not compared body by body
            other_bodies += built; continue
        rot, t = ins['rotation'], ins['translation_mm']
        for b, d in zip(p['bodies'], defs.get(k) or [b['name'] for b in p['bodies']]):
            e = {'world': d if first[k] == ins['path'] else '%s (%s)' % (d, ins['path']), 'definition': d,
                 'path': ins['path'], 'part': k, 'volume': b['volume'], 'area': b['area'], 'center': moved(rot, t, b['center']),
                 'box': moved_box(rot, t, b['bbox']) if b.get('bbox') and not p.get('whole_faces') else None, 'axis_turn': axis_turn(rot),
                 'cost': max(0.05, p.get('seconds', 0) - STARTUP_S) / max(len(p['bodies']), 1) / PARALLEL}
            if e['box'] and p.get('spline_faces'): e['box_slack'] = BOX_SPLINE * math.dist(b['bbox'][0], b['bbox'][1])
            e['wide'] = widened_limits(e, b, facts(rep, k))
            expected.append(e)
    return placed, by_ids, parts, defs, expected, no_ref, other_bodies


def placements(rep):
    """Every body placement of the report: the parts' (`instances`) and the weld beads' of the
    weldments (`bead_instances`, each with `bead`: its entry of the report's `beads`)."""
    return rep['instances'] + (rep.get('bead_instances') or [])


def source(ins):
    """What a placement's body is measured against: its part (the report's index), ('changed',
    K) when the design places the solid the assembly stores for it (the report's `changed[K]`),
    or ('bead', K) for the weld beads of a weldment (the report's `beads[K]`)."""
    if ins.get('bead') is not None: return ('bead', ins['bead'])
    return ('changed', ins['placed_as']) if ins.get('placed_as') is not None else ins['part']


def whole_faces(step):
    """Whether the STEP file holds a face without bounds (a whole ball or ring). SolidCraft's box of
    such a body is up to some percent too small on a side that depends on where the body stands
    (volume, area and centre are right), so the boxes of that file's bodies are not compared."""
    try:
        with open(step, 'rb') as f: return b"ADVANCED_FACE('',()," in f.read()
    except OSError: return False


def spline_faces(step):
    """Whether the STEP file holds a spline face: SolidCraft's box of such a body is not always the
    body's (BOX_SPLINE), so the boxes of that file's bodies are compared with that slack."""
    try:
        with open(step, 'rb') as f: return b'B_SPLINE_SURFACE' in f.read()
    except OSError: return False


def facts(rep, k):
    """The report's facts of a source (`source`): its STEP file, solids and tolerance."""
    if isinstance(k, tuple): return rep['beads' if k[0] == 'bead' else 'changed'][k[1]]
    return rep['parts'][k]


BY_FEATURE = '(differs from its part) changed by an assembly feature'
FEATURE_NOT_COMPARED = '(not compared) changed by an assembly feature'


def changed_differences(part, stored, tol_part, tol_stored):
    """How the solid an assembly stores for an occurrence (`stored`) differs from the occurrence's
    part (`part`), both measured alone in the part's coordinates (empty: equal, or within the
    tolerance of either solid)."""
    a, b = (sorted(m['bodies'], key=lambda x: x['volume']) for m in (part, stored))
    if len(a) != len(b): return ['the assembly stores it as %d bodies, its part has %d' % (len(b), len(a))]
    out = []
    for x, y in zip(a, b):
        exp = {'volume': x['volume'], 'area': x['area'], 'center': x['center'], 'box': x['bbox'], 'axis_turn': True}
        if not compare_body(exp, y): continue
        wide = [w for w in (widened_limits(exp, x, tol_part), widened_limits(exp, y, tol_stored)) if w]
        if wide and not compare_body(exp, y, {k: max(w[k] for w in wide) for k in wide[0]}): continue
        out.append('the assembly stores it with volume %.9g mm³ and area %.9g mm², its part\'s file has %.9g and %.9g' % (y['volume'], y['area'], x['volume'], x['area']))
    return out


def by_features(rep, folder, parts, checker, clock, memo=None):
    """The placements whose occurrence features of an assembly changed (the report's `changed`: the
    solid the assembly file stores for the occurrence, in its part's coordinates), each compared
    with its part's stored solid, both measured alone. The design places the part as its file
    holds it, so a placement whose two solids differ is not as the assembly shows it. A placement the
    design places with that very solid (`placed_as`) is compared as every body is, with it, and
    counted as `placed`: {'placements', 'placed', 'differ': bodies, 'equal': placements,
    'not_compared': {reason: placements}, 'example'}; None when no placement is changed."""
    out = {'placements': 0, 'placed': 0, 'differ': 0, 'equal': 0, 'not_compared': collections.Counter(), 'example': None}
    stored = {}
    for ins in rep['instances']:
        if ins.get('changed') is None: continue
        out['placements'] += 1
        if ins.get('placed_as') == ins['changed']: out['placed'] += 1; continue
        if ins.get('placed_as') is not None:      # an inner assembly's solid placed, the outer one's not read
            out['not_compared']['the design places the solid an inner assembly stores for it; the outer one\'s is not carried over'] += 1; continue
        c, p = (rep.get('changed') or [])[ins['changed']], parts.get(ins['part'], {})
        if 'step' not in c:
            out['not_compared']['the solid the assembly stores for it is not carried over (%s)' % '; '.join(c.get('blocked') or ['no reason'])[:160]] += 1; continue
        if ins['changed'] not in stored: stored[ins['changed']] = checker.part(os.path.join(folder, c['step']), clock, memo)
        m = stored[ins['changed']]
        if 'error' in m: out['not_compared']['SolidCraft could not measure the solid the assembly stores for it (%s)' % m['error'][:160]] += 1; continue
        if 'error' in p: out['not_compared']['SolidCraft could not measure its part alone'] += 1; continue
        d = changed_differences(p, m, rep['parts'][ins['part']], c)
        if not d: out['equal'] += 1; continue
        out['differ'] += len(p['bodies'])
        if out['example'] is None: out['example'] = '%s: %s' % (ins['path'], d[0])
    out['not_compared'] = dict(out['not_compared'])
    return out if out['placements'] else None


OVER_OPEN_LIMIT = 'design-over-open-limit'


def write_refused(folder, memo, rep):
    """The file for `autodesk2sc --refused` in `folder` with the parts of `memo` SolidCraft refused
    alone, or None when there is none, and None when the design as written (`rep`, the report of
    the importer's `--no-run`) is over SolidCraft's open limit: its first opening refuses the file
    for its size before any part, so leaving the parts out first is not "one opening less" but
    another design, one that can fall below the limit and then be opened for minutes (472-0000:
    273 MB written, 252 MB without its two refused parts, opened past the 300 s)."""
    known = refused_alone(memo or {})
    if not known: return None
    if any(l.get('code') == OVER_OPEN_LIMIT for l in rep.get('loss', [])): return None
    file = os.path.join(folder, 'refused.json')
    with open(file, 'w', encoding='utf-8') as f: json.dump({'parts': known}, f, sort_keys=True)
    return file


def _check(row, path, root, folder, checker, clock, plan, after_write, as_plugin=False, looked=False, also=None, memo=None, refused=None):
    """`looked`: the importer opens the design itself and leaves out what SolidCraft refuses (the
    plugin's route always does; the command line's is asked to when its design did not open).
    `also`: the file of the commands the check would run on the design, given to the importer's
    own opening of it (`--check-also`); `memo`: the parts measured for this assembly already;
    `refused`: the file of the parts SolidCraft refused alone, left out before the importer's
    first opening (`--refused`; `refused_alone`)."""
    name = os.path.splitext(os.path.basename(path))[0]
    plugin_flags = ['--as-plugin'] + ([] if checker.plugin == 'history' else ['--exact-only'])
    cmd = [autodesk2sc.tool(), path] + (['--plan'] if plan else []) + ['-o', folder] + (plugin_flags if as_plugin else ['--check-only' if looked else '--no-run'] + ([] if plan else ['--root', root]))
    if checker.cache and (as_plugin or looked): cmd += ['--cache', checker.cache]
    if also: cmd += ['--check-also', also]
    if refused: cmd += ['--refused', refused]
    # the importer's call as it is asked (the files it writes aside): marked when it did not finish
    info = os.stat(path)
    stuck = checker.stuck_key('importer', [a for a in cmd[1:] if not a.startswith(folder)], info.st_size, info.st_mtime_ns,
                              hashlib.sha256(read(also)).hexdigest() if also else None,
                              *([hashlib.sha256(read(refused)).hexdigest()] if refused else []))
    if checker._stuck(stuck): raise OutOfTime('the design was not written in an earlier run (not tried again)')
    ran, seconds = checker.run(cmd, clock, kind='plugin' if as_plugin else 'prove' if looked else 'write')
    if ran is None:
        checker._mark(stuck, seconds, of_input=False)
        checker.mark_running(folder)
        raise OutOfTime('the design was not written')
    if ran[0] == 4:      # an input of the importer's own opening marked as not finishing in an earlier run
        raise OutOfTime('the design was not written: ' + autodesk2sc._last_line(ran[2])[:200])
    try: rep = load(os.path.join(folder, name + '.report.json'))
    except (OSError, ValueError):
        row['differences'] = [autodesk2sc._last_line(ran[2], ran[1])[:200] or 'no report']; return
    totals = rep['totals']
    if not (as_plugin or looked) and (totals.get('constraints') or {}).get('to_make'):
        # constraints to write: only the importer's own opening makes them (SolidCraft does). That
        # opening proves the joints on the design as it is handed over; it is given the commands the
        # check runs on that design, foreseen on this one (the same bodies, names and measures unless
        # parts are left out), and the check takes their replies when they are of its very document
        # and commands (Checker.design). --recheck: the check opens it itself
        memo = {}
        if not checker.recheck and rep['instances']:
            doc = load(os.path.join(folder, rep['document']['file']))
            known = expect(rep, folder, doc, checker, clock, memo)[4]
            also = os.path.join(folder, 'check-also.json')
            with open(also, 'w', encoding='utf-8') as f:
                json.dump({'commands': measuring(choose(known, checker.timeout, rep['document']['bytes']), [JOINT_LIST]), 'build': checker.build}, f)
            del doc, known
        return _check(row, path, root, folder, checker, clock, plan, after_write, looked=True, also=also, memo=memo, refused=write_refused(folder, memo, rep))
    row.update(totals={k: totals[k] for k in ('occurrences', 'placed', 'parts', 'sub_assemblies', 'bodies_placed', 'bead_standins') if k in totals},
               loss_codes=dict(collections.Counter(l['code'] for l in rep.get('loss', []))),
               left_out={k: v for k, v in totals.get('left_out', {}).items() if k not in NOT_INCOMPLETE},
               suppressed=totals.get('left_out', {}).get('occurrence-suppressed', 0), document_bytes=rep['document']['bytes'])
    if totals.get('constraints'):
        c = totals['constraints']
        row['constraints'] = {k: c.get(k) for k in ('read', 'to_make', 'written', 'written_by_rule', 'left_out', 'reasons')}
        if c.get('in_sub_assemblies'):      # the share of the sub-assemblies' own files in those numbers
            row['constraints']['in_sub_assemblies'] = {k: c['in_sub_assemblies'].get(k) for k in ('files', 'constraints', 'joints', 'to_make', 'written', 'left_out', 'copies')}
    if as_plugin:
        try: row['gives'] = load(os.path.join(folder, name + '.plugin.json'))['gives']
        except (OSError, ValueError, KeyError): pass
        if checker.plugin == 'history':
            used = sorted({i['part'] for i in rep['instances']})
            row['histories'] = {'parts': len(used), 'history': sum(1 for k in used if rep['parts'][k].get('history')),
                                'solid': dict(collections.Counter(rep['parts'][k]['no_history']['code'] for k in used if rep['parts'][k].get('no_history')))}
    if (as_plugin or looked) and (rep.get('check') or {}).get('outcome') == 'not opened':
        row.update(result='ASSEMBLY DIFFERS', differences=['SolidCraft did not open the design: ' + str(rep['check'].get('why'))[:300]]); return
    if after_write: after_write(folder)
    document = os.path.join(folder, rep['document']['file'])
    doc = load(document)
    memo = {} if memo is None else memo
    placed, by_ids, parts, defs, expected, no_ref, other_bodies = expect(rep, folder, doc, checker, clock, memo)
    if not (as_plugin or looked) and refused_alone(memo):
        # a part SolidCraft refused alone fails in the design too: the importer leaves it out
        # before it opens the design, and the check does not open this one (a design over the
        # open limit keeps them: write_refused gives no file, the importer's opening names it)
        del doc, expected
        return _check(row, path, root, folder, checker, clock, plan, after_write, looked=True, memo=memo, refused=write_refused(folder, memo, rep))
    # the occurrences that features of an assembly changed: the design places their parts unchanged
    feat = by_features(rep, folder, parts, checker, clock, memo)
    if feat: row['by_features'] = feat
    with_history = lambda k: not isinstance(k, tuple) and bool(rep['parts'][k].get('history'))
    known = expected
    diffs = []
    # placement only, for every placement: the document's transforms composed against the report
    for ins in placements(rep):
        left = placed.get(ins['path'])
        if not left: diffs.append('%s: not in the document' % ins['path']); continue
        far = lambda got: (max(abs(a - b) for ra, rb in zip(got[0], ins['rotation']) for a, b in zip(ra, rb)), math.dist(got[1], ins['translation_mm']))
        got = min(left, key=lambda g: sum(far(g)))      # of several of one path, the nearest
        left.remove(got)
        dr, dt = far(got)
        if dr > 1e-6 or dt > COM_MM: diffs.append('%s: the document places it %.4g mm, %.2g off the expected placement' % (ins['path'], dt, dr))
    if not rep['instances']:
        row.update(result='NO REFERENCE', differences=['nothing placed'] + ['%d left out: %s' % (v, k) for k, v in sorted(row['left_out'].items())]); return
    # the bodies measured in the design: the cheapest first, as many as the limit allows, reckoned
    # from the assembly alone (each body's cost from its part's kept measure time, the document's
    # size), never from the wall clock: a first run and one with the parts' measures kept choose
    # the same bodies
    chosen = choose(known, checker.timeout, rep['document']['bytes'])
    names_only = NAMES_ONLY
    # with joints in the design: whether SolidCraft finds any that does not hold where the parts stand
    joints = [JOINT_LIST] if (doc.get('assembly') or {}).get('joints') else []
    ask = lambda chosen: measuring(chosen, joints)
    shared = os.path.join(folder, name + '.check.json') if also else None
    got = checker.design(ask(chosen), document, clock, folder, shared=shared)
    if 'error' in got and 'unknown body name' in got['error']:
        # (the importer asks these next too when a name foreseen is not the design's)
        got = checker.design(ask([]), document, clock, folder, shared=shared)
    if 'error' in got and not (as_plugin or looked):
        # a feature of the design failed: the importer's own check finds the part and leaves it out
        return _check(row, path, root, folder, checker, clock, plan, after_write, looked=True, memo=memo, refused=write_refused(folder, memo, rep))
    if 'error' in got:
        row.update(result='ASSEMBLY DIFFERS', differences=['SolidCraft did not open or measure the design: ' + got['error']]); return
    world = got['replies'][0]['bodies']
    # the names as SolidCraft gave them: one with a path (of names, `BODY (top:1/pin:2)`, or of
    # occurrence ids, `"BODY"@occ[10/15]`) is that placement's, the plain one the placement of its
    # definition that no other name has
    paths = {(e['definition'], e['path']) for e in known}
    named = {}
    for b in world:
        d, n = b.get('definition'), b['name']
        if not d: continue
        key = (d, placement_named(n, d, by_ids))
        if key in paths: named.setdefault(key, []).append(n)
    plain = collections.Counter(b['name'] for b in world if b['name'] == b.get('definition'))
    for e in known:
        e['actual'] = (named.get((e['definition'], e['path'])) or [None]).pop(0)
    for e in known:
        if e['actual'] is None and plain[e['definition']]:
            e['actual'] = e['definition']; plain[e['definition']] -= 1
    # a body built by a part's feature history is named by SolidCraft (Body1, ...), not after the part: found by
    # where it stands, among the bodies no import feature accounts for, and always measured
    hist = [e for e in known if with_history(e['part'])]
    if hist:
        of_imports = {d for ds in defs.values() for d in ds}
        free = [b['name'] for b in world if b.get('definition') not in of_imports]
        pool = {}
        if free:
            more = checker.design([names_only, {'command': 'inspect.measure', 'params': {'bodies': free}}], document, clock, folder)
            if 'error' not in more: pool = {b['name']: slim(b) for b in more['replies'][1]['bodies']}
        for e in hist:
            e['by_history'] = True
            e['gap'] = rep['parts'][e['part']]['history'].get('edge_gap_mm')
            near = min((n for n in pool if pool[n].get('center')), key=lambda n: math.dist(pool[n]['center'], e['center']), default=None)
            e['actual'] = near
            if near is not None: del pool[near]
        chosen = [e for e in chosen if not with_history(e['part'])] + hist
    if any(e['actual'] != e['world'] for e in chosen) or (chosen and len(got['replies']) < 2 + len(joints)):
        chosen = [e for e in chosen if e['actual']]
        for e in chosen: e['world'] = e['actual']
        if chosen:
            got = checker.design(ask(chosen), document, clock, folder)
            if 'error' in got:
                row.update(result='ASSEMBLY DIFFERS', differences=['SolidCraft did not open or measure the design: ' + got['error']]); return
    row['open_s'] = got.get('seconds')
    if joints:
        conflicts = got['replies'][-1].get('conflicts') or []
        row['joint_conflicts'] = len(conflicts)
        if conflicts: diffs.append('%d of the design\'s joints do not hold where the parts stand, e.g. %s: %s' % (len(conflicts), conflicts[0].get('name'), conflicts[0].get('why')))
    measured = {b['name']: slim(b) for b in got['replies'][1]['bodies']} if chosen else {}
    # a part not compared counts as many bodies as SolidCraft listed of its STEP alone, else as its stored solids
    count_expected = len(known) + other_bodies + sum(parts[source(ins)].get('listed', facts(rep, source(ins)).get('solids', 1))
                                                     for ins in placements(rep) if 'error' in parts[source(ins)])
    if len(world) != count_expected: diffs.append('%d bodies in the design, %d expected' % (len(world), count_expected))
    missing = [e for e in known if e['actual'] is None]
    if missing: diffs.append('%d expected bodies not in the design, e.g. %s of %s' % (len(missing), missing[0]['definition'], missing[0]['path']))
    # by name first; a body that does not agree may be another placement of its definition (the
    # plain name taken by another one than foreseen): matched by place among them
    bad, within, unmeasurable, loose = [], [], collections.Counter(), []
    # the weld beads of the weldments: bodies of their own kind, counted apart
    is_bead = lambda e: isinstance(e['part'], tuple) and e['part'][0] == 'bead'
    bead_differ = 0
    for e in chosen:
        if e['world'] not in measured: bad.append((e, ['not measured'])); continue
        how, d = judge(e, measured[e['world']])
        if how == 'within tolerance': within.append(e)
        elif how == 'not measurable': unmeasurable[d[0][:160]] += 1
        elif how == 'differs': bad.append((e, d))
        if how in ('exact', 'within tolerance') and box_slack_used(e, measured[e['world']]): loose.append(e)
    if bad:
        pool = collections.defaultdict(list)
        for e in chosen: pool[e['definition']].append(measured.get(e['world']))
        for e, d in bad:
            fits = [judge(e, g)[0] for g in pool[e['definition']] if g]
            if 'exact' in fits: continue
            if 'within tolerance' in fits: within.append(e); continue
            diffs.append('%s (%s): %s' % (e['path'], e['definition'], '; '.join(d)))
            if is_bead(e): bead_differ += 1
    row['bodies'] = {'expected': count_expected, 'measured': len(chosen), 'placement_only': len(known) - len(chosen),
                     'not_compared': count_expected - len(known) + sum(unmeasurable.values())}
    if hist: row['bodies']['of_histories'] = len(hist)
    if rep.get('bead_instances'):
        row['beads'] = {'bodies': sum(1 for e in known if is_bead(e)), 'compared': sum(1 for e in chosen if is_bead(e)), 'differ': bead_differ}
    if feat and feat['differ']: row['bodies']['by_assembly_feature'] = feat['differ']
    by_feature = ([] if not feat else
                  (['%d placed bodies differ from their part by an assembly feature: the assembly stores them changed, the design places the parts as their files '
                    'hold them (%s)' % (feat['differ'], feat['example'])] if feat['differ'] else []) +
                  ['%d placements changed by an assembly feature not compared: %s' % (v, k) for k, v in feat['not_compared'].items()])
    if within: row['bodies']['within_tolerance'] = len(within)
    if loose and not diffs:
        row['bodies']['box_slack'] = len(loose); row.setdefault('notes', []).append(box_note(len(loose)))
    if no_ref: row['no_reference'] = dict(no_ref)
    if unmeasurable: row['not_measurable'] = dict(unmeasurable)
    if diffs: row.update(result='ASSEMBLY DIFFERS', differences=diffs[:20] + (['and %d more' % (len(diffs) - 20)] if len(diffs) > 20 else []))
    elif not known: row.update(result='NO REFERENCE', differences=['no part measured: ' + '; '.join('%s (%d placements)' % kv for kv in no_ref.items())])
    elif row['left_out'] or no_ref or unmeasurable or other_bodies or by_feature:
        row['result'] = 'ASSEMBLY INCOMPLETE'
        row['differences'] = ['%d occurrences left out: %s' % (v, k) for k, v in sorted(row['left_out'].items())] + \
                             ['%d placements not compared: SolidCraft could not measure the part alone (%s)' % (v, k) for k, v in no_ref.items()] + \
                             ['%d placed bodies not compared: SolidCraft could not measure them where they stand, the part alone it measures (%s)' % (v, k) for k, v in unmeasurable.items()] + \
                             (['%d placed bodies not compared: their part\'s feature history builds another number of bodies than its stored solid has '
                               '(equal for the part alone, not body by body)' % other_bodies] if other_bodies else []) + by_feature
    else: row['result'] = 'ASSEMBLY EXACT'
    if row['result'] != 'ASSEMBLY DIFFERS' and within:
        row.setdefault('notes', []).append('%d bodies equal to their part\'s only within its stored solid\'s tolerance (approximated faces: SolidCraft measures '
                                           'such a solid a little differently where it stands)' % len(within))
    if row['result'] != 'ASSEMBLY DIFFERS' and row['bodies']['placement_only']:
        row.setdefault('notes', []).append('%d of %d bodies measured, %d placement only (their parts are slow to measure)'
                                           % (len(chosen), len(known), len(known) - len(chosen)))


# --- the report ---

def blockers(rows):
    """(loss codes by assemblies affected, left-out reasons by assemblies affected)."""
    codes, left = collections.Counter(), collections.Counter()
    for r in rows:
        codes.update(set(r['loss_codes'])); left.update(set(r['left_out']))
        if r.get('no_reference'): left['(not compared) part not measured by SolidCraft'] += 1
        if (r.get('by_features') or {}).get('differ'): left[BY_FEATURE] += 1
        if (r.get('by_features') or {}).get('not_compared'): left[FEATURE_NOT_COMPARED] += 1
    return codes, left


def summary(rows):
    return '%d assemblies: ' % len(rows) + counts(rows, VERDICTS)


def plugin_summary(rows):
    """The second line: what the plugin would give ('' when it was not asked)."""
    subs = [r['plugin'] for r in rows if r.get('plugin')]
    if not subs: return ''
    return 'the plugin would give: ' + counts(subs, VERDICTS)


def plugin_markdown(rows):
    """The plugin's part of the report: its verdicts against the first route's, and what it leaves out."""
    subs = [(r, r['plugin']) for r in rows if r.get('plugin')]
    if not subs: return []
    lines = ['', '### What the plugin would give', '', plugin_summary(rows) + '.', '',
             'The same check on the design of `autodesk2sc X.iam --as-plugin`: only the files below the opened assembly\'s folder (at the stored path or '
             'beside the assembly), opened once by the plugin\'s own check. Rows: the command line\'s verdict; columns: the plugin\'s.', '',
             '| Command line | ' + ' | '.join(VERDICTS) + ' |', '|---' * (len(VERDICTS) + 1) + '|']
    cross = collections.Counter((r['result'], s['result']) for r, s in subs)
    lines += ['| %s | ' % v + ' | '.join(str(cross[(v, w)]) for w in VERDICTS) + ' |' for v in VERDICTS if any(cross[(v, w)] for w in VERDICTS)]
    left, occ = collections.Counter(), collections.Counter()
    for _, s in subs:
        left.update(set(s['left_out'])); occ.update(s['left_out'])
    placed = lambda pairs, i: sum((x[i].get('totals') or {}).get('placed', 0) for x in pairs)
    lines += ['', 'Occurrences placed: %d by the plugin, %d by the command line, of %d. Left out by the plugin, by reason (assemblies affected; occurrences):'
              % (placed(subs, 1), placed(subs, 0), sum((r.get('totals') or {}).get('occurrences', 0) for r, _ in subs)), '']
    lines += ['- `%s`: %d (%d occurrences)' % (k, n, occ[k]) for k, n in left.most_common(20)] or ['- none']
    gives = collections.Counter(s.get('gives', 'not known') for _, s in subs)
    lines += ['', 'The plugin\'s own word for what it hands over: ' + ', '.join('%d %s' % (n, k) for k, n in gives.most_common()) + '.']
    hist = [s['histories'] for _, s in subs if s.get('histories')]
    if hist:
        why = collections.Counter()
        for h in hist: why.update(h['solid'])
        lines += ['', 'Parts with their feature history (--plugin-history, the plugin\'s default): %d of %d placed parts in %d assemblies; %d assemblies with at least one. '
                  'As their stored solid, by reason: ' % (sum(h['history'] for h in hist), sum(h['parts'] for h in hist), len(hist), sum(1 for h in hist if h['history']))
                  + (', '.join('%d `%s`' % (n, k) for k, n in why.most_common()) or 'none') + '.']
    return lines


def times(rows):
    s = sorted(r['seconds'] for r in rows)
    if not s: return ''
    q = lambda f: s[min(len(s) - 1, int(f * len(s)))]
    return 'time per assembly: median %.0f s, 90 %% %.0f s, max %.0f s' % (s[len(s) // 2], q(0.9), s[-1])


def work_line(work, jobs, wall):
    """Where a run's time went, in one line: per kind of work what was started, the seconds it ran
    in its slot and the answers kept from earlier runs; how busy the `jobs` slots were over the
    `wall` seconds ('' when nothing was counted)."""
    if not work or not any(w['calls'] or w['kept'] for w in work.values()): return ''
    # (the CPU seconds: of the process and of those it waited for; not of those killed with it)
    parts = ['%s in %d s, %d s CPU' % (text % work[k]['calls'], work[k]['seconds'], work[k].get('cpu', 0))
             + (' (%d more kept)' % work[k]['kept'] if k in ('open', 'measure') else '') for k, text in WORK if k in work]
    busy = sum(w['seconds'] for w in work.values())
    return 'where the time went: ' + ', '.join(parts) + ('; the %d slots were busy %.0f %% of %d s' % (jobs, 100 * busy / (jobs * wall), wall) if wall > 0 else '')


def markdown(rows, timeout):
    codes, left = blockers(rows)
    lines = ['## Assemblies (.iam)', '', summary(rows), '', times(rows) + ' (limit %g s)' % timeout, '',
             'ASSEMBLY EXACT: every occurrence of the file placed, every body where its part and placement put it (volume and area '
             'of the part\'s stored solid, centre of mass at R·c + t; boxes "bbox only"). ASSEMBLY INCOMPLETE: what is placed is right, '
             'occurrences are left out (suppressed ones are not counted) or a feature of the assembly changed a placed part (counted apart below). Bodies of parts that are slow to measure are checked from the '
             'document\'s placements only; which bodies are measured is reckoned from the assembly alone (its parts\' measure times, '
             'the document\'s size), so a first run and a cached one measure the same. TIMEOUT is the check\'s time limit by the wall clock, '
             'not a finding on the design (a run on another machine or with other answers kept may finish it), or no result because a process '
             'was ended by a signal (the kernel\'s at the run\'s memory cap; counted apart in the summary). '
             'Counted apart from the parts, never in their numbers.', '',
             '| Set | Assemblies | ' + ' | '.join(VERDICTS) + ' | occurrences | placed | bodies measured | placement only |', '|---' * (len(VERDICTS) + 6) + '|']
    by = collections.defaultdict(list)
    for r in rows: by[r['set']].append(r)
    for s in sorted(by):
        c = collections.Counter(r['result'] for r in by[s])
        t = lambda key, sub='totals': sum((r.get(sub) or {}).get(key, 0) for r in by[s])
        lines.append('| %s | %d | ' % (s, len(by[s])) + ' | '.join(str(c[v]) for v in VERDICTS)
                     + ' | %d | %d | %d | %d |' % (t('occurrences'), t('placed'), t('measured', 'bodies'), t('placement_only', 'bodies')))
    lines += ['', '### What blocks the most assemblies', '', 'Occurrences left out, by reason (assemblies affected; occurrences):', '']
    occ = collections.Counter()
    for r in rows:
        occ.update(r['left_out']); occ['(not compared) part not measured by SolidCraft'] += sum((r.get('no_reference') or {}).values())
        occ[BY_FEATURE] += (r.get('by_features') or {}).get('differ', 0)
        occ[FEATURE_NOT_COMPARED] += sum(((r.get('by_features') or {}).get('not_compared') or {}).values())
    lines += ['- `%s`: %d (%d occurrences)' % (k, n, occ[k]) for k, n in left.most_common(20)] or ['- none']
    feats = [r['by_features'] for r in rows if r.get('by_features')]
    if feats:
        lines += ['', 'Differs from its part by an assembly feature: %d placed bodies in %d assemblies (the assembly file stores the occurrence\'s solid after its own '
                  'cuts and holes; where the design places the part as its file holds it, such an assembly is not ASSEMBLY EXACT). Changed occurrences whose two solids are '
                  'equal: %d; not compared: %d; placed with the solid the assembly stores (compared as every body): %d.'
                  % (sum(f['differ'] for f in feats), sum(1 for f in feats if f['differ']), sum(f['equal'] for f in feats),
                     sum(sum(f['not_compared'].values()) for f in feats), sum(f.get('placed', 0) for f in feats))]
    beads = [r['beads'] for r in rows if r.get('beads')]
    if beads:
        lines += ['', 'Weld bead bodies (the one solid a weldment stores for its fillet and groove welds, placed as bodies of their own, measured against that solid '
                  'alone): %d in %d assemblies, %d compared, %d differ.' % (sum(b['bodies'] for b in beads), len(beads), sum(b['compared'] for b in beads), sum(b['differ'] for b in beads))]
    standins = [r['totals']['bead_standins'] for r in rows if (r.get('totals') or {}).get('bead_standins')]
    if standins:
        # the bead occurrences of weldments without fillet or groove welds: nothing to place, no loss
        lines += ['', 'Weld bead stand-ins without beads (the occurrence of a weldment without fillet or groove welds that stands for its beads: '
                  'nothing to place, not placed, not counted as left out): %d in %d assemblies.' % (sum(standins), len(standins))]
    lines += ['', 'Loss codes, by number of assemblies they appear in:', '']
    lines += ['- `%s`: %d' % kv for kv in codes.most_common(20)]
    lines += plugin_markdown(rows)
    with_plugin = any(r.get('plugin') for r in rows)
    cell = lambda r: ((r.get('plugin') or {}).get('result', '') + ''.join('; %d %s' % (v, k) for k, v in sorted((r.get('plugin') or {}).get('left_out', {}).items()))).replace('|', '/')
    lines += ['', '### Assemblies', '', '| Assembly | Set | Result |' + (' Plugin would give |' if with_plugin else '') + ' Differences or reasons | Seconds |', '|---' * (6 if with_plugin else 5) + '|']
    lines += ['| %s | %s | %s |%s %s | %.0f |' % (r['assembly'].replace('|', '/'), r['set'], r['result'], ' %s |' % cell(r) if with_plugin else '',
                                             '; '.join(r['differences'] + r.get('notes', [])).replace('|', '/')[:300], r['seconds'])
              for r in sorted(rows, key=lambda r: (VERDICTS.index(r['result']), r['assembly']))]
    return lines


def page(rows, timeout):
    """The section of check-report.html."""
    import html
    e = html.escape
    kind = {'ASSEMBLY EXACT': 'v-exact', 'ASSEMBLY INCOMPLETE': 'v-differs', 'ASSEMBLY DIFFERS': 'v-wrong', 'NO REFERENCE': 'v-noref', 'TIMEOUT': 'v-failed', 'ERROR': 'v-failed'}      # check.VCLASS
    codes, left = blockers(rows)
    out = ['<h2 id="assemblies">Assemblies (.iam)</h2><p class="sub">%s. %s%s (limit %g s). Counted apart from the parts.</p>'
           % (e(summary(rows)), e(plugin_summary(rows) + '. ' if plugin_summary(rows) else ''), e(times(rows)), timeout)]
    for r in sorted(rows, key=lambda r: (VERDICTS.index(r['result']), r['assembly'])):
        b = r.get('bodies') or {}
        out.append('<details class="part"><summary><span class="name"><span class="dir">%s</span>%s</span><span class="meta">%s · %s of %s occurrences placed · %.0f s</span><span class="badge %s">%s</span></summary><div class="body">'
                   % (e(os.path.dirname(r['assembly']) + '/') if os.path.dirname(r['assembly']) else '', e(os.path.basename(r['assembly'])), e(r['set']), (r.get('totals') or {}).get('placed', '?'), (r.get('totals') or {}).get('occurrences', '?'), r['seconds'], kind[r['result']], e(r['result'].capitalize())))
        if r['differences']: out.append('<p>%s</p>' % e('; '.join(r['differences'])))
        if r.get('notes'): out.append('<p class="meta">%s</p>' % e('; '.join(r['notes'])))
        if r.get('plugin'):
            s = r['plugin']
            out.append('<p class="meta">the plugin would give: %s%s</p>' % (e(s['result'].capitalize()), e(''.join('; %d %s' % (v, k) for k, v in sorted(s['left_out'].items())) + ('; ' + '; '.join(s['differences'][:3]) if s['differences'] else ''))))
        if b: out.append('<p class="meta">bodies: %d expected, %d measured, %d placement only, %d not compared</p>' % (b['expected'], b['measured'], b['placement_only'], b['not_compared']))
        if r['loss_codes']: out.append('<p class="meta">loss codes: %s</p>' % e(', '.join('%s ×%d' % kv for kv in sorted(r['loss_codes'].items()))))
        out.append('</div></details>')
    for title, counter in (('What blocks the most assemblies: occurrences left out', left), ('Loss codes', codes)):
        if counter:
            out.append('<div class="block"><h3>%s</h3><table><tr><th>Reason</th><th class="n">Assemblies</th></tr>' % title)
            out += ['<tr><td>%s</td><td class="n">%d</td></tr>' % (e(c), n) for c, n in counter.most_common(20)]
            out.append('</table></div>')
    return '\n'.join(out)


def run_all(paths, tops, out, jobs, timeout, cache=None, say=print, keep=False, plugin=False, numbers=None, recheck=False, retry=False, confirm=False):
    """The rows of every assembly in `paths`; with `plugin` also what the plugin would give.
    `numbers`: each assembly's number (its folder in `out`/assemblies), else 0, 1, ...; `recheck`:
    the check opens every design itself; `retry`: the timeouts of an earlier run checked again;
    `confirm`: that retry is --only-timeouts (Checker)."""
    from concurrent.futures import ThreadPoolExecutor
    checker = Checker(jobs, timeout, cache, keep, plugin, recheck, retry, confirm)

    def one(item):
        try: row = check(item[0], item[1], tops, out, checker)
        except Exception as e:
            row = {'assembly': os.path.basename(item[1]), 'file': item[1], 'set': '?', 'result': 'ERROR', 'differences': ['%s: %s' % (type(e).__name__, str(e)[:160])],
                   'left_out': {}, 'loss_codes': {}, 'bodies': {}, 'seconds': 0}
        say('%-20s %5.0f s  %s%s%s' % (row['result'], row['seconds'], row['assembly'], '  (' + '; '.join(row['differences'] + row.get('notes', []))[:160] + ')' if row['differences'] or row.get('notes') else '',
                                       '  [plugin: %s]' % row['plugin']['result'] if row.get('plugin') else ''))
        return row
    with ThreadPoolExecutor(jobs) as pool: rows = list(pool.map(one, list(zip(numbers, paths)) if numbers is not None else list(enumerate(paths))))
    return rows, checker.new_parts, checker.summary()
