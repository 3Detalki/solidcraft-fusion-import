"""How often a design is opened for the constraints of sub-assembly files when SolidCraft refuses
them (docs/inventor/MAPPING.md "Constraints and joints in the files of sub-assemblies", the order and the
limits): the plan of tests/test_assembly_nested.py, `autodesk2sc --check-only` against a stand-in for
solidcraft-cli (tests/standin_refuses.py) that refuses the first constraint of every opening.

- every feature fast (1 ms): the estimate from the size holds, each constraint is asked again
  after a refusal (three of the plan's are refused in turn, the joints are made each time), then
  the design is opened with the joints alone: 4 openings;
- every feature slow (its time in the timeline of the opening that ended in the refusal far above
  the 50 s an opening may take for them): one refusal, then the design is opened without any
  of them, and the reason says how long an opening of this design takes: 2 openings;
- with a constraint of the opened assembly as well, slow, the stand-in making the opened
  assembly's and refusing the first of a sub-assembly's: the opening's answer for the opened
  assembly's (before the checkpoint) is taken, no opening for them alone; the one opening and
  the opening that proves the joints (here none made: no proof).
Needs the built `autodesk2sc` (seconds; no SolidCraft)."""
import copy, json, os, shutil, subprocess, sys, tempfile, unittest
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.dirname(HERE)); sys.path.insert(0, HERE)
import autodesk2sc
from test_assembly_nested import PLAN


# the plan with a mate of the opened assembly's own: bar:0's top 10 mm below the bottom of S:1's lower bar
TOP = copy.deepcopy(PLAN)
TOP['assemblies'][0]['occurrences'][0]['translation_mm'] = [0, -1000, -40]
TOP['constraints'] = [{'kind': 'mate', 'name': 'Mate:top', 'value_mm': 10, 'sides': [
    {'occurrence': ['bar:0'], 'plane': {'origin': [0, 0, 15], 'normal': [0, 0, 1]}},
    {'occurrence': ['S:1', 'bar:1'], 'plane': {'origin': [0, 0, -15], 'normal': [0, 0, -1]}}]}]


def run(tmp, ms, plan_json=PLAN, refuse='all'):
    """(the commands of each opening, the report) of the plan's --check-only with features of `ms` each."""
    bin_dir = os.path.join(tmp, 'bin')
    os.makedirs(bin_dir)
    shutil.copy(os.path.join(HERE, 'standin_refuses.py'), os.path.join(bin_dir, 'solidcraft-cli'))
    os.chmod(os.path.join(bin_dir, 'solidcraft-cli'), 0o755)
    plan, out, log = os.path.join(tmp, 'plan.json'), os.path.join(tmp, 'out'), os.path.join(tmp, 'calls.log')
    with open(plan, 'w') as f: json.dump(plan_json, f)
    env = dict(os.environ, PATH=bin_dir + os.pathsep + os.environ['PATH'], STANDIN_LOG=log, STANDIN_MS=str(ms), STANDIN_REFUSE=refuse)
    ran = subprocess.run([autodesk2sc.tool(), plan, '--plan', '-o', out, '--check-only'], capture_output=True, text=True, env=env)
    assert ran.returncode == 0, ran.stdout + ran.stderr
    with open(log) as f: calls = [json.loads(l) for l in f]
    with open(os.path.join(out, 'plan.report.json')) as f: report = json.load(f)
    return calls, report


def reasons(report):
    return (report['totals']['constraints'].get('reasons') or {})


class RefusedNested(unittest.TestCase):
    def test_a_fast_design_asks_them_again_after_each_refusal(self):
        with tempfile.TemporaryDirectory() as tmp:
            calls, report = run(tmp, 1)
        made = [c for c in calls if 'assembly.constraint.create' in c]
        self.assertEqual((len(calls), len(made)), (4, 3), calls)
        self.assertEqual(report['check']['designs_opened'], 4)
        self.assertTrue(all('joint.create' in c for c in calls), calls)
        self.assertFalse(any('is estimated to take' in r for r in reasons(report)), reasons(report))

    def test_a_slow_design_asks_them_once(self):
        # every feature 60 s: an opening far above the 50 s
        with tempfile.TemporaryDirectory() as tmp:
            calls, report = run(tmp, 60000)
        made = [c for c in calls if 'assembly.constraint.create' in c]
        self.assertEqual((len(calls), len(made)), (2, 1), calls)
        self.assertNotIn('joint.create', calls[1])
        self.assertEqual(report['check']['designs_opened'], 2)
        slow = [r for r in reasons(report) if 'is estimated to take SolidCraft' in r]
        self.assertEqual(len(slow), 1, reasons(report))
        self.assertIn('constraints of sub-assemblies are made only up to 50 s', slow[0])

    def test_the_opened_assemblys_own_are_not_asked_again_alone(self):
        with tempfile.TemporaryDirectory() as tmp:
            calls, report = run(tmp, 60000, TOP, 'after-save')
        self.assertEqual(len(calls), 1, calls)
        # its own mate, the checkpoint's list and save, then the first of the sub-assemblies' refused
        self.assertEqual(calls[0][:6], ['document.inspect', 'inspect.measure', 'assembly.constraint.create', 'joint.list', 'file.save', 'assembly.constraint.create'])
        self.assertEqual(report['check']['designs_opened'], 1)
        slow = [r for r in reasons(report) if 'is estimated to take SolidCraft' in r]
        self.assertEqual(len(slow), 1, reasons(report))
        refused = [r for r in reasons(report) if 'no planar face' in r]
        self.assertEqual(reasons(report)[refused[0]], 1, reasons(report))
        # the opened assembly's mate was asked (the stand-in makes no joint for it)
        top = report['totals']['constraints']
        self.assertEqual(top['to_make'] - (top.get('in_sub_assemblies') or {}).get('to_make', 0), 1, top)


if __name__ == '__main__':
    unittest.main()
