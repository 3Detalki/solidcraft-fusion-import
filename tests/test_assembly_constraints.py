"""Constraints written into an assembly's design (docs/inventor/MAPPING.md "Assemblies: constraints"), from a
plan made by hand with the fixture part `bar.ipt` (`autodesk2sc PLAN.json --plan`; no Inventor assembly
made for the project exists): a mate with an offset, a flush with an offset, an insert with an
offset (its sense found by SolidCraft), a mate of two hole axes (concentric), a mate between two
placements of a sub-assembly placed twice; one mate that does not hold where the parts stand, one
suppressed flush, one tangent of two round faces (SolidCraft has none) and one insert on a countersink's rim, which
SolidCraft refuses (it takes round edges of cylindrical faces only). The design must open, hold
the five constraints as SolidCraft's joints with no conflict, and every occurrence must stand
where the plan puts it after SolidCraft opened and saved it. Needs the built `autodesk2sc` and
solidcraft-cli (seconds)."""
import json, os, subprocess, sys, tempfile, unittest, zipfile
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, ROOT)
import autodesk2sc

FIX = os.path.join(ROOT, 'tests', 'fixtures')
# bar.ipt: a plate between z -15 and 15; a hole of radius 7.5 at (250, 96.98) from z -10 to 10,
# countersunk to radius 12.5 at both faces
HOLE = [250, 96.98334190946949]
UP, DOWN = [0, 0, 1], [0, 0, -1]


def plane(z, n): return {'plane': {'origin': [0, 0, z], 'normal': n}}


def side(path, geometry, pick=None):
    s = dict(geometry, occurrence=path)
    if pick: s['pick_mm'] = pick
    return s


def circle(z, n, r=7.5): return {'circle': {'centre': HOLE + [z], 'normal': n, 'radius': r}}


AXIS = {'line': {'point': HOLE + [0], 'direction': UP}}
CYLINDER = {'cylinder': {'point': HOLE + [0], 'axis': UP, 'radius': 7.5}}
WALL = [HOLE[0] + 7.5, HOLE[1], -5]      # a quarter of the way between the rims, as the importer picks

PLAN = {
    'parts': {'bar': os.path.join(FIX, 'bar.ipt')},
    'assemblies': [
        {'name': 'top', 'occurrences': [
            {'name': 'bar:1', 'part': 'bar', 'grounded': True},
            {'name': 'bar:2', 'part': 'bar', 'translation_mm': [0, 0, 40]},
            {'name': 'bar:3', 'part': 'bar', 'translation_mm': [0, 400, 5]},
            {'name': 'sub:1', 'assembly': 1, 'translation_mm': [0, -400, 0]},
            {'name': 'sub:2', 'assembly': 1, 'translation_mm': [0, -400, 40]}]},
        {'name': 'sub', 'occurrences': [{'name': 'bar:1', 'part': 'bar'}]}],
    'constraints': [
        # bar:2's bottom 10 mm above bar:1's top
        {'kind': 'mate', 'name': 'Mate:1', 'value_mm': 10, 'sides': [side(['bar:1'], plane(15, UP)), side(['bar:2'], plane(-15, DOWN))]},
        # bar:3's top 5 mm above bar:1's
        {'kind': 'flush', 'name': 'Flush:1', 'value_mm': 5, 'sides': [side(['bar:1'], plane(15, UP)), side(['bar:3'], plane(15, UP))]},
        # the hole's upper rim of bar:1 and the lower rim of bar:2, 20 mm apart, facing each other
        {'kind': 'insert', 'name': 'Insert:1', 'value_mm': 20, 'opposed': True,
         'sides': [side(["bar:1"], circle(10, UP), [HOLE[0] + 7.5, HOLE[1], 10]),
                   side(['bar:2'], circle(-10, DOWN), [HOLE[0] + 7.5, HOLE[1], -10])]},
        {'kind': 'mate', 'name': 'Mate:2', 'value_mm': 0, 'sides': [side(['bar:1'], AXIS, WALL), side(['bar:2'], AXIS, WALL)]},
        # between the two placements of the sub-assembly
        {'kind': 'mate', 'name': 'Mate:4', 'value_mm': 10, 'sides': [side(['sub:1', 'bar:1'], plane(15, UP)), side(['sub:2', 'bar:1'], plane(-15, DOWN))]},
        # bar:3's bottom is 20 mm below bar:1's top: does not hold
        {'kind': 'mate', 'name': 'Mate:3', 'value_mm': 0, 'sides': [side(['bar:1'], plane(15, UP)), side(['bar:3'], plane(-15, DOWN))]},
        {'kind': 'flush', 'name': 'Flush:2', 'value_mm': 40, 'suppressed': True, 'sides': [side(['bar:1'], plane(15, UP)), side(['bar:2'], plane(15, UP))]},
        # the hole walls of bar:1 and bar:3, 400 mm apart, from outside: SolidCraft has no tangent for two round faces
        {'kind': 'tangent', 'name': 'Tangent:1', 'value_mm': 385, 'turned': [True, False],
         'sides': [side(['bar:1'], CYLINDER, WALL), side(['bar:3'], CYLINDER, WALL)]},
        # the countersinks' outer rims (between a cone and the plate's face): SolidCraft refuses them
        {'kind': 'insert', 'name': 'Insert:2', 'value_mm': 10, 'opposed': True,
         'sides': [side(['bar:1'], circle(15, UP, 12.5), [HOLE[0] + 12.5, HOLE[1], 15]),
                   side(['bar:2'], circle(-15, DOWN, 12.5), [HOLE[0] + 12.5, HOLE[1], -15])]},
    ]}


class AssemblyConstraints(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.tmp = tempfile.TemporaryDirectory()
        plan = os.path.join(cls.tmp.name, 'plan.json')
        with open(plan, 'w') as f: json.dump(PLAN, f)
        cls.out = os.path.join(cls.tmp.name, 'out')
        cls.ran = subprocess.run([autodesk2sc.tool(), plan, '--plan', '-o', cls.out], capture_output=True, text=True)
        with open(os.path.join(cls.out, 'plan.report.json')) as f: cls.report = json.load(f)
        with open(os.path.join(cls.out, 'plan.document.json')) as f: cls.doc = json.load(f)

    @classmethod
    def tearDownClass(cls): cls.tmp.cleanup()

    def test_the_constraints_that_hold_are_written(self):
        self.assertEqual(self.ran.returncode, 0, self.ran.stdout + self.ran.stderr)
        c = self.report['totals']['constraints']
        self.assertEqual((c['read'], c['written']), (9, 5), c)
        self.assertEqual(c['written_by_rule'], {'mate': 2, 'flush': 1, 'insert': 1, 'concentric': 1})
        self.assertEqual(c['left_out'], {'assembly-constraint-not-imported': 1, 'assembly-constraint-not-satisfied': 1,
                                         'assembly-constraint-suppressed': 1, 'assembly-constraint-refused': 1})
        joints = self.doc['assembly']['joints']
        self.assertEqual(sorted(j['name'] for j in joints), ['Flush:1', 'Insert:1', 'Mate:1', 'Mate:2', 'Mate:4'])
        by = {j['name']: j for j in joints}
        self.assertEqual((by['Mate:1']['constraint'], by['Mate:1']['offset']), ('mate', 10.0))
        self.assertEqual((by['Flush:1']['constraint'], by['Flush:1']['offset']), ('flush', 5.0))
        self.assertEqual((by['Insert:1']['constraint'], abs(by['Insert:1']['offset'])), ('insert', 20.0))
        self.assertEqual(by['Mate:2']['constraint'], 'concentric')
        # the second placement of the sub-assembly: its occurrence and the part inside it
        occ = {o['id']: o['name'] for o in self.doc['occurrences']}
        self.assertEqual((occ[by['Mate:4']['b']['occurrence']], [occ[i] for i in by['Mate:4']['b']['inside']]), ('sub:2', ['bar:1']))
        # the rigid group stays: nothing moves
        self.assertEqual(len(self.doc['assembly']['rigid_groups'][0]['members']), 6)
        ids = [x['id'] for k in ('features', 'components', 'occurrences') for x in self.doc[k]] + \
              [g['id'] for g in self.doc['assembly']['rigid_groups']] + [j['id'] for j in joints]
        self.assertEqual(len(ids), len(set(ids)), 'one id space')

    def test_what_is_left_out_is_named(self):
        items = {l['code']: l for l in self.report['loss']}
        self.assertIn('Mate:3', items['assembly-constraint-not-satisfied']['message'])
        self.assertIn('Flush:2', items['assembly-constraint-suppressed']['message'])
        self.assertIn('Tangent:1', items['assembly-constraint-not-imported']['message'])
        self.assertIn('tangent of two cylinders', items['assembly-constraint-not-imported']['message'])
        refused = items['assembly-constraint-refused']['message']
        self.assertIn('Insert:2', refused)
        self.assertIn('no cylindrical face there', refused)
        summary = items['assembly-constraints']['message']
        self.assertIn('9 constraints read, 5 written', summary)
        # the refusal cost one opening more, and the design with the joints is opened once to prove them
        self.assertEqual(self.report['check']['designs_opened'], 3)

    def test_nothing_moves_when_the_design_is_opened(self):
        self.assertTrue(self.report['rebuild']['ok'], self.report['rebuild'])
        with zipfile.ZipFile(os.path.join(self.out, 'plan.sc')) as z:
            saved = json.loads(z.read('document.json'))
        self.assertEqual(len(saved['assembly']['joints']), 5)
        before = {o['id']: o['transform'] for o in self.doc['occurrences']}
        for o in saved['occurrences']:
            for row, want in zip(o['transform'], before[o['id']]):
                for a, b in zip(row, want):
                    self.assertAlmostEqual(a, b, delta=1e-9, msg=o['name'])

    def test_solidcraft_finds_no_conflict(self):
        script = os.path.join(self.tmp.name, 'list.json')
        with open(script, 'w') as f: json.dump([{'command': 'joint.list', 'params': {'quiet': True}}], f)
        run = subprocess.run(['solidcraft-cli', 'run', script, '--in', os.path.join(self.out, 'plan.document.json'), '--results'],
                             capture_output=True, text=True)
        self.assertEqual(run.returncode, 0, run.stderr)
        listed = json.loads(run.stdout)[0]
        self.assertEqual((listed['conflicts'], listed['errors']), ([], []))


class ThePluginsRoute(unittest.TestCase):
    """The plugin cannot make a constraint (SolidCraft's `evaluate` opens and measures a design and
    runs no other command; only SolidCraft finds the faces a constraint is made on): through
    `autodesk2sc --as-plugin` none is written, each that the command line would ask for is named for
    that reason, the others for their own, and the design opens as before."""

    def test_no_constraint_is_written_and_each_is_named(self):
        with tempfile.TemporaryDirectory() as tmp:
            plan = os.path.join(tmp, 'plan.json')
            with open(plan, 'w') as f: json.dump(PLAN, f)
            ran = subprocess.run([autodesk2sc.tool(), plan, '--plan', '--as-plugin', '-o', os.path.join(tmp, 'out')], capture_output=True, text=True)
            self.assertEqual(ran.returncode, 0, ran.stdout + ran.stderr)
            with open(os.path.join(tmp, 'out', 'plan.report.json')) as f: report = json.load(f)
            with open(os.path.join(tmp, 'out', 'plan.document.json')) as f: doc = json.load(f)
        c = report['totals']['constraints']
        self.assertEqual((c['read'], c['written'], c['to_make']), (9, 0, 0), c)
        self.assertEqual(c['left_out'], {'assembly-constraint-not-imported': 7, 'assembly-constraint-not-satisfied': 1, 'assembly-constraint-suppressed': 1})
        self.assertEqual(sum(n for r, n in c['reasons'].items() if 'not written by the plugin' in r), 6)
        items = {}
        for l in report['loss']: items.setdefault(l['code'], []).append(l['message'])
        self.assertIn('Tangent:1', ' '.join(items['assembly-constraint-not-imported']))
        self.assertIn('Mate:1', ' '.join(items['assembly-constraint-not-imported']))
        self.assertNotIn('joints', doc.get('assembly', {}))
        self.assertEqual(report['check']['outcome'], 'opened')


if __name__ == '__main__':
    unittest.main()
