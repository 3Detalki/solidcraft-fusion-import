"""Angle and tangent constraints written into an assembly's design (docs/inventor/MAPPING.md "Assemblies:
writing constraints"), from a plan made by hand with the fixture part `bar.ipt` (no Inventor
assembly made for the project exists): a directed angle on two faces and on two hole axes, an
undirected one with a turned side (the other sense), a directed one with a negative value; a
tangent of a planar face and a hole's wall outside, inside and with a gap; one angle that does not
hold where the parts stand (left out) and one tangent whose round side is picked on a countersink's
cone, which SolidCraft refuses (it takes cylindrical faces only). The design must hold the seven
as SolidCraft's joints with no conflict, and every occurrence must stand where the plan puts it.
Needs the built `autodesk2sc` and solidcraft-cli (seconds)."""
import json, math, os, subprocess, sys, tempfile, unittest, zipfile
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, ROOT)
import autodesk2sc

FIX = os.path.join(ROOT, 'tests', 'fixtures')
# bar.ipt: a plate between z -15 and 15; a hole of radius 7.5 at (250, 96.98) from z -10 to 10,
# countersunk to radius 12.5 at both faces
HOLE = [250, 96.98334190946949]
R = 7.5
UP, DOWN = [0, 0, 1], [0, 0, -1]
WALL = [HOLE[0] + R, HOLE[1], -5]       # on the hole's wall, a quarter of the way between its rims
CONE = [HOLE[0] + 10, HOLE[1], 12.5]    # on the upper countersink


def turned_about_x(deg):
    c, s = math.cos(math.radians(deg)), math.sin(math.radians(deg))
    return [[1, 0, 0], [0, c, -s], [0, s, c]]


def side(path, geometry, pick=None, how=None):
    s = dict(geometry, occurrence=path)
    if pick: s['pick_mm'] = pick
    if how: s['pick'] = how
    return s


def plane(z, n): return {'plane': {'origin': [0, 0, z], 'normal': n}}
def normal_of_top(path): return side(path, {'direction': UP, 'of': 'face'}, [0, 0, 15], 'face')
def axis_of_hole(path): return side(path, {'direction': UP, 'of': 'face'}, WALL, 'circle')
def wall(path, pick=WALL): return side(path, {'cylinder': {'point': HOLE + [0], 'axis': UP, 'radius': R}}, pick)


# turned a quarter about x, the hole's axis runs along y at height HOLE[1] + z: placed so that the
# axis stands `above` the top face of bar:1 (z 15)
def lying(name, x, above): return {'name': name, 'part': 'bar', 'rotation': turned_about_x(90), 'translation_mm': [x, 0, 15 + above - HOLE[1]]}


PLAN = {
    'parts': {'bar': os.path.join(FIX, 'bar.ipt')},
    'assemblies': [
        {'name': 'top', 'occurrences': [
            {'name': 'bar:1', 'part': 'bar', 'grounded': True},
            {'name': 'bar:2', 'part': 'bar', 'rotation': turned_about_x(30), 'translation_mm': [0, 1000, 0]},
            lying('bar:3', 1500, R),          # touches the top face from outside
            lying('bar:4', 2500, -R),         # its wall touches the top face from below (inside)
            lying('bar:5', 3500, R + 5),      # outside, 5 mm away
            lying('bar:6', 4500, R)]}],
    'constraints': [
        # bar:2 is turned 30 degrees about x: its top face's normal and its hole's axis are 30 degrees
        # from bar:1's
        {'kind': 'angle', 'name': 'Angle:1', 'value_deg': 30, 'sides': [normal_of_top(['bar:1']), normal_of_top(['bar:2'])]},
        {'kind': 'angle', 'name': 'Angle:2', 'value_deg': 150, 'opposed': True, 'turned': [True, False],
         'sides': [side(['bar:1'], plane(15, UP)), side(['bar:2'], plane(15, UP))]},
        {'kind': 'angle', 'name': 'Angle:3', 'value_deg': -30, 'sides': [normal_of_top(['bar:1']), normal_of_top(['bar:2'])]},
        {'kind': 'angle', 'name': 'Angle:4', 'value_deg': 30, 'sides': [axis_of_hole(['bar:1']), axis_of_hole(['bar:2'])]},
        # does not hold
        {'kind': 'angle', 'name': 'Angle:5', 'value_deg': 45, 'sides': [normal_of_top(['bar:1']), normal_of_top(['bar:2'])]},
        # the top face of bar:1 and the hole's wall of a lying bar: outside (side 1 turned), inside,
        # outside with a gap
        {'kind': 'tangent', 'name': 'Tangent:1', 'turned': [True, False], 'sides': [side(['bar:1'], plane(15, UP)), wall(['bar:3'])]},
        {'kind': 'tangent', 'name': 'Tangent:2', 'sides': [side(['bar:1'], plane(15, UP)), wall(['bar:4'])]},
        {'kind': 'tangent', 'name': 'Tangent:3', 'value_mm': 5, 'turned': [True, False], 'sides': [side(['bar:1'], plane(15, UP)), wall(['bar:5'])]},
        # the round side picked on the countersink's cone: SolidCraft refuses it
        {'kind': 'tangent', 'name': 'Tangent:4', 'turned': [True, False], 'sides': [side(['bar:1'], plane(15, UP)), wall(['bar:6'], CONE)]},
    ]}


class AngleAndTangent(unittest.TestCase):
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
        self.assertEqual((c['read'], c['written']), (9, 7), c)
        self.assertEqual(c['written_by_rule'], {'angle': 4, 'tangent': 3})
        self.assertEqual(c['left_out'], {'assembly-constraint-not-satisfied': 1, 'assembly-constraint-refused': 1})
        by = {j['name']: j for j in self.doc['assembly']['joints']}
        self.assertEqual(sorted(by), ['Angle:1', 'Angle:2', 'Angle:3', 'Angle:4', 'Tangent:1', 'Tangent:2', 'Tangent:3'])
        # the file's angle, folded into 0 to 180 degrees, with the flip that holds
        for name in ('Angle:1', 'Angle:3', 'Angle:4'):
            self.assertAlmostEqual(math.degrees(by[name]['angle']), 30, delta=1e-9, msg=name)
        self.assertAlmostEqual(math.degrees(by['Angle:2']['angle']), 150, delta=1e-9)
        # the gap from the face to the wall, along the face's outward normal: inside it is the
        # diameter below the face
        gaps = {n: float(by[n]['exprs']['offset'].split()[0]) for n in ('Tangent:1', 'Tangent:2', 'Tangent:3')}
        self.assertEqual((gaps['Tangent:1'], gaps['Tangent:3']), (0.0, 5.0))      # the file's values
        self.assertAlmostEqual(gaps['Tangent:2'], -2 * R, delta=1e-9)
        self.assertEqual({j['constraint'] for j in by.values()}, {'angle', 'tangent'})

    def test_what_is_left_out_or_not_kept_is_named(self):
        items = {l['code']: l for l in self.report['loss']}
        self.assertIn('Angle:5', items['assembly-constraint-not-satisfied']['message'])
        refused = items['assembly-constraint-refused']['message']
        self.assertIn('Tangent:4', refused)
        self.assertIn('no cylindrical face there', refused)
        sense = items['assembly-constraint-angle-sense']['message']
        for name in ('Angle:1', 'Angle:3', 'Angle:4'):
            self.assertIn(name, sense)
        self.assertNotIn('Angle:2', sense)
        self.assertEqual(self.report['totals']['constraints']['angle_sense_not_kept'], 3)

    def test_nothing_moves_when_the_design_is_opened(self):
        self.assertTrue(self.report['rebuild']['ok'], self.report['rebuild'])
        with zipfile.ZipFile(os.path.join(self.out, 'plan.sc')) as z:
            saved = json.loads(z.read('document.json'))
        self.assertEqual(len(saved['assembly']['joints']), 7)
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


if __name__ == '__main__':
    unittest.main()
