"""The constraints of a design whose opening that made them was too slow, and the parts known to be
refused before the first opening (docs/inventor/MAPPING.md "Constraints and joints in the files of
sub-assemblies", "Checking an assembly"): the plans of tests/test_assembly_nested_time.py,
`autodesk2sc --check-only` against the stand-in tests/standin_refuses.py.

- an opening that made the constraints in more than budget::CONSTRAINTS_OPEN_MS: none is
  written, each one named with the seconds, and the design is not opened again for them;
- the same opening ending in a refusal: no opening more, its features answer for the design;
- a fast one: the constraints are asked as before (no such reason);
- `--refused FILE`: a part whose STEP text SolidCraft refused alone is left out before the first
  opening (part-solid-refused, "measured alone").
Needs the built `autodesk2sc` (seconds; no SolidCraft)."""
import hashlib, json, os, shutil, subprocess, sys, tempfile, unittest
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.dirname(HERE)); sys.path.insert(0, HERE)
import autodesk2sc
from test_assembly_nested import PLAN
from test_assembly_nested_time import TOP, run, reasons

SLOW = 'more than the 240 s within which constraints are written'


class SlowOpening(unittest.TestCase):
    def test_a_slow_opening_writes_none_and_opens_once(self):
        # two import features of 125 s: above the 240 s
        with tempfile.TemporaryDirectory() as tmp:
            calls, report = run(tmp, 125000, TOP, 'none')
        self.assertEqual(len(calls), 1, calls)
        self.assertEqual(report['check']['designs_opened'], 1)
        self.assertEqual(report['check']['constraints_open_s'], 250)
        c = report['totals']['constraints']
        self.assertEqual(c['written'], 0)
        slow = [r for r in reasons(report) if SLOW in r]
        self.assertEqual(len(slow), 1, reasons(report))
        self.assertIn('SolidCraft took 250 s to open this design and make them', slow[0])

    def test_a_slow_opening_that_ends_in_a_refusal_is_not_opened_again(self):
        with tempfile.TemporaryDirectory() as tmp:
            calls, report = run(tmp, 125000, TOP, 'all')
        self.assertEqual(len(calls), 1, calls)
        self.assertEqual(report['check']['outcome'], 'opened')
        self.assertTrue(any(SLOW in r for r in reasons(report)), reasons(report))

    def test_a_fast_opening_keeps_the_rule_of_before(self):
        with tempfile.TemporaryDirectory() as tmp:
            calls, report = run(tmp, 1, TOP, 'none')
        self.assertEqual(report['check']['constraints_open_s'], 0)
        self.assertFalse(any(SLOW in r for r in reasons(report)), reasons(report))


class KnownRefused(unittest.TestCase):
    def test_a_part_refused_alone_is_left_out_before_the_first_opening(self):
        with tempfile.TemporaryDirectory() as tmp:
            plan = os.path.join(tmp, 'plan.json')
            with open(plan, 'w') as f: json.dump(PLAN, f)
            first = os.path.join(tmp, 'first')
            ran = subprocess.run([autodesk2sc.tool(), plan, '--plan', '-o', first, '--no-run'], capture_output=True, text=True)
            self.assertEqual(ran.returncode, 0, ran.stderr)
            rep = json.load(open(os.path.join(first, 'plan.report.json')))
            step = open(os.path.join(first, rep['parts'][0]['step']), 'rb').read()
            known = os.path.join(tmp, 'refused.json')
            with open(known, 'w') as f: json.dump({'parts': {hashlib.sha256(step).hexdigest(): 'STEP import: no bodies (pcurves failed)'}}, f)
            bin_dir = os.path.join(tmp, 'bin'); os.makedirs(bin_dir)
            shutil.copy(os.path.join(HERE, 'standin_refuses.py'), os.path.join(bin_dir, 'solidcraft-cli'))
            os.chmod(os.path.join(bin_dir, 'solidcraft-cli'), 0o755)
            log, out = os.path.join(tmp, 'calls.log'), os.path.join(tmp, 'out')
            env = dict(os.environ, PATH=bin_dir + os.pathsep + os.environ['PATH'], STANDIN_LOG=log, STANDIN_MS='1', STANDIN_REFUSE='none')
            ran = subprocess.run([autodesk2sc.tool(), plan, '--plan', '-o', out, '--check-only', '--refused', known], capture_output=True, text=True, env=env)
            self.assertEqual(ran.returncode, 0, ran.stdout + ran.stderr)
            report = json.load(open(os.path.join(out, 'plan.report.json')))
            # the plan's only part: nothing placed, SolidCraft not asked at all
            self.assertFalse(os.path.exists(log))
            self.assertEqual(report['check']['refused'], [{'part': 0, 'name': 'bar', 'reason': 'measured alone: STEP import: no bodies (pcurves failed)'}])
            self.assertTrue(any(l['code'] == 'part-solid-refused' and 'measured alone' in l['message'] for l in report['loss']), report['loss'])
            self.assertEqual((report['totals']['left_out'], report['totals']['parts_refused'], report['totals']['bodies_placed']), ({'part-solid-refused': 4}, 1, 0))


if __name__ == '__main__':
    unittest.main()
