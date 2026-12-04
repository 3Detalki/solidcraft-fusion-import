"""The verdicts tools/check.py reads from the report `autodesk2sc` writes (no SolidCraft needed), its
time limit, the kept answers of solidcraft-cli (`Cache` needs the built `autodesk2sc` and
solidcraft-cli) and what the plugin would give beside each verdict (`Routes`; `Fixtures` needs
the built `autodesk2sc` and solidcraft-cli)."""
import contextlib, glob, io, json, os, shutil, stat, subprocess, sys, tempfile, time, unittest, unittest.mock
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, os.path.join(ROOT, 'tools')); sys.path.insert(0, ROOT)
import check


def report(verdict, differences=()):
    return {'rebuild': {'ok': True}, 'reference': {'kind': 'stored solid', 'verdict': verdict, 'differences': list(differences), 'tolerance_mm': 0.01}}


class Verdicts(unittest.TestCase):
    def test_order(self):
        self.assertEqual(check.VERDICTS[:4], ['EXACT', 'WITHIN TOLERANCE', 'IMPORT ONLY', 'DIFFERS'])

    def test_reading(self):
        self.assertEqual(check.verdict(report('exact')), ('EXACT', []))
        self.assertEqual(check.verdict(report('within tolerance', ['volume +0.0400%'])), ('WITHIN TOLERANCE', ['volume +0.0400%']))
        self.assertEqual(check.verdict(report('differs', ['area +1.0000%'])), ('DIFFERS', ['area +1.0000%']))
        self.assertEqual(check.verdict({'rebuild': {'ok': False, 'message': 'x'}, 'reference': {}})[0], 'REBUILD FAILED')

    def test_no_solid(self):
        """A file with no solid body: no reference to compare with, and a verdict of its own."""
        none = {'rebuild': {'ok': True}, 'reference': {'kind': 'no solid', 'verdict': 'no solid', 'differences': [], 'blocked': ['no solid body']}}
        self.assertEqual(check.verdict(none), ('NO SOLID', ['the file holds no solid body and the history builds none']))
        built = {'rebuild': {'ok': True}, 'reference': {'kind': 'no solid', 'verdict': 'differs', 'blocked': ['no solid body'],
                                                        'differences': ['the history builds 1 solid body (1.0000 mm³) where the file holds no solid body']}}
        self.assertEqual(check.verdict(built)[0], 'DIFFERS')
        self.assertEqual(check.verdict({'rebuild': {'ok': True}, 'reference': {'kind': 'bbox only', 'blocked': ['no solid body']}})[0], 'NO REFERENCE')
        self.assertNotIn('NO SOLID', check.DONE)
        rows = [row('s.ipt', 'NO SOLID', 'history unchecked'), row('n.ipt', 'NO REFERENCE', 'history unchecked')]
        self.assertEqual(check.routes(rows)[1:], ([], [], []))      # the plugin gives the history unchecked: they agree
        lines = check.markdown(rows, *check.blockers(rows))
        self.assertIn('1 NO REFERENCE, 1 NO SOLID', lines[2])
        self.assertIn('| NO SOLID |', '\n'.join(lines))
        self.assertIn('data-kind="NO SOLID"', check.page(rows, *check.blockers(rows)))

    def test_import_only_is_not_exact(self):
        """A part whose body is brought in whole equals its stored solid without any history."""
        whole = report('exact'); whole['reference']['import_only'] = True
        self.assertEqual(check.verdict(whole)[0], 'IMPORT ONLY')
        near = report('within tolerance'); near['reference']['import_only'] = True
        self.assertEqual(check.verdict(near)[0], 'IMPORT ONLY')
        # a later feature that was lost shows as a difference, whatever was imported
        off = report('differs', ['volume +1.0000%']); off['reference']['import_only'] = True
        self.assertEqual(check.verdict(off)[0], 'DIFFERS')
        built = report('exact'); built['reference']['import_only'] = False
        self.assertEqual(check.verdict(built)[0], 'EXACT')
        rows = [{'result': 'IMPORT ONLY', 'loss_codes': {'body-import': 1}, 'blocked': []}]
        self.assertEqual(check.blockers(rows)[0]['body-import'], 0)

    def test_within_tolerance_is_not_exact(self):
        rows = [{'result': 'WITHIN TOLERANCE', 'loss_codes': {'projection': 1}, 'blocked': []}]
        codes, _ = check.blockers(rows)
        self.assertEqual(codes['projection'], 1)


class Lock(unittest.TestCase):
    def test_second_run_on_the_same_folder_stops(self):
        with tempfile.TemporaryDirectory() as top:
            holder = subprocess.Popen([sys.executable, '-c', 'import sys,time; sys.path.insert(0, %r); import check; '
                                       'f = check.take_lock(%r, "pid holder"); print("held", flush=True); time.sleep(30)' % (os.path.join(ROOT, 'tools'), top)],
                                      stdout=subprocess.PIPE, text=True)
            try:
                self.assertEqual(holder.stdout.readline().strip(), 'held')
                with self.assertRaises(SystemExit) as e: check.take_lock(top, 'pid second')
                self.assertIn('pid holder', str(e.exception.code))
            finally:
                holder.kill(); holder.wait()
            check.take_lock(top, 'pid third').close()      # a killed run leaves no stale lock


@unittest.skipIf(os.name == 'nt', 'the stub is a shell script')
class Timeout(unittest.TestCase):
    def test_slow_part_is_killed_with_its_children(self):
        with tempfile.TemporaryDirectory() as tmp:
            stub, pids = os.path.join(tmp, 'autodesk2sc'), os.path.join(tmp, 'pids')
            # stands in for autodesk2sc: starts a child that would outlive it, as solidcraft-cli would
            with open(stub, 'w') as f: f.write('#!/bin/sh\nsleep 60 &\necho $$ $! > %s\nwait\n' % pids)
            os.chmod(stub, stat.S_IRWXU)
            part = os.path.join(tmp, 'slow.ipt'); open(part, 'wb').close()
            old = os.environ.get('AUTODESK2SC'); os.environ['AUTODESK2SC'] = stub
            try:
                start = time.time()
                row = check.check_one(0, part, [tmp], os.path.join(tmp, 'out'), False, timeout=1)
            finally:
                if old is None: del os.environ['AUTODESK2SC']
                else: os.environ['AUTODESK2SC'] = old
            self.assertLess(time.time() - start, 10)
            self.assertEqual(row['result'], 'TIMEOUT')
            self.assertIn('TIMEOUT', check.VERDICTS)
            with open(pids) as f: started = [int(p) for p in f.read().split()]
            for pid in started:
                state = subprocess.run(['ps', '-o', 'stat=', '-p', str(pid)], capture_output=True, text=True).stdout.strip()
                self.assertTrue(state in ('', 'Z') or state.startswith('Z'), 'process %d still runs (%s)' % (pid, state))
            lines = check.markdown([row], *check.blockers([row]))
            self.assertIn('1 TIMEOUT', lines[2])
            self.assertIn('data-kind="TIMEOUT"', check.page([row], *check.blockers([row])))


def stub(tmp, script):
    """A shell script that stands in for `autodesk2sc` ($3 is the part's output folder)."""
    path = os.path.join(tmp, 'autodesk2sc')
    with open(path, 'w') as f: f.write('#!/bin/sh\n' + script)
    os.chmod(path, stat.S_IRWXU)
    return path


def check_with(tool, part, out, **more):
    old = os.environ.get('AUTODESK2SC'); os.environ['AUTODESK2SC'] = tool
    try: return check.check_one(0, part, [os.path.dirname(part)], out, False, **more)
    finally:
        if old is None: del os.environ['AUTODESK2SC']
        else: os.environ['AUTODESK2SC'] = old


@unittest.skipIf(os.name == 'nt', 'the stub is a shell script')
class Stuck(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory(); self.addCleanup(self.tmp.cleanup)
        self.cache = os.path.join(self.tmp.name, 'cache'); os.makedirs(self.cache)
        self.part = os.path.join(self.tmp.name, 'slow.ipt'); open(self.part, 'wb').close()

    def killed(self, script, timeout=1, **more):
        return check_with(stub(self.tmp.name, script), self.part, os.path.join(self.tmp.name, 'out'), timeout=timeout, cache=self.cache, **more)

    def test_input_that_took_the_whole_limit_is_marked(self):
        row = self.killed('mkdir -p "$3"; echo abc123 > "$3/running"; sleep 60\n')
        self.assertEqual(row['result'], 'TIMEOUT')
        self.assertEqual(os.listdir(self.cache), ['abc123.timeout'])

    def test_input_that_only_came_last_is_not_marked(self):
        # most of the limit went into earlier inputs: this one may well finish next time
        row = self.killed('mkdir -p "$3"; sleep 1.5; echo abc123 > "$3/running"; sleep 60\n', timeout=2)
        self.assertEqual(row['result'], 'TIMEOUT')
        self.assertEqual(os.listdir(self.cache), [])

    def test_marked_input_is_a_timeout_at_once(self):
        row = self.killed('echo "no result after 300 s in an earlier run on the same input (not tried again)" >&2; exit 4\n', timeout=30)
        self.assertEqual(row['result'], 'TIMEOUT')
        self.assertIn('not tried again', row['differences'][0])

    def test_marks_go_when_the_limit_grows_or_on_retry(self):
        mark = os.path.join(self.cache, 'abc123.timeout')
        def left(limit, retry=False):
            with open(mark, 'w') as f: f.write('290')
            check.clear_marks(self.cache, limit, retry)
            return os.path.exists(mark)
        self.assertTrue(left(300))
        self.assertFalse(left(600))
        self.assertFalse(left(300, retry=True))
        self.assertEqual(os.listdir(self.cache), [])

    def test_an_input_marked_again_in_a_retry_of_the_timeouts_stays_marked(self):
        """--only-timeouts tries a marked input once more; marked again there, the retries after
        it keep the mark: the same bytes are the same work. --retry-timeouts and a longer limit ask again."""
        slow = 'mkdir -p "$3"; echo abc123 > "$3/running"; sleep 60\n'
        only = lambda limit=300: check.clear_marks(self.cache, limit, retry=True, keep_parts=True)
        here = lambda: sorted(os.listdir(self.cache))
        def killed(**more):      # at the test's limit of 1 s; the mark as a run with 300 s writes it
            self.killed(slow, **more)
            with open(os.path.join(self.cache, 'abc123.timeout'), 'w') as f: f.write('290')
        killed()                                             # a run marks it
        only()                                               # the retry forgets the mark and notes the second attempt
        self.assertEqual(here(), ['abc123.tried'])
        killed(confirm=True)                                 # no result again
        self.assertEqual(here(), ['abc123.confirmed', 'abc123.timeout', 'abc123.tried'])
        only()                                               # the next retry keeps it
        self.assertIn('abc123.timeout', here())
        check.clear_marks(self.cache, 300)                   # and so does a plain run
        self.assertIn('abc123.timeout', here())
        only(600)                                            # a longer limit asks again, from the start
        self.assertEqual(here(), [])
        # an input marked for the first time in such a retry is tried once more by the next
        killed(confirm=True)
        self.assertEqual(here(), ['abc123.timeout'])
        only()
        self.assertEqual(here(), ['abc123.tried'])
        killed(confirm=True)
        check.clear_marks(self.cache, 300, retry=True)       # --retry-timeouts forgets everything
        self.assertEqual(here(), [])
        # a plain run that marks an input tried before does not confirm it: only a retry of the timeouts does
        killed(); only(); killed()
        self.assertEqual(here(), ['abc123.timeout', 'abc123.tried'])

    def test_the_mark_of_a_whole_file_is_never_kept(self):
        for name in ('file-abc', 'abc123'): check.mark_input(self.cache, name, 300)
        open(os.path.join(self.cache, 'abc123.tried'), 'w').close(); check.mark_input(self.cache, 'abc123', 300, confirm=True)
        check.clear_marks(self.cache, 300, retry=True, keep_parts=True)
        self.assertEqual(sorted(os.listdir(self.cache)), ['abc123.confirmed', 'abc123.timeout', 'abc123.tried'])


def row(part, result, gives=None, **more):
    r = {'part': part, 'file': part, 'release': 2024, 'result': result, 'differences': [], 'blocked': [], 'features': {}, 'losses': 0, 'loss_items': [], 'loss_codes': {}}
    if gives: r['plugin'] = dict({'gives': gives, 'reason': 'differs' if gives == 'exact body' else 'exact'}, **more)
    return r


class Routes(unittest.TestCase):
    """The document route beside the script verdict: counted apart, never a verdict."""
    ROWS = [row('a.ipt', 'EXACT', 'history'), row('b.ipt', 'EXACT', 'exact body', failed_features=[{'name': 'Fillet1', 'error': 'x'}], differences=['volume -1.0000%']),
            row('c.ipt', 'DIFFERS', 'history'), row('d.ipt', 'DIFFERS', 'exact body'), row('e.ipt', 'IMPORT ONLY', 'import only'),
            row('f.ipt', 'NO REFERENCE', 'history unchecked'), row('g.ipt', 'TIMEOUT', 'not known'), row('h.ipt', 'WITHIN TOLERANCE', 'history'),
            row('i.ipt', 'REBUILD FAILED', 'exact body'), row('j.ipt', 'TIMEOUT', 'exact body'), row('k.ipt', 'EXACT', 'import only')]

    def test_disagreements(self):
        table, body, history, other = check.routes(self.ROWS)
        self.assertEqual((table[('EXACT', 'history')], table[('EXACT', 'exact body')], table[('DIFFERS', 'history')]), (1, 1, 1))
        self.assertEqual([r['part'] for r in body], ['b.ipt'])
        self.assertEqual([r['part'] for r in history], ['c.ipt'])
        self.assertEqual([r['part'] for r in other], ['k.ipt'])

    def test_reports(self):
        rows = self.ROWS
        self.assertEqual(check.plugin_line(rows), 'plugin would give: 3 history, 2 import only, 4 exact body, 1 history unchecked, 1 not known')
        lines = check.markdown(rows, *check.blockers(rows))
        self.assertIn('3 EXACT', lines[2])      # the verdicts are counted as before
        self.assertTrue(lines[4].startswith('plugin would give: 3 history'))
        text = '\n'.join(lines)
        self.assertIn('| EXACT | 1 | 1 | 1 |  |  |', text)
        self.assertIn('- `b.ipt`: EXACT, plugin exact body (differs, 1 feature failed in the document: volume -1.0000%)', text)
        self.assertIn('| Losses | Plugin gives |', text)
        page = check.page(rows, *check.blockers(rows))
        self.assertIn('Routes disagree', page); self.assertIn('plugin: exact body', page)

    def test_without_the_document_route_nothing_is_added(self):
        rows = [row('a.ipt', 'EXACT'), row('b.ipt', 'DIFFERS')]
        self.assertIsNone(check.plugin_line(rows))
        text = '\n'.join(check.markdown(rows, *check.blockers(rows)))
        self.assertNotIn('plugin', text.lower()); self.assertNotIn('Routes disagree', text)
        self.assertNotIn('Routes disagree', check.page(rows, *check.blockers(rows)))

    @unittest.skipIf(os.name == 'nt', 'the stub is a shell script')
    def test_document_route_that_times_out_leaves_the_verdict(self):
        report = {'release': {'year': 2024}, 'loss': [], 'rebuild': {'ok': True}, 'reference': {'kind': 'stored solid', 'verdict': 'exact', 'differences': []}}
        with tempfile.TemporaryDirectory() as tmp:
            part = os.path.join(tmp, 'slow.ipt'); open(part, 'wb').close()
            tool = stub(tmp, 'case "$2" in --as-plugin) sleep 60;; *) mkdir -p "$3"; echo \'%s\' > "$3/slow.report.json";; esac\n' % json.dumps(report))
            start = time.time()
            got = check_with(tool, part, os.path.join(tmp, 'out'), timeout=2, document=True)
            self.assertLess(time.time() - start, 10)
            self.assertEqual(got['result'], 'EXACT')
            self.assertEqual(got['plugin']['gives'], 'not known')
            self.assertIn('timeout', got['plugin']['reason'])
            self.assertNotIn('plugin', check_with(tool, part, os.path.join(tmp, 'out'), timeout=2))      # --no-document
            # the script route used the whole limit: the document route is not started
            slow = stub(tmp, 'sleep 60\n')
            got = check_with(slow, part, os.path.join(tmp, 'out'), timeout=1, document=True)
            self.assertEqual((got['result'], got['plugin']['gives']), ('TIMEOUT', 'not known'))


@unittest.skipIf(os.name == 'nt', 'the stub is a shell script')
class Again(unittest.TestCase):
    """A part's route that has no result within the limit again when the timeouts are retried is
    not started by the runs after it, until the next retry (as an assembly's)."""
    REPORT = {'release': {'year': 2024}, 'loss': [], 'rebuild': {'ok': True}, 'reference': {'kind': 'stored solid', 'verdict': 'exact', 'differences': []}}

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory(); self.addCleanup(self.tmp.cleanup)
        t = self.tmp.name
        self.cache, self.calls = os.path.join(t, 'cache'), os.path.join(t, 'calls')
        os.makedirs(self.cache)
        self.part = os.path.join(t, 'slow.ipt'); open(self.part, 'wb').close()
        # `script` and `plugin` say which route never ends
        self.tools = {slow: stub(os.path.join(t, slow), 'echo "$2" >> %s\ncase "$2" in --as-plugin) %s\n mkdir -p "$4"; echo \'{"gives": "history", "reason": "exact"}\' > "$4/slow.plugin.json";;\n'
                                                        '*) %s\n mkdir -p "$3"; echo \'%s\' > "$3/slow.report.json";; esac\n'
                                 % (self.calls, 'sleep 60' if slow == 'plugin' else '', 'sleep 60' if slow == 'script' else '', json.dumps(self.REPORT)))
                      for slow in ('script', 'plugin') if not os.makedirs(os.path.join(t, slow))}

    def run_part(self, slow, retry=False, timeout=1):
        if os.path.exists(self.calls): os.remove(self.calls)
        start = time.time()
        row = check_with(self.tools[slow], self.part, os.path.join(self.tmp.name, 'out'), timeout=timeout, cache=self.cache, document=True, retry=retry)
        with open(self.calls) if os.path.exists(self.calls) else io.StringIO('') as f: return row, f.read().split(), time.time() - start

    def test_a_timeout_in_a_plain_run_is_tried_again(self):
        for _ in range(2):
            row, calls, _ = self.run_part('script')
            self.assertEqual((row['result'], calls), ('TIMEOUT', ['-o']))
        self.assertEqual(os.listdir(self.cache), [])

    def test_the_script_route_is_not_started_after_a_retry_ran_out_again(self):
        row, calls, _ = self.run_part('script', retry=True)
        self.assertEqual((row['result'], calls), ('TIMEOUT', ['-o']))
        # the plugin's route had none of the part's limit left in the retry: no result either, not started
        self.assertEqual(len(os.listdir(self.cache)), 2)
        self.assertTrue(all(m.startswith('file-') and m.endswith('.timeout') for m in os.listdir(self.cache)))
        row, calls, took = self.run_part('script', timeout=30)
        self.assertEqual((row['result'], calls), ('TIMEOUT', []))
        self.assertLess(took, 5)
        self.assertIn('not tried again until the next retry', row['differences'][0])
        self.assertEqual(row['plugin']['gives'], 'not known'); self.assertIn('not tried again until the next retry', row['plugin']['reason'])
        self.assertTrue(check.timed_out(row))      # the next retry takes it
        # the next retry clears the marks and tries both routes; the part is fast now
        check.clear_marks(self.cache, 30, retry=True, keep_parts=True)
        row, calls, _ = self.run_part('plugin', retry=True, timeout=1)
        self.assertEqual((row['result'], calls, row['plugin']['gives']), ('EXACT', ['-o', '--as-plugin'], 'not known'))

    def test_the_plugins_route_alone(self):
        row, calls, _ = self.run_part('plugin', retry=True)
        self.assertEqual((row['result'], row['plugin']['gives'], len(os.listdir(self.cache))), ('EXACT', 'not known', 1))
        row, calls, took = self.run_part('plugin', timeout=30)
        self.assertEqual((row['result'], calls), ('EXACT', ['-o']))      # the script route runs as ever
        self.assertTrue(row['plugin']['reason'].startswith('timeout: '), row['plugin'])
        self.assertLess(took, 5)

    def test_a_mark_is_for_the_file_as_it_was(self):
        self.run_part('script', retry=True)
        with open(self.part, 'wb') as f: f.write(b'another part now')
        row, calls, _ = self.run_part('plugin', timeout=1)
        self.assertEqual((row['result'], calls), ('EXACT', ['-o', '--as-plugin']))

    def test_without_a_cache_nothing_is_marked(self):
        old = os.environ.get('AUTODESK2SC'); os.environ['AUTODESK2SC'] = self.tools['script']
        self.addCleanup(lambda: os.environ.pop('AUTODESK2SC') if old is None else os.environ.update(AUTODESK2SC=old))
        row = check.check_one(0, self.part, [self.tmp.name], os.path.join(self.tmp.name, 'out'), False, timeout=1, document=True, retry=True)
        self.assertEqual(row['result'], 'TIMEOUT')


def killer(folder):
    """A `solidcraft-cli` in `folder` that says its version and ends itself by SIGKILL on every
    other call, as the kernel ends one at a memory cap; those calls are listed in `folder`/calls."""
    os.makedirs(folder, exist_ok=True)
    path = os.path.join(folder, 'solidcraft-cli')
    with open(path, 'w') as f: f.write('#!/bin/sh\n[ "$1" = --version ] && echo "solidcraft-cli 0.0.0" && exit 0\necho "$@" >> %s\nkill -9 $$\n' % os.path.join(folder, 'calls'))
    os.chmod(path, stat.S_IRWXU)
    return path


@unittest.skipIf(os.name == 'nt', 'the stub is a shell script')
class Ended(unittest.TestCase):
    """A process ended by a signal gave no answer: the part is TIMEOUT with words that say so,
    nothing is kept, and the timeout pass asks it again."""
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory(); self.addCleanup(self.tmp.cleanup)
        self.cache = os.path.join(self.tmp.name, 'cache'); os.makedirs(self.cache)
        self.part = os.path.join(self.tmp.name, 'big.ipt'); open(self.part, 'wb').close()

    def test_an_importer_ended_by_a_signal_is_no_result(self):
        tool = stub(self.tmp.name, 'case "$2" in --as-plugin) mkdir -p "$4"; echo \'{"gives": "history", "reason": "exact"}\' > "$4/big.plugin.json";; *) kill -9 $$;; esac\n')
        row = check_with(tool, self.part, os.path.join(self.tmp.name, 'out'), timeout=30, cache=self.cache, document=True)
        self.assertEqual(row['result'], 'TIMEOUT')
        self.assertEqual(row['differences'], ["no result: the importer's process was ended by signal 9 (out of memory at the run's cap?)"])
        self.assertEqual(os.listdir(self.cache), [])          # nothing kept, nothing marked
        self.assertTrue(check.timed_out(row))                  # --only-timeouts takes it
        self.assertIn('1 TIMEOUT (1 of them a process ended by a signal, 0 out of time)', check.markdown([row], *check.blockers([row]))[2])

    def test_a_retry_that_ends_again_holds_the_route_with_its_reason(self):
        tool = stub(self.tmp.name, 'echo "$2" >> %s\nkill -9 $$\n' % os.path.join(self.tmp.name, 'calls'))
        row = check_with(tool, self.part, os.path.join(self.tmp.name, 'out'), timeout=30, cache=self.cache, document=True, retry=True)
        self.assertEqual((row['result'], row['plugin']['gives']), ('TIMEOUT', 'not known'))
        self.assertTrue(check.timed_out(row))
        marks = sorted(os.listdir(self.cache))
        self.assertEqual(len(marks), 2)
        self.assertTrue(all(open(os.path.join(self.cache, m)).read().endswith(' ended') for m in marks))
        os.remove(os.path.join(self.tmp.name, 'calls'))
        row = check_with(tool, self.part, os.path.join(self.tmp.name, 'out'), timeout=30, cache=self.cache, document=True)
        self.assertFalse(os.path.exists(os.path.join(self.tmp.name, 'calls')))      # not started
        self.assertEqual(row['differences'], [check.check_assembly.ENDED_AGAIN])
        self.assertEqual(row['plugin']['reason'], check.check_assembly.ENDED_AGAIN)
        self.assertTrue(check.timed_out(row))                                       # the next retry takes it
        check.clear_marks(self.cache, 30, retry=True, keep_parts=True)              # --retry-timeouts asks again
        self.assertEqual(os.listdir(self.cache), [])

    @unittest.skipUnless(os.path.isfile(os.path.join(ROOT, 'target', 'release', 'autodesk2sc')), 'needs the built autodesk2sc')
    def test_a_solidcraft_cli_ended_by_a_signal_is_no_result(self):
        """The built importer ends with ENDED when its solidcraft-cli was killed, and keeps nothing."""
        folder = os.path.join(self.tmp.name, 'bin'); killer(folder)
        env = os.environ.get('PATH'); os.environ['PATH'] = folder + os.pathsep + env
        self.addCleanup(lambda: os.environ.update(PATH=env))
        part = os.path.join(ROOT, 'tests', 'fixtures', 'bar.ipt')
        row = check_with(os.path.join(ROOT, 'target', 'release', 'autodesk2sc'), part, os.path.join(self.tmp.name, 'out'), timeout=60, cache=self.cache, document=True)
        self.assertEqual(row['result'], 'TIMEOUT')
        self.assertEqual(row['differences'], ["no result: SolidCraft's process was ended by signal 9 (out of memory at the run's cap?)"])
        self.assertEqual((row['plugin']['gives'], row['plugin']['reason']), ('not known', row['differences'][0]))
        self.assertTrue(os.path.exists(os.path.join(folder, 'calls')))
        self.assertEqual([f for _d, _s, fs in os.walk(self.cache) for f in fs], [])      # no answer kept
        self.assertTrue(check.timed_out(row))


@unittest.skipUnless(shutil.which('solidcraft-cli'), 'needs solidcraft-cli')
class Fixtures(unittest.TestCase):
    def test_what_the_plugin_would_give(self):
        fixtures = os.path.join(ROOT, 'tests', 'fixtures')
        with tempfile.TemporaryDirectory() as tmp:
            rows = {}
            for n, name in enumerate(sorted(f for f in os.listdir(fixtures) if f.endswith('.ipt'))):
                rows[name] = check.check_one(n, os.path.join(fixtures, name), [fixtures], tmp, False, document=True)
        for name, r in rows.items():
            self.assertIn(r['plugin']['gives'], check.PLUGIN, name)
        for name in ('seitenteil.ipt', 'verbinder.ipt'):
            self.assertEqual((rows[name]['result'], rows[name]['plugin']['gives'], rows[name]['plugin']['reason']), ('EXACT', 'history', 'exact'))
        # SolidCraft 0.46.2 builds another body on each route: the script is refused part of
        # Fillet2 and loses the mirror after it; the document builds the fillet and its mirror
        # (one body: the mirrored first step is a join). Neither equals the stored solid, so
        # the plugin gives the exact body
        bar = rows['bar.ipt']
        self.assertEqual(bar['result'], 'DIFFERS')
        self.assertEqual((bar['plugin']['gives'], bar['plugin']['reason']), ('exact body', 'differs'))
        self.assertTrue(any(d.startswith('volume ') for d in bar['plugin']['differences']))
        self.assertEqual(bar['plugin']['document']['bodies'], 1)
        self.assertNotEqual(bar['differences'], bar['plugin']['differences'])
        self.assertEqual(check.routes(rows.values())[1:], ([], [], []))


@unittest.skipUnless(shutil.which('solidcraft-cli'), 'needs solidcraft-cli')
class Cache(unittest.TestCase):
    def test_second_run_does_not_ask_solidcraft_and_reports_the_same(self):
        import autodesk2sc
        part = os.path.join(ROOT, 'tests', 'fixtures', 'verbinder.ipt')
        with tempfile.TemporaryDirectory() as tmp:
            cache, empty = os.path.join(tmp, 'cache'), os.path.join(tmp, 'empty')
            os.makedirs(empty)
            def run(out, path=None):
                env = dict(os.environ, PATH=path) if path is not None else None
                r = subprocess.run([autodesk2sc.tool(), part, '-o', os.path.join(tmp, out), '--cache', cache], capture_output=True, text=True, env=env)
                report = os.path.join(tmp, out, 'verbinder.report.json')
                return r.returncode, json.load(open(report)) if os.path.exists(report) else None
            status, first = run('a')
            self.assertEqual((status, first['reference']['verdict']), (0, 'exact'))
            self.assertEqual(len(glob.glob(os.path.join(cache, '*.json'))), 2)      # the script and the STEP
            self.assertEqual(os.listdir(os.path.join(tmp, 'a')).count('running'), 0)
            self.assertEqual(run('b', path=empty), (0, first))      # no solidcraft-cli to ask: all from the cache
            for kept in glob.glob(os.path.join(cache, '*.json')): os.rename(kept, kept[:-5] + '.timeout')
            self.assertEqual(run('c')[0], 4)


@unittest.skipIf(os.name == 'nt', 'the stub is a shell script')
class OnlyTimeouts(unittest.TestCase):
    """--only-timeouts runs the parts of the last report that ran out of time, and only them, and
    writes the reports again with their rows replaced; it refuses rows of another importer."""
    REPORT = {'release': {'year': 2024}, 'loss': [], 'rebuild': {'ok': True}, 'reference': {'kind': 'stored solid', 'verdict': 'exact', 'differences': []}}

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory(); self.addCleanup(self.tmp.cleanup)
        t = self.tmp.name
        self.parts, self.out, self.calls, self.slow = os.path.join(t, 'parts'), os.path.join(t, 'out'), os.path.join(t, 'calls'), os.path.join(t, 'slow')
        os.makedirs(self.parts)
        for name in ('a.ipt', 'b.ipt', 'heavy.ipt', 'plug.ipt'): open(os.path.join(self.parts, name), 'wb').close()
        open(self.slow, 'w').close()
        # heavy.ipt is slow on the script route and plug.ipt on the plugin's while the file `slow` is there
        self.tool = stub(t, 'n=$(basename "$1" .ipt); echo "$n $2" >> %s\n'
                            'if [ "$2" = --as-plugin ]; then d=$4; [ "$n" = plug ] && [ -e %s ] && sleep 60\n'
                            '  mkdir -p "$d"; echo \'{"gives": "history", "reason": "exact"}\' > "$d/$n.plugin.json"; exit 0; fi\n'
                            '[ "$n" = heavy ] && [ -e %s ] && sleep 60\n'
                            'mkdir -p "$3"; echo \'%s\' > "$3/$n.report.json"\n' % (self.calls, self.slow, self.slow, json.dumps(self.REPORT)))
        self.env = os.environ.get('AUTODESK2SC'); os.environ['AUTODESK2SC'] = self.tool
        self.addCleanup(lambda: os.environ.pop('AUTODESK2SC') if self.env is None else os.environ.update(AUTODESK2SC=self.env))

    def run_check(self, *more, timeout=2, cache=False):
        check.main([self.parts, '--out', self.out, '--no-pictures', '--jobs', '4', '--timeout', str(timeout)] + ([] if cache else ['--no-cache']) + list(more))
        with open(os.path.join(self.out, 'check-report.json')) as f: return {r['part']: r for r in json.load(f)}

    def test_what_a_retry_marks_holds_for_the_runs_after_it(self):
        """The marks are cleared once in a run, before its parts: those the parts' retry sets are
        there after the assemblies', and the next run does not start those routes."""
        cache = os.path.join(self.tmp.name, 'cache', 'build'); os.makedirs(cache)
        open(os.path.join(self.parts, 'x.iam'), 'wb').close()
        def run_all(paths, tops, out, *more, **named):
            return [{'assembly': os.path.basename(p), 'file': p, 'set': 'files', 'result': 'ASSEMBLY EXACT', 'differences': [], 'left_out': {}, 'loss_codes': {},
                     'bodies': {}, 'seconds': 1, 'totals': {'occurrences': 2, 'placed': 2}} for p in paths], 0, {}
        marks = lambda: sorted(m for m in os.listdir(cache) if m.endswith('.timeout'))
        with unittest.mock.patch.object(check, 'answers_folder', return_value=cache), unittest.mock.patch.object(check.check_assembly, 'run_all', run_all):
            self.run_check(cache=True)
            self.assertEqual(marks(), [])                    # a plain run marks no file
            self.run_check('--only-timeouts', cache=True)
            self.assertEqual(len(marks()), 3)                # heavy: both routes; plug: the plugin's
            os.remove(self.calls)
            rows = self.run_check(cache=True)                # (a longer limit would ask again)
        with open(self.calls) as f: self.assertEqual(sorted(l.strip() for l in f), ['a --as-plugin', 'a -o', 'b --as-plugin', 'b -o', 'plug -o'])
        self.assertEqual((rows['heavy.ipt']['result'], rows['plug.ipt']['result'], rows['plug.ipt']['plugin']['gives']), ('TIMEOUT', 'EXACT', 'not known'))
        self.assertIn('not tried again until the next retry', rows['heavy.ipt']['differences'][0])
        self.assertEqual(len(marks()), 3)

    def test_only_the_parts_that_ran_out_of_time_run_again(self):
        first = self.run_check()
        self.assertEqual(first['heavy.ipt']['result'], 'TIMEOUT')
        self.assertEqual((first['plug.ipt']['result'], first['plug.ipt']['plugin']['gives']), ('EXACT', 'not known'))
        self.assertEqual([check.timed_out(first[p]) for p in sorted(first)], [False, False, True, True])
        os.remove(self.slow); os.remove(self.calls)
        again = self.run_check('--only-timeouts', timeout=30)
        with open(self.calls) as f: self.assertEqual(sorted({l.split()[0] for l in f}), ['heavy', 'plug'])
        self.assertEqual((again['heavy.ipt']['result'], again['plug.ipt']['plugin']['gives']), ('EXACT', 'history'))
        self.assertEqual((again['a.ipt'], again['b.ipt']), (first['a.ipt'], first['b.ipt']))
        with open(os.path.join(self.out, 'check-report.md')) as f: md = f.read()
        self.assertIn('4 parts: 4 EXACT', md); self.assertIn('plugin would give: 4 history', md)
        with open(os.path.join(self.out, 'check-report.html')) as f: self.assertIn('4 Inventor parts', f.read())
        with open(os.path.join(self.out, 'check-run.log')) as f: log = f.read()
        self.assertTrue(log.startswith('# check: 2 parts, only the timeouts of the last report (4 parts), '), log)
        self.assertIn('retried 2 parts that ran out of time: 2 no longer do, 0 still do', log)
        with open(os.path.join(self.out, 'check-report.run.json')) as f: run = json.load(f)
        self.assertEqual((run['importer'], run['timeout'], run['parts'], run['retries'][0]['parts']), (check.importer_hash(), 2, 4, 2))
        # nothing ran out of time now: nothing runs, the reports stay the same
        os.remove(self.calls)
        self.assertEqual(self.run_check('--only-timeouts'), again)
        self.assertFalse(os.path.exists(self.calls))

    def test_each_part_and_the_run_carry_their_time(self):
        """Where a run's time went is read from its rows: each route's seconds, and the phase's in the record."""
        first = self.run_check()
        self.assertGreaterEqual(first['heavy.ipt']['seconds'], 2)       # killed at the limit
        self.assertLess(first['a.ipt']['seconds'], 2)
        self.assertGreaterEqual(first['plug.ipt']['plugin']['seconds'], 1)      # the plugin's route, apart from the script's
        self.assertLess(first['plug.ipt']['seconds'], 2)
        with open(os.path.join(self.out, 'check-report.run.json')) as f: run = json.load(f)
        self.assertGreaterEqual(run['seconds'], 2); self.assertIn('started', run)
        with open(os.path.join(self.out, 'check-report.md')) as f: md = f.read()
        self.assertIn('Time per part: median ', md)
        self.assertIn('the 2 at the limit took ', md)
        with open(os.path.join(self.out, 'check-run.log')) as f: self.assertIn('time per part: median ', f.read())
        os.remove(self.slow)
        self.run_check('--only-timeouts', timeout=30)
        with open(os.path.join(self.out, 'check-report.run.json')) as f: again = json.load(f)
        self.assertEqual((again['seconds'], again['started']), (run['seconds'], run['started']))      # the full run's
        self.assertIn('seconds', again['retries'][0])

    def test_rows_without_a_time_are_left_out_of_the_times(self):
        self.assertEqual(check.times([{'result': 'EXACT'}], 300), '')       # a report written before the time was kept
        rows = [{'result': 'EXACT', 'seconds': 0.1}] * 99 + [{'result': 'TIMEOUT', 'seconds': 300.0, 'plugin': {'seconds': 0.0}}]
        self.assertEqual(check.times(rows, 300), 'time per part: median 0.10 s, 90 % 0.1 s, max 300 s; 310 s in all, 97 % of it in the slowest 1; the 1 at the limit took 300 s')

    def test_rows_of_another_importer_or_set_are_not_mixed(self):
        self.run_check()
        with open(self.tool, 'a') as f: f.write('# another build\n')
        with self.assertRaises(SystemExit) as e: self.run_check('--only-timeouts')
        self.assertIn('another importer binary', str(e.exception.code))
        self.run_check()
        open(os.path.join(self.parts, 'c.ipt'), 'wb').close()
        with self.assertRaises(SystemExit) as e: self.run_check('--only-timeouts')
        self.assertIn('another set of parts', str(e.exception.code))
        self.run_check()
        with self.assertRaises(SystemExit) as e: self.run_check('--only-timeouts', '--no-document')
        self.assertIn('plugin column', str(e.exception.code))
        os.remove(os.path.join(self.out, 'check-report.run.json'))
        with self.assertRaises(SystemExit) as e: self.run_check('--only-timeouts')
        self.assertIn('check-report.run.json', str(e.exception.code))


class Kinds(unittest.TestCase):
    """A run checks the assemblies after the parts and reports each kind apart, by its title, never
    in one total; --only-timeouts checks again only the assemblies that ran out of time (the
    assemblies' own check is tests/test_check_assembly.py: here it is a stand-in)."""
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory(); self.addCleanup(self.tmp.cleanup)
        t = self.tmp.name
        self.files, self.out = os.path.join(t, 'files'), os.path.join(t, 'out')
        os.makedirs(os.path.join(self.files, 'OldVersions'))
        for name in ('a.ipt', 'x.iam', 'y.iam', os.path.join('OldVersions', 'x.iam')): open(os.path.join(self.files, name), 'wb').close()
        tool = stub(t, 'n=$(basename "$1" .ipt); mkdir -p "$3"; echo \'%s\' > "$3/$n.report.json"\n' % json.dumps(OnlyTimeouts.REPORT))
        env = os.environ.get('AUTODESK2SC'); os.environ['AUTODESK2SC'] = tool
        self.addCleanup(lambda: os.environ.pop('AUTODESK2SC') if env is None else os.environ.update(AUTODESK2SC=env))
        self.slow, self.calls = {'y.iam'}, []
        real = check.check_assembly.run_all
        check.check_assembly.run_all = self.run_all
        self.addCleanup(lambda: setattr(check.check_assembly, 'run_all', real))

    def run_all(self, paths, tops, out, jobs, timeout, cache=None, say=print, keep=False, plugin=False, numbers=None, recheck=False, retry=False, confirm=False):
        self.calls.append((list(numbers), [os.path.basename(p) for p in paths], plugin))
        rows = []
        for p in paths:
            r = {'assembly': os.path.basename(p), 'file': p, 'set': 'files', 'result': 'TIMEOUT' if os.path.basename(p) in self.slow else 'ASSEMBLY EXACT',
                 'differences': [], 'left_out': {}, 'loss_codes': {}, 'bodies': {}, 'seconds': 1, 'totals': {'occurrences': 2, 'placed': 2}}
            say('%-20s %5.0f s  %s' % (r['result'], 1, r['assembly'])); rows.append(r)
        return rows, 0, {}

    def run_check(self, *more):
        with contextlib.redirect_stdout(io.StringIO()):
            check.main([self.files, '--out', self.out, '--no-cache', '--no-pictures', '--no-document', '--jobs', '2'] + list(more))
        read = lambda name: open(os.path.join(self.out, name), encoding='utf-8').read()
        return read('check-report.md'), read('check-report.html'), json.loads(read('check-report.json')), json.loads(read('check-assemblies.json'))

    def test_both_kinds_apart(self):
        md, page, parts, asm = self.run_check()
        lines = md.splitlines()
        self.assertEqual(lines[2], 'Parts (.ipt): 1 parts: 1 EXACT')
        self.assertEqual(lines[4], 'Assemblies (.iam): 2 assemblies: 1 ASSEMBLY EXACT, 1 TIMEOUT')      # OldVersions left out
        self.assertLess(md.index('## Parts (.ipt)'), md.index('## Assemblies (.iam)'))
        self.assertNotIn('3 ', lines[2] + lines[4])                     # no total over both
        self.assertEqual([r['part'] for r in parts], ['a.ipt'])          # check-report.json stays the parts' list
        self.assertEqual([r['assembly'] for r in asm], ['x.iam', 'y.iam'])
        self.assertIn('<h2 id="parts"', page); self.assertIn('<h2 id="assemblies"', page)
        self.assertIn('<a href="#assemblies"><b>Assemblies (.iam)</b></a>: 2 assemblies: 1 ASSEMBLY EXACT, 1 TIMEOUT', page)
        log = open(os.path.join(self.out, 'check-run.log')).read()
        self.assertTrue(log.startswith('# check: 1 parts (then 2 assemblies), '), log)
        self.assertIn('report: ', log)                                   # the parts' log is finished before the assemblies start
        record = json.load(open(os.path.join(self.out, 'check-assemblies.run.json')))
        self.assertEqual((record['importer'], record['plugin'], record['assemblies'], record['sample']), (check.importer_hash(), False, 2, False))
        self.assertEqual(json.load(open(os.path.join(self.out, 'check-report.run.json')))['assemblies'], 2)
        # only the assembly that ran out of time is checked again, under its own number
        self.slow, self.calls = set(), []
        md, page, parts, again = self.run_check('--only-timeouts')
        self.assertEqual(self.calls, [([1], ['y.iam'], False)])
        self.assertEqual([r['result'] for r in again], ['ASSEMBLY EXACT'] * 2)
        self.assertEqual(again[0], asm[0])
        self.assertIn('Assemblies (.iam): 2 assemblies: 2 ASSEMBLY EXACT', md)
        record = json.load(open(os.path.join(self.out, 'check-assemblies.run.json')))
        self.assertEqual((record['retries'][0]['assemblies'], record['retries'][0]['still']), (1, 0))
        # their rows are not mixed with those of another plugin setting
        with self.assertRaises(SystemExit) as e: self.run_check('--only-timeouts', '--plugin')
        self.assertIn('plugin column setting (--plugin)', str(e.exception.code))

    def test_without_assemblies(self):
        md, page, parts, asm = self.run_check()
        md = self.run_check('--no-assemblies')[0]
        self.assertIn('Assemblies (.iam): not checked in this run (--no-assemblies)', md)
        self.assertNotIn('## Assemblies', md)
        self.calls = []
        self.run_check('--only-assemblies', '--assembly-sample', '1')
        self.assertEqual(len(self.calls[0][1]), 1)
        self.assertTrue(json.load(open(os.path.join(self.out, 'check-assemblies.run.json')))['sample'])


def untimed(v):
    """A reply of solidcraft-cli without its timings (`ms`)."""
    if isinstance(v, dict): return {k: untimed(x) for k, x in v.items() if k != 'ms'}
    if isinstance(v, list): return [untimed(x) for x in v]
    return v


def other_component(c, emit):
    """Other properties of the part's component: free ones and fields (a document's in its `metadata`)."""
    c['properties'] = {'Designer': 'Somebody Else'}
    (c if emit == 'script' else c.setdefault('metadata', {})).update(material='Steel', description='other')


def no_component(c, emit):
    """None (a script's command must set something: it clears the material)."""
    for k in ('properties', 'material', 'part_number', 'description', 'revision', 'metadata'): c.pop(k, None)
    if emit == 'script': c['material'] = ''


@unittest.skipUnless(shutil.which('solidcraft-cli'), 'needs solidcraft-cli')
class CacheKey(unittest.TestCase):
    """The key of a kept answer leaves the file properties out (`autodesk2sc --cache-key`), the
    design's and the part component's: proven here that SolidCraft answers the same with other
    properties, apart from the timings. The script keeps its metadata commands (with other
    values or none), so step numbers stay."""
    PARTS = ('bar.ipt', 'seitenteil.ipt', 'verbinder.ipt', os.path.join('nist', 'INV_nist_ftc_11_asme1_2021.ipt'))

    def test_other_file_properties_give_the_same_answer_and_key(self):
        import autodesk2sc
        with tempfile.TemporaryDirectory() as tmp:
            for part in self.PARTS:
                name = os.path.splitext(os.path.basename(part))[0]
                for emit in ('script', 'document'):
                    subprocess.run([autodesk2sc.tool(), os.path.join(ROOT, 'tests', 'fixtures', part), '--no-run', '--emit', emit, '-o', tmp], capture_output=True, check=True)
                    src = os.path.join(tmp, name + ('.json' if emit == 'script' else '.document.json'))
                    with open(src, encoding='utf-8') as f: original = json.load(f)
                    meta = lambda v: v[0]['params'] if emit == 'script' else v
                    self.assertIn('metadata' if emit == 'document' else 'values', meta(original), part)
                    # the component's properties: a script's component.metadata.set, a document's
                    # component's own metadata and free properties
                    if emit == 'script':
                        at = [c['command'] for c in original].index('component.metadata.set')
                        own = lambda v: v[at]['params']
                    else:
                        own = lambda v: v['components'][0]
                    self.assertIn('properties', own(original), part)
                    variants = []
                    for n, change in enumerate((lambda m: m.update(values=dict(m['values'], author='Somebody Else', description='other')) if emit == 'script' else m['metadata'].update(author='Somebody Else'),
                                                lambda m: m.update(values={}) if emit == 'script' else m.pop('metadata'),
                                                lambda v: other_component(own(v), emit),
                                                lambda v: no_component(own(v), emit))):
                        v = json.loads(json.dumps(original)); change(meta(v) if n < 2 else v)
                        path = os.path.join(tmp, '%s.%d.%s.json' % (name, n, emit))
                        with open(path, 'w', encoding='utf-8') as f: json.dump(v, f, indent=1)
                        variants.append(path)
                    keys = subprocess.run([autodesk2sc.tool(), '--cache-key', 'run ' + emit, src] + variants, capture_output=True, text=True, check=True).stdout.split('\n')
                    self.assertEqual(len({k.split(' ')[0] for k in keys if k}), 1, (part, emit, keys))
                    answers = [self.answer(tmp, p, emit) for p in [src] + variants]
                    for got in answers[1:]: self.assertEqual(got, answers[0], (part, emit))

    def answer(self, tmp, path, emit):
        """What the check reads of solidcraft-cli's answer: the exit status, the error and the
        measuring reply of the design it saved (script), or the reply for the document."""
        if emit == 'document':
            r = subprocess.run([check.autodesk2sc.CLI, 'eval', path], capture_output=True, text=True, cwd=tmp)
            return r.returncode, untimed(json.loads(r.stdout)) if r.returncode == 0 else r.stderr
        design = path[:-5] + '.sc'
        r = subprocess.run([check.autodesk2sc.CLI, 'run', path, '--save', design, '--quiet'], capture_output=True, text=True, cwd=tmp)
        if r.returncode: return r.returncode, r.stderr
        e = subprocess.run([check.autodesk2sc.CLI, 'eval', design], capture_output=True, text=True, cwd=tmp)
        return 0, untimed(json.loads(e.stdout))


if __name__ == '__main__':
    unittest.main()
