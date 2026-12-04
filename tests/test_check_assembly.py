"""The check of an assembly (tools/check_assembly.py), on a plan made by hand from the project's
own fixture parts (`autodesk2sc PLAN.json --plan`; no Inventor assembly made for the project exists):
three parts (one of them twice, from two files of one name), one placed three times, a nested sub-assembly placed twice, one occurrence
suppressed (not placed, not incomplete), one of a part whose file is not there (left out:
INCOMPLETE). A transform changed in the document after it was written must be found (DIFFERS),
by measuring and by the placements alone. With `plugin` the design of the plugin's code
(`--as-plugin`) is checked the same way beside it. Needs the built `autodesk2sc` and solidcraft-cli
(about a minute)."""
import hashlib, json, os, sys, tempfile, threading, time, unittest, unittest.mock
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, os.path.join(ROOT, 'tools'))
sys.path.insert(0, os.path.join(ROOT, 'tests'))
import check_assembly

FIX = os.path.join(ROOT, 'tests', 'fixtures')
RX = [[1, 0, 0], [0, 0, -1], [0, 1, 0]]          # 90 degrees about x
RZ = [[0, -1, 0], [1, 0, 0], [0, 0, 1]]          # 90 degrees about z


def plan(missing=True):
    top = [{'name': 'bar:1', 'part': 'bar', 'grounded': True},
           {'name': 'bar:2', 'part': 'bar', 'rotation': RX, 'translation_mm': [0, 0, 500]},
           {'name': 'bar:3', 'part': 'bar', 'translation_mm': [0, 400, 0]},
           {'name': 'verbinder:1', 'part': 'verb', 'translation_mm': [-50, -300, 0]},
           {'name': 'verbinder:2', 'part': 'verb', 'suppressed': True},
           # a second part of the same name: SolidCraft calls its body `verbinder (2)`
           {'name': 'other:1', 'part': 'verb2', 'translation_mm': [300, -300, 0]},
           {'name': 'sub:1', 'assembly': 1},
           {'name': 'sub:2', 'assembly': 1, 'rotation': RZ, 'translation_mm': [10, 20, 30]}]
    if missing: top.append({'name': 'gone:1', 'part': 'gone'})
    return {'parts': {'bar': os.path.join(FIX, 'bar.ipt'), 'seit': os.path.join(FIX, 'seitenteil.ipt'),
                      'verb': os.path.join(FIX, 'verbinder.ipt'),
                      'verb2': os.path.join(FIX, 'verbinder.ipt'), 'gone': 'not-there.ipt'},
            'assemblies': [{'name': 'top', 'occurrences': top},
                           {'name': 'sub', 'occurrences': [{'name': 'seitenteil:1', 'part': 'seit'},
                                                           {'name': 'deeper:1', 'assembly': 2, 'translation_mm': [0, 0, 100]}]},
                           {'name': 'deeper', 'occurrences': [{'name': 'seitenteil:1', 'part': 'seit', 'rotation': RX}]}]}


def shift_bar2(folder):
    """Moves bar:2 by 5 mm in the written document: the check must not agree with it."""
    doc = os.path.join(folder, 'plan.document.json')
    with open(doc) as f: d = json.load(f)
    o = next(o for o in d['occurrences'] if o['name'] == 'bar:2')
    o['transform'][3][0] += 5
    with open(doc, 'w') as f: json.dump(d, f)


class AssemblyCheck(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.tmp = tempfile.TemporaryDirectory()
        cls.checker = check_assembly.Checker(jobs=4, timeout=300, cache=os.path.join(cls.tmp.name, 'cache'))
        cls.n = 0

    @classmethod
    def tearDownClass(cls): cls.tmp.cleanup()

    def check(self, missing=True, after_write=None, checker=None, change=None):
        AssemblyCheck.n += 1
        d = os.path.join(self.tmp.name, 'p%d' % self.n); os.makedirs(d)
        path = os.path.join(d, 'plan.json')
        p = plan(missing)
        if change: change(p)
        with open(path, 'w') as f: json.dump(p, f)
        return check_assembly.check(self.n, path, [d], os.path.join(self.tmp.name, 'out'), checker or self.checker, plan=True, after_write=after_write)

    def test_every_body_where_expected(self):
        r = self.check(missing=False)
        self.assertEqual(r['result'], 'ASSEMBLY EXACT', r)
        # 3 bar + 2 verbinder + 2 x (seitenteil + seitenteil below `deeper`)
        self.assertEqual(r['bodies'], {'expected': 9, 'measured': 9, 'placement_only': 0, 'not_compared': 0})
        self.assertEqual(r['left_out'], {})
        self.assertEqual(r['suppressed'], 1)
        for code in ('assembly-constraints', 'assembly-parts-as-solids', 'occurrence-suppressed'):
            self.assertIn(code, r['loss_codes'])
        self.assertNotIn('by_features', r)

    def test_a_process_ended_by_a_signal_is_no_result(self):
        """A solidcraft-cli the kernel ends (here: itself, by SIGKILL) gave no answer: the assembly is
        TIMEOUT with words that say so, nothing is kept, the timeout pass takes it, and a retry
        that ends again holds the route with its own reason."""
        import check
        from test_check import killer
        folder = os.path.join(self.tmp.name, 'killer'); killer(folder)
        env = os.environ['PATH']; os.environ['PATH'] = folder + os.pathsep + env
        self.addCleanup(lambda: os.environ.update(PATH=env))
        cache = os.path.join(self.tmp.name, 'ended-cache', 'assemblies')      # as tools/check.py gives it
        d = os.path.join(self.tmp.name, 'ended'); os.makedirs(d)
        path = os.path.join(d, 'plan.json')
        with open(path, 'w') as f: json.dump(plan(False), f)
        run = lambda **more: check_assembly.check(1, path, [d], os.path.join(d, 'out'), check_assembly.Checker(jobs=2, timeout=300, cache=cache, **more), plan=True)
        r = run(plugin=True)
        self.assertEqual(r['result'], 'TIMEOUT', r)
        self.assertEqual(r['differences'], ["no result: SolidCraft's process was ended by signal 9 (out of memory at the run's cap?)"])
        self.assertEqual(r['plugin']['result'], 'TIMEOUT')
        self.assertTrue(os.path.exists(os.path.join(folder, 'calls')))
        self.assertEqual([f for _d, _s, fs in os.walk(cache) for f in fs], [])      # no answer kept, nothing marked
        self.assertTrue(check.assembly_timed_out(r))
        self.assertIn('1 TIMEOUT (1 of them a process ended by a signal, 0 out of time)', check_assembly.summary([r]))
        # in a retry: marked with its reason, held back until the next retry
        r = run(retry=True)
        self.assertEqual(r['result'], 'TIMEOUT')
        os.remove(os.path.join(folder, 'calls'))
        r = run()
        self.assertEqual(r['differences'], [check_assembly.ENDED_AGAIN])
        self.assertFalse(os.path.exists(os.path.join(folder, 'calls')))
        self.assertTrue(check.assembly_timed_out(r))
        check.clear_marks(os.path.dirname(cache), 300, retry=True, keep_parts=True)
        self.assertEqual(os.listdir(cache), [])

    def test_a_part_changed_by_an_assembly_feature_is_not_exact(self):
        # the assembly stores the very solid of its part for verbinder:1, which the design places
        # (compared as every body), and for bar:3 a STEP text SolidCraft does not import: the
        # importer's own opening finds it, bar:3 is placed as its part's file holds it, and that
        # placement is not as the assembly shows it (INCOMPLETE, never EXACT)
        from test_assembly_design import NO_SOLID

        def changed(p):
            bad = os.path.join(self.tmp.name, 'no-solid.step')
            with open(bad, 'w') as f: f.write(NO_SOLID)
            p['assemblies'][0]['occurrences'][2]['changed'] = bad
            p['assemblies'][0]['occurrences'][3]['changed'] = os.path.join(FIX, 'verbinder.ipt')
            p['assemblies'][0]['features'] = [{'kind': 'Hole', 'number': 3, 'participants': [[3], [4]]},
                                              {'kind': 'Fillet Weld', 'number': 1, 'group': 'welds'}]
        r = self.check(missing=False, change=changed)
        self.assertEqual(r['result'], 'ASSEMBLY INCOMPLETE', r)
        f = r['by_features']
        self.assertEqual((f['placements'], f['placed'], f['differ'], f['equal']), (2, 1, 0, 0))
        self.assertEqual(list(f['not_compared']), ['the solid the assembly stores for it is not carried over (SolidCraft does not import it (STEP import: no bodies (the file has no solids)))'], f)
        self.assertEqual(r['bodies'], {'expected': 9, 'measured': 9, 'placement_only': 0, 'not_compared': 0})
        self.assertIn('1 placements changed by an assembly feature not compared', '; '.join(r['differences']))
        self.assertEqual(r['loss_codes'].get('assembly-feature-not-imported'), 2)
        text = '\n'.join(check_assembly.markdown([dict(r, set='test')], 300))
        self.assertIn('placed with the solid the assembly stores (compared as every body): 1', text)
        self.assertIn('- `%s`: 1 (1 occurrences)' % check_assembly.FEATURE_NOT_COMPARED, text)

    def test_an_occurrence_left_out_is_incomplete(self):
        r = self.check()
        self.assertEqual(r['result'], 'ASSEMBLY INCOMPLETE', r)
        self.assertEqual(r['left_out'], {'part-no-solid': 1})
        self.assertEqual(r['bodies']['measured'], 9)
        self.assertIn('1 occurrences left out: part-no-solid', r['differences'])

    def test_a_moved_placement_differs(self):
        r = self.check(missing=False, after_write=shift_bar2)
        self.assertEqual(r['result'], 'ASSEMBLY DIFFERS', r)
        text = '; '.join(r['differences'])
        self.assertIn('top:1/bar:2: the document places it', text)        # the placements
        self.assertIn('top:1/bar:2 (bar): centre of mass 5 mm', text)      # the measure

    def test_placement_only_still_finds_it(self):
        share, check_assembly.MEASURE_SHARE = check_assembly.MEASURE_SHARE, 0
        try:
            r = self.check(missing=False)
            self.assertEqual(r['result'], 'ASSEMBLY EXACT', r)
            self.assertEqual((r['bodies']['measured'], r['bodies']['placement_only']), (0, 9))
            self.assertIn('0 of 9 bodies measured, 9 placement only', r['notes'][0])
            r = self.check(missing=False, after_write=shift_bar2)
            self.assertEqual(r['result'], 'ASSEMBLY DIFFERS', r)
        finally:
            check_assembly.MEASURE_SHARE = share

    def test_what_is_measured_depends_on_the_assembly_alone(self):
        # the choice: from the bodies' costs, the parts' kept times and the document's size
        body = lambda part, cost: {'part': part, 'cost': cost}
        known = [body(0, 10), body(0, 10), body(1, 30), body(2, 50)]
        pick = lambda *a: [(e['part'], e['cost']) for e in check_assembly.choose(*a)]
        # 300 s less 5 s of opening: half of 295 s; one of each part before the second of part 0
        self.assertEqual(pick(known, 300, 0), [(0, 10), (1, 30), (2, 50), (0, 10)])
        # 160 s less 5 s and 4 s for a 1 MB document: half of 151 s
        self.assertEqual(pick(known, 160, 1e6), [(0, 10), (1, 30), (0, 10)])
        # a first run and one with the parts' measures kept give the same row, times aside
        cache = os.path.join(self.tmp.name, 'cold-cache')
        rows = [self.check(checker=check_assembly.Checker(jobs=4, timeout=300, cache=cache)) for _ in range(2)]
        timeless = lambda r: {k: v for k, v in r.items() if k not in ('seconds', 'wall_s', 'open_s', 'file', 'assembly')}
        self.assertEqual(timeless(rows[0]), timeless(rows[1]))

    def test_one_opening_serves_the_importers_proof_and_the_check(self):
        # an assembly with constraints to make (tests/test_assembly_constraints.py's plan): the
        # importer's opening that proves the joints also runs the check's commands, and the check
        # takes those replies; --recheck opens the design itself. Both give the same row, with a
        # cache and without
        import test_assembly_constraints
        timeless = lambda r: {k: v for k, v in r.items() if k not in ('seconds', 'wall_s', 'open_s', 'file', 'assembly')}
        rows, opened = [], []
        # (a second run on a cache is not compared: the joints SolidCraft saved come back from the
        # cache's text a last digit off, so its document is another; WORKING-NOTES)
        for i, (recheck, cache) in enumerate(((False, None), (True, None), (False, 'shared-cache'), (True, 'recheck-cache'))):
            checker = check_assembly.Checker(jobs=4, timeout=300, cache=cache and os.path.join(self.tmp.name, cache), recheck=recheck)
            AssemblyCheck.n += 1
            d = os.path.join(self.tmp.name, 'c%d' % i); os.makedirs(d)      # (paths of one length: the document holds them)
            path = os.path.join(d, 'plan.json')
            with open(path, 'w') as f: json.dump(test_assembly_constraints.PLAN, f)
            rows.append(check_assembly.check(self.n, path, [d], os.path.join(self.tmp.name, 'out'), checker, plan=True))
            work = checker.summary()
            opened.append((work['open']['calls'], work['open']['shared'], work['open']['kept'], work['prove']['calls']))
        self.assertEqual(rows[0]['result'], 'ASSEMBLY EXACT', rows[0])
        self.assertTrue(rows[0]['constraints']['written'] and rows[0]['joint_conflicts'] == 0, rows[0])
        for r in rows[1:]: self.assertEqual(timeless(r), timeless(rows[0]))
        # (the check's openings, the importer's replies taken, answers kept, the importer's --check-only calls)
        self.assertEqual(opened, [(0, 1, 0, 1), (1, 0, 0, 1), (0, 1, 0, 1), (1, 0, 0, 1)])
        # the importer's replies are taken only for the very document, commands and build
        folder = os.path.join(self.tmp.name, 'f'); os.makedirs(folder)
        doc, script = os.path.join(folder, 'd.json'), [check_assembly.NAMES_ONLY, check_assembly.JOINT_LIST]
        with open(doc, 'w') as f: f.write('{}')
        import hashlib
        sha = hashlib.sha256(b'{}').hexdigest()
        shared = {'document_sha256': sha, 'commands': script, 'build': 'b', 'replies': [{'bodies': []}, {'conflicts': []}], 'seconds': 1}
        with open(os.path.join(folder, 's.json'), 'w') as f: json.dump(shared, f)
        take = lambda **k: check_assembly.shared_replies(os.path.join(folder, 's.json'), k.get('sha', sha), k.get('script', script), k.get('build', 'b'))
        self.assertEqual(take(), ({'replies': shared['replies'], 'seconds': 1}, ''))
        self.assertEqual(take(sha='0' * 64), (None, 'of another document'))
        self.assertEqual(take(script=script[:1]), (None, 'of other commands'))
        self.assertEqual(take(build='c'), (None, 'of another SolidCraft build'))
        self.assertEqual(check_assembly.shared_replies(os.path.join(folder, 'none.json'), sha, script, 'b'), (None, 'no replies from the importer'))

    def test_an_assembly_that_runs_out_of_time_again_in_a_retry_is_marked(self):
        cache = os.path.join(self.tmp.name, 'retry-cache')
        path = os.path.join(FIX, 'bar.ipt')
        def late(): raise check_assembly.OutOfTime('slow')
        retry = check_assembly.Checker(jobs=1, timeout=300, cache=cache, retry=True)
        with self.assertRaises(check_assembly.OutOfTime): check_assembly.retried(retry, path, 'command line', late)
        # the next plain run: not tried, the reason said; another route is not concerned
        plain = check_assembly.Checker(jobs=1, timeout=300, cache=cache)
        with self.assertRaisesRegex(check_assembly.OutOfTime, 'ran out of time again when the timeouts of an earlier run were retried'):
            check_assembly.retried(plain, path, 'command line', lambda: None)
        check_assembly.retried(plain, path, 'plugin True', lambda: None)
        # a rebuilt importer: the mark holds until the next retry
        with unittest.mock.patch.object(check_assembly.autodesk2sc, 'tool', return_value=os.path.join(FIX, 'bar.ipt')):
            with self.assertRaisesRegex(check_assembly.OutOfTime, 'not tried again until the next retry'):
                check_assembly.retried(check_assembly.Checker(jobs=1, timeout=300, cache=cache), path, 'command line', lambda: None)
        # a plain run that runs out of time marks nothing whole
        with self.assertRaises(check_assembly.OutOfTime): check_assembly.retried(plain, path, 'plugin True', late)
        check_assembly.retried(plain, path, 'plugin True', lambda: None)

    def test_a_part_whose_measure_did_not_finish_is_not_compared(self):
        # its mark (an earlier run killed its measure): an answer that leaves its placements out, not kept,
        # instead of the assembly running out of time; a retry with --only-timeouts keeps the mark
        import check
        top = os.path.join(self.tmp.name, 'unfinished-cache'); cache = os.path.join(top, 'assemblies')
        step = os.path.join(self.tmp.name, 'slow.step')
        with open(step, 'w') as f: f.write('ISO-10303-21; slow')
        checker = check_assembly.Checker(jobs=1, timeout=300, cache=cache)
        key = 'part-' + hashlib.sha256(open(step, 'rb').read()).hexdigest()
        with open(os.path.join(cache, key + '.timeout'), 'w') as f: f.write('300')
        self.assertEqual(checker.part(step, check_assembly.Clock(300)), {'error': check_assembly.UNFINISHED})
        self.assertFalse(os.path.exists(os.path.join(cache, key + '.json')))
        with open(os.path.join(cache, 'design-x.timeout'), 'w') as f: f.write('300')
        check.clear_marks(top, 300, retry=True, keep_parts=True)
        self.assertEqual(sorted(os.listdir(cache)), ['design-x.tried', key + '.timeout'])      # the design is on its second attempt
        # the design's opening runs out again in that retry: confirmed, and kept by the retries after it;
        # the importer's own call is keyed by the file and is not
        retry = check_assembly.Checker(jobs=1, timeout=300, cache=cache, retry=True, confirm=True)
        retry._mark('design-x', 290); retry._mark('importer-y', 290, of_input=False); retry._mark('design-z', 100)
        self.assertEqual(sorted(os.listdir(cache)), ['design-x.confirmed', 'design-x.timeout', 'design-x.tried', 'importer-y.timeout', key + '.timeout'])
        check.clear_marks(top, 300, retry=True, keep_parts=True)
        self.assertEqual(sorted(os.listdir(cache)), ['design-x.confirmed', 'design-x.timeout', 'design-x.tried', key + '.timeout'])
        check.clear_marks(top, 300, retry=True)
        self.assertEqual(os.listdir(cache), [])

    def test_a_wait_on_a_measure_that_ran_out_and_marked_its_part_is_not_compared(self):
        # another assembly measured the same part at the same time and was killed after marking it
        top = os.path.join(self.tmp.name, 'wait-cache'); cache = os.path.join(top, 'assemblies'); os.makedirs(cache)
        checker = check_assembly.Checker(jobs=1, timeout=300, cache=cache)
        key, event = 'part-dd', [threading.Event(), None, None]
        checker.measuring[key] = event
        with open(os.path.join(cache, key + '.timeout'), 'w') as f: f.write('290')
        event[0].set()
        self.assertEqual(checker._part('wire.step', key, check_assembly.Clock(300)), {'error': check_assembly.UNFINISHED})
        os.remove(os.path.join(cache, key + '.timeout'))
        with self.assertRaises(check_assembly.OutOfTime): checker._part('wire.step', key, check_assembly.Clock(300))

    def test_parts_refused_alone_are_named_for_the_importer(self):
        memo = {'part-aa': {'error': 'x.step: the operation failed: STEP import: no bodies (solid #5: pcurves failed)'},
                'part-bb': {'error': 'y: no volume (not closed or not consistently oriented)', 'listed': 1, 'names': ['y']},
                'part-cc': {'bodies': [], 'seconds': 1}}
        self.assertEqual(check_assembly.refused_alone(memo), {'aa': 'STEP import: no bodies (solid #5: pcurves failed)'})
        folder = os.path.join(self.tmp.name, 'refused'); os.makedirs(folder)
        self.assertIsNone(check_assembly.write_refused(folder, {'part-cc': memo['part-cc']}, {'loss': []}))
        with open(check_assembly.write_refused(folder, memo, {'loss': []})) as f: self.assertEqual(json.load(f), {'parts': {'aa': 'STEP import: no bodies (solid #5: pcurves failed)'}})
        # a design over the open limit is refused for its size first: no part left out before
        self.assertIsNone(check_assembly.write_refused(folder, memo, {'loss': [{'code': 'design-over-open-limit'}]}))

    def test_the_wait_for_a_slot_is_no_part_of_an_inputs_time(self):
        # one slot, two commands of 1 s: the second waits for the first, and its time is still its own
        checker, clock, got = check_assembly.Checker(jobs=1, timeout=300), check_assembly.Clock(300), []
        one = lambda: got.append(checker.run([sys.executable, '-c', 'import time; time.sleep(1)'], clock, kind='measure'))
        threads = [threading.Thread(target=one) for _ in range(2)]
        started = time.time()
        for t in threads: t.start()
        for t in threads: t.join()
        self.assertGreaterEqual(time.time() - started, 2)
        for ran, seconds in got:
            self.assertEqual(ran[0], 0)
            self.assertTrue(1 <= seconds < 1.9, seconds)
        # the run's tally: two processes, their seconds, nothing kept; said in one line
        work = checker.summary()
        self.assertEqual((work['measure']['calls'], work['measure']['kept'], work['open']['calls']), (2, 0, 0))
        self.assertEqual(check_assembly.work_line(dict(work, measure=dict(work['measure'], seconds=2)), 1, 4),
                         'where the time went: SolidCraft opened 0 designs in 0 s, 0 s CPU (0 more kept), measured 2 parts alone in 2 s, 0 s CPU (0 more kept), '
                         'the importer wrote 0 designs (--no-run) in 0 s, 0 s CPU, wrote and opened 0 (--check-only) in 0 s, 0 s CPU, '
                         'wrote 0 as the plugin (--as-plugin) in 0 s, 0 s CPU; the 1 slots were busy 50 % of 4 s')
        # the CPU seconds of a process are its own, not the wall clock's
        busy = checker.run([sys.executable, '-c', 'import time\nt = time.process_time()\nwhile time.process_time() - t < 0.3: pass'], clock, kind='open')
        self.assertEqual(busy[0][0], 0)
        self.assertGreater(checker.work['open']['cpu'], 0.25)
        # over its limit: killed with its process group, no reply
        ran, seconds = checker.run([sys.executable, '-c', 'import time; time.sleep(30)'], clock, limit=0.5, kind='open')
        self.assertIsNone(ran); self.assertLess(seconds, 5)
        self.assertEqual(check_assembly.work_line({}, 1, 1), '')
        # out of the assembly's time before it starts: not run, no seconds (nothing to mark it by)
        self.assertEqual(checker.run(['true'], check_assembly.Clock(0)), (None, 0.0))

    def test_a_placed_body_is_judged_by_the_rule_of_the_parts_check(self):
        # a 10 mm cube alone: 1000 mm³, 600 mm²; placed at the origin
        cube = {'volume': 1000.0, 'area': 600.0, 'center': [5, 5, 5], 'bbox': [[0, 0, 0], [10, 10, 10]]}
        exp = dict(cube, box=cube['bbox'], axis_turn=True)
        # an exact stored solid: nothing widened
        self.assertIsNone(check_assembly.widened_limits(exp, cube, {'tolerance_mm': 0.0}))
        # one approximated net of 50 mm² at 0.01 mm (as oracle's test): 0.5 mm³, 0.3 mm², 0.5/1000·10√3 mm, box 0.01
        wide = check_assembly.widened_limits(exp, cube, {'tolerance_mm': 0.01, 'approximated_mm3': 0.5, 'gap_mm': 0.0})
        self.assertAlmostEqual(wide['volume'], 0.5); self.assertAlmostEqual(wide['area'], 0.3)
        self.assertAlmostEqual(wide['com'], 0.0005 * 300 ** 0.5); self.assertAlmostEqual(wide['box'], 0.01)
        exp['wide'] = wide
        got = lambda **k: dict(cube, **k)
        self.assertEqual(check_assembly.judge(exp, got())[0], 'exact')
        # 1e-5 off: beyond the exact 1e-6, within the solid's tolerance
        self.assertEqual(check_assembly.judge(exp, got(volume=1000.01))[0], 'within tolerance')
        self.assertEqual(check_assembly.judge(exp, got(volume=1000.6))[0], 'differs')
        self.assertEqual(check_assembly.judge(dict(exp, wide=None), got(volume=1000.01))[0], 'differs')
        # a body SolidCraft cannot measure where it stands is not compared, with its words
        self.assertEqual(check_assembly.judge(exp, got(volume=None, area=None, center=None, error='step control')), ('not measurable', ['step control']))

    def test_the_box_of_a_body_with_spline_faces_has_a_slack_of_its_own(self):
        # `Canopy` (WORKING-NOTES): alone SolidCraft's box ends 3.65e-3 mm below the body's top, in
        # the design, 15 mm higher, at it; volume, area and centre of mass agree
        alone = {'volume': 206390.4278, 'area': 36276.4203, 'center': [-0.38, -127.38, 38.38], 'bbox': [[-52.9156, -230.1447, 15.0015], [52.9159, -20.01, 54.99635]]}
        exp = dict(alone, center=[-0.38, 202.62, 53.38], box=check_assembly.moved_box([[1, 0, 0], [0, 1, 0], [0, 0, 1]], [0, 330, 15], alone['bbox']), axis_turn=True)
        got = dict(alone, center=exp['center'], bbox=[[-52.9156, 99.8553, 30.0015], [52.9159, 309.99, 70.0]])
        how, d = check_assembly.judge(exp, got)
        self.assertEqual(how, 'differs'); self.assertIn('bbox only', d[0])
        slack = dict(exp, box_slack=check_assembly.BOX_SPLINE * 238.7)
        self.assertEqual(check_assembly.judge(slack, got), ('exact', []))
        self.assertTrue(check_assembly.box_slack_used(slack, got))
        self.assertFalse(check_assembly.box_slack_used(slack, dict(got, bbox=exp['box'])))
        self.assertIn('1 bodies with spline faces', check_assembly.box_note(1))
        # the slack is of the box alone, and of a share of the body's size: a body turned about its
        # centre, 0.1 mm off in its box, differs, and so does what volume, area and centre decide
        self.assertEqual(check_assembly.judge(slack, dict(got, bbox=[[-52.9156, 99.8553, 30.0015], [52.9159, 309.99, 70.1]]))[0], 'differs')
        self.assertEqual(check_assembly.judge(slack, dict(got, volume=206391.0))[0], 'differs')
        self.assertEqual(check_assembly.judge(slack, dict(got, area=36277.0))[0], 'differs')
        self.assertEqual(check_assembly.judge(slack, dict(got, center=[-0.38, 202.62, 53.39]))[0], 'differs')
        # not for a body built by its part's history: the parts' check decided that one
        self.assertEqual(check_assembly.judge(dict(slack, by_history=True), got)[0], 'differs')
        # a turn that maps no axis onto an axis: the body lies in the moved box, with that slack
        inside = dict(slack, axis_turn=False)
        self.assertEqual(check_assembly.judge(inside, got)[0], 'exact')
        self.assertEqual(check_assembly.judge(dict(inside, box_slack=0.0), got)[0], 'differs')
        # which files: those with a spline face
        with tempfile.TemporaryDirectory() as tmp:
            for name, text in (('s.step', "#1=(BOUNDED_SURFACE()B_SPLINE_SURFACE(5,2,((#2))))"), ('p.step', "#1=PLANE('',#2);#3=B_SPLINE_CURVE_WITH_KNOTS('',3,(#4));")):
                with open(os.path.join(tmp, name), 'w') as f: f.write(text)
            self.assertEqual([check_assembly.spline_faces(os.path.join(tmp, n)) for n in ('s.step', 'p.step', 'none.step')], [True, False, False])

    def test_a_placement_is_found_by_the_name_solidcraft_gives_its_body(self):
        ids = {'285/727': 'top:1/hex:2'}
        self.assertEqual(check_assembly.placement_named('pin (top:1/pin:2)', 'pin', ids), 'top:1/pin:2')
        self.assertEqual(check_assembly.placement_named('"pin"@occ[285/727]', 'pin', ids), 'top:1/hex:2')
        self.assertIsNone(check_assembly.placement_named('pin', 'pin', ids))
        self.assertIsNone(check_assembly.placement_named('pin (2)x', 'pin', ids))
        self.assertIsNone(check_assembly.placement_named('"pin"@occ[1/2]', 'pin', ids))      # no such occurrence
        # a name with quotes is written with a backslash before each (`Kitbot 2026 with Bumpers.f3d`)
        hexnut = '1/2" Hex x 1-1/8" OD (Flanged)'
        self.assertEqual(check_assembly.placement_named('"1/2\\" Hex x 1-1/8\\" OD (Flanged)"@occ[285/727]', hexnut, ids), 'top:1/hex:2')
        self.assertEqual(check_assembly.placement_named(hexnut + ' (top:1/1/2" Hex x 1-1/8" OD (Flanged):2)', hexnut, ids), 'top:1/1/2" Hex x 1-1/8" OD (Flanged):2')
        self.assertIsNone(check_assembly.placement_named('"1/2" Hex x 1-1/8" OD (Flanged)"@occ[285/727]', hexnut, ids))

    def test_body_names_are_made_unique_as_solidcraft_does(self):
        # measured on SolidCraft 0.46.2 (WORKING-NOTES): six imports named P, P (5), P, P (5), P
        # (8 bodies), P (2) (8 bodies); a part alone names its bodies P, P (2), ...
        alone = lambda base, n: [base] + ['%s (%d)' % (base, i) for i in range(2, n + 1)]
        got = check_assembly.design_names([['P'], ['P (5)'], ['P'], ['P (5)'], alone('P', 8), alone('P (2)', 8)])
        self.assertEqual(got[:4], [['P'], ['P (5)'], ['P (2)'], ['P (5) (2)']])
        self.assertEqual(got[4], ['P (3)', 'P (4)', 'P (6)', 'P (7)', 'P (8)', 'P (9)', 'P (10)', 'P (11)'])
        self.assertEqual(got[5], ['P (2) (%d)' % i for i in range(2, 10)])
        # two files of one name, both of several bodies: never `X (2) (2)`
        self.assertEqual(check_assembly.design_names([alone('X', 2), alone('X', 2)]), [['X', 'X (2)'], ['X (3)', 'X (4)']])

    def test_a_part_not_measured_alone_still_takes_its_name(self):
        # two files of one name, the first one's body without a volume (not compared): its import
        # comes first in the design and takes the plain name, so the measured one's body is `P (2)`
        # (a corpus robot assembly: 7 bodies looked for under the wrong name, ASSEMBLY DIFFERS)
        I = [[1, 0, 0], [0, 1, 0], [0, 0, 1]]
        body = {'name': 'P', 'volume': 1.0, 'area': 6.0, 'center': [0, 0, 0], 'bbox': [[0, 0, 0], [1, 1, 1]]}
        answers = {'a.step': {'error': 'P: no volume', 'listed': 1, 'names': ['P']}, 'b.step': {'bodies': [body], 'seconds': 1}}

        class Fake:
            def part(self, step, clock, memo=None): return answers[os.path.basename(step)]
        rep = {'parts': [{'step': 'a.step'}, {'step': 'b.step'}],
               'instances': [{'part': 0, 'path': 'top:1/a:1', 'rotation': I, 'translation_mm': [0, 0, 0]},
                             {'part': 1, 'path': 'top:1/b:1', 'rotation': I, 'translation_mm': [0, 0, 0]}]}
        doc = {'features': [{'file': 'a.step'}, {'file': 'b.step'}]}
        expected = check_assembly.expect(rep, self.tmp.name, doc, Fake(), check_assembly.Clock(300))[4]
        self.assertEqual([(e['part'], e['definition']) for e in expected], [(1, 'P (2)')])

    def test_the_report(self):
        rows = [self.check(missing=False), self.check()]
        md = '\n'.join(check_assembly.markdown(rows, 300))
        self.assertIn('2 assemblies: 1 ASSEMBLY EXACT, 1 ASSEMBLY INCOMPLETE', md)
        self.assertIn('- `part-no-solid`: 1 (1 occurrences)', md)
        self.assertIn('- `assembly-constraints`: 2', md)
        self.assertIn('<h2 id="assemblies"', check_assembly.page(rows, 300))
        self.assertNotIn('plugin', md)
        # the tiny assembly run as tools/record_run.py records it: a block of its own
        import record_run
        b = record_run.measure_assemblies(rows, {})
        self.assertEqual((b['assemblies'], b['exact'], b['incomplete'], b['percent']['exact']), (2, 1, 1, 50.0))
        self.assertEqual((b['occurrences']['left_out'], b['occurrences']['suppressed'], b['occurrences']['left_out_by_reason']), (1, 2, {'part-no-solid': 1}))
        self.assertEqual((b['bodies']['measured'], b['bodies']['expected']), (18, 18))

    def test_what_the_plugin_would_give(self):
        both = check_assembly.Checker(jobs=4, timeout=300, cache=os.path.join(self.tmp.name, 'cache'), plugin=True)
        rows = [self.check(missing=False, checker=both), self.check(checker=both), self.check(missing=False, after_write=shift_bar2, checker=both)]
        self.assertEqual([r['result'] for r in rows], ['ASSEMBLY EXACT', 'ASSEMBLY INCOMPLETE', 'ASSEMBLY DIFFERS'])
        # the plugin's design is checked by the same rule, body by body
        self.assertEqual([r['plugin']['result'] for r in rows], ['ASSEMBLY EXACT', 'ASSEMBLY INCOMPLETE', 'ASSEMBLY DIFFERS'])
        self.assertEqual(rows[0]['plugin']['bodies'], {'expected': 9, 'measured': 9, 'placement_only': 0, 'not_compared': 0})
        self.assertEqual(rows[1]['plugin']['left_out'], {'part-no-solid': 1})
        self.assertEqual([r['plugin']['gives'] for r in rows], ['assembly'] * 3)
        self.assertIn('assembly-checked', rows[0]['plugin']['loss_codes'])
        md = '\n'.join(check_assembly.markdown(rows, 300))
        self.assertIn('the plugin would give: 1 ASSEMBLY EXACT, 1 ASSEMBLY INCOMPLETE, 1 ASSEMBLY DIFFERS', md)
        self.assertIn('| Assembly | Set | Result | Plugin would give | Differences or reasons | Seconds |', md)
        self.assertIn('| ASSEMBLY INCOMPLETE; 1 part-no-solid |', md)
        self.assertIn('the plugin would give: Assembly incomplete; 1 part-no-solid', check_assembly.page(rows, 300))


if __name__ == '__main__':
    unittest.main()
