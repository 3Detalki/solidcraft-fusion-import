"""The constraints and joints that the files of sub-assemblies hold between their own occurrences
(docs/inventor/MAPPING.md "Constraints and joints in the files of sub-assemblies"), on a plan made by hand
with the fixture part `bar.ipt` (no Inventor assembly made for the project exists):

- the sub-assembly `S` (two bars, one 10 mm above the other) holds a mate, an insert, a rigid joint
  and a mate that does not hold; it is placed twice at the top, once more inside the sub-assembly
  `W`, and once with a bar that the top's features changed (`S:3`: a copy of its component);
- `W` (a bar and `S:1` above it) holds a mate from its bar to a bar inside its `S:1`, and is
  placed twice.

SolidCraft holds a joint between two occurrences of a component once, in the component, for all
its placements: each is written once in `S`'s (or `W`'s) component and once more in the copy,
named after the sub-assembly; the one that does not hold is named in `assembly-constraints-nested`.
The design must open with no conflict and every occurrence where the plan puts it.
Needs the built `autodesk2sc` and solidcraft-cli (seconds)."""
import json, os, subprocess, sys, tempfile, unittest, zipfile
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, ROOT)
import autodesk2sc

FIX = os.path.join(ROOT, 'tests', 'fixtures')
BAR = os.path.join(FIX, 'bar.ipt')
# bar.ipt: a plate between z -15 and 15; a hole of radius 7.5 at (250, 96.98) from z -10 to 10
HOLE = [250, 96.98334190946949]
UP, DOWN, X = [0, 0, 1], [0, 0, -1], [1, 0, 0]


def plane(z, n): return {'plane': {'origin': [0, 0, z], 'normal': n}}
def circle(z, n): return {'circle': {'centre': HOLE + [z], 'normal': n, 'radius': 7.5}}
def frame(z): return {'frame': {'origin': HOLE + [z], 'z': UP, 'x': X}}


def side(path, geometry, pick=None):
    s = dict(geometry, occurrence=path)
    if pick: s['pick_mm'] = pick
    return s


S = {'name': 'S', 'occurrences': [{'name': 'bar:1', 'part': 'bar'}, {'name': 'bar:2', 'part': 'bar', 'translation_mm': [0, 0, 40]}],
     'constraints': [
         # bar:2's bottom 10 mm above bar:1's top
         {'kind': 'mate', 'name': 'Mate:1', 'value_mm': 10, 'sides': [side(['bar:1'], plane(15, UP)), side(['bar:2'], plane(-15, DOWN))]},
         # the hole's upper rim of bar:1 and the lower rim of bar:2, 20 mm apart, facing each other
         {'kind': 'insert', 'name': 'Insert:1', 'value_mm': 20, 'opposed': True,
          'sides': [side(['bar:1'], circle(10, UP), [HOLE[0] + 7.5, HOLE[1], 10]), side(['bar:2'], circle(-10, DOWN), [HOLE[0] + 7.5, HOLE[1], -10])]},
         # the frames at the hole on bar:2's bottom and bar:1's top, 10 mm apart along z
         {'kind': 'rigid', 'name': 'Rigid:1', 'flipped': False, 'gap_mm': 10, 'sides': [side(['bar:2'], frame(-15)), side(['bar:1'], frame(15))]},
         # does not hold: the faces are 10 mm apart
         {'kind': 'mate', 'name': 'Mate:2', 'value_mm': 0, 'sides': [side(['bar:1'], plane(15, UP)), side(['bar:2'], plane(-15, DOWN))]}]}
W = {'name': 'W', 'occurrences': [{'name': 'bar:w', 'part': 'bar'}, {'name': 'S:1', 'assembly': 1, 'translation_mm': [0, 0, 200]}],
     # from W's bar up to the lower bar of the S it places: 170 mm between the faces
     'constraints': [{'kind': 'mate', 'name': 'Mate:1', 'value_mm': 170, 'sides': [side(['bar:w'], plane(15, UP)), side(['S:1', 'bar:1'], plane(-15, DOWN))]}]}
# a quarter turn about z
TURNED = [[0, -1, 0], [1, 0, 0], [0, 0, 1]]
PLAN = {
    'parts': {'bar': BAR},
    'assemblies': [
        {'name': 'top',
         'occurrences': [{'name': 'bar:0', 'part': 'bar', 'grounded': True, 'translation_mm': [0, -1000, 0]},
                         {'name': 'S:1', 'assembly': 1, 'translation_mm': [0, 1000, 0]},
                         {'name': 'S:2', 'assembly': 1, 'rotation': TURNED, 'translation_mm': [0, 2000, 300]},
                         {'name': 'W:1', 'assembly': 2, 'translation_mm': [0, 3000, 0]},
                         {'name': 'W:2', 'assembly': 2, 'rotation': TURNED, 'translation_mm': [0, 4000, 0]},
                         {'name': 'S:3', 'assembly': 1, 'translation_mm': [0, 6000, 0]}],
         # the top's features changed the upper bar of S:3 (to the same shape: the fixture again)
         'changed': [{'path': ['S:3', 'bar:2'], 'file': BAR}]},
        S, W]}

NAMES = ['S, copy 2/Insert:1', 'S, copy 2/Mate:1', 'S, copy 2/Rigid:1', 'S/Insert:1', 'S/Mate:1', 'S/Rigid:1', 'W/Mate:1']


def run(tmp, out, *more):
    plan = os.path.join(tmp, 'plan.json')
    with open(plan, 'w') as f: json.dump(PLAN, f)
    ran = subprocess.run([autodesk2sc.tool(), plan, '--plan', '-o', out, *more], capture_output=True, text=True)
    with open(os.path.join(out, 'plan.report.json')) as f: report = json.load(f)
    with open(os.path.join(out, 'plan.document.json')) as f: doc = json.load(f)
    return ran, report, doc


class Nested(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.tmp = tempfile.TemporaryDirectory()
        cls.out = os.path.join(cls.tmp.name, 'out')
        cls.ran, cls.report, cls.doc = run(cls.tmp.name, cls.out)

    @classmethod
    def tearDownClass(cls): cls.tmp.cleanup()

    def test_each_is_written_once_in_its_component(self):
        self.assertEqual(self.ran.returncode, 0, self.ran.stdout + self.ran.stderr)
        c = self.report['totals']['constraints']
        self.assertEqual((c['read'], c['to_make'], c['written']), (5, 4, 4), c)
        self.assertEqual(c['written_by_rule'], {'insert': 1, 'mate': 2, 'rigid': 1})
        inner = c['in_sub_assemblies']
        self.assertEqual((inner['files'], inner['constraints'], inner['joints'], inner['written']), (2, 4, 1, 4), inner)
        self.assertEqual(inner['left_out'], {'assembly-constraint-not-satisfied': 1})
        self.assertEqual(inner['copies'], {'asked': 3, 'written': 3, 'not_written': 0})
        joints = self.doc['assembly']['joints']
        self.assertEqual(sorted(j['name'] for j in joints), NAMES)
        ids = [x['id'] for k in ('features', 'components', 'occurrences') for x in self.doc[k]] + \
              [g['id'] for g in self.doc['assembly']['rigid_groups']] + [j['id'] for j in joints]
        self.assertEqual(len(ids), len(set(ids)), 'one id space')

    def test_the_sides_are_the_occurrences_inside_the_component(self):
        occ = {o['id']: o for o in self.doc['occurrences']}
        comp = {c['id']: c for c in self.doc['components']}
        by = {j['name']: j for j in self.doc['assembly']['joints']}
        shared = [c['id'] for c in self.doc['components'] if c['name'] == 'S']
        self.assertEqual(len(shared), 2, 'the shared component of S and the copy for S:3')
        for name in ('S/Mate:1', 'S/Insert:1', 'S/Rigid:1'):
            sides = [by[name][s] for s in 'ab']
            # no placement is named: the occurrences are those inside S's component
            self.assertTrue(all('inside' not in s for s in sides), by[name])
            self.assertEqual({occ[s['occurrence']]['parent'] for s in sides}, {shared[0]}, name)
            self.assertEqual(sorted(occ[s['occurrence']]['name'] for s in sides), ['bar:1', 'bar:2'], name)
            copy = [by[name.replace('S/', 'S, copy 2/')][s] for s in 'ab']
            self.assertEqual({occ[s['occurrence']]['parent'] for s in copy}, {shared[1]}, name)
        self.assertEqual((by['S/Mate:1']['constraint'], by['S/Mate:1']['offset']), ('mate', 10.0))
        self.assertEqual(abs(by['S/Insert:1']['offset']), 20.0)
        # W's mate reaches into the S it places: that occurrence, and the bar inside it
        w = by['W/Mate:1']
        self.assertEqual((w['constraint'], w['offset']), ('mate', 170.0))
        self.assertEqual(occ[w['a']['occurrence']]['name'], 'bar:w')
        inner = occ[w['b']['occurrence']]
        self.assertEqual((inner['name'], comp[inner['parent']]['name'], [occ[i]['name'] for i in w['b']['inside']]), ('S:1', 'W', ['bar:1']))

    def test_what_is_not_written_is_named_in_one_item(self):
        items = {}
        for l in self.report['loss']: items.setdefault(l['code'], []).append(l)
        self.assertEqual(len(items['assembly-constraints-nested']), 1)
        nested = items['assembly-constraints-nested'][0]
        self.assertEqual(nested['severity'], 'info')       # only one that does not hold in its file
        self.assertTrue(nested['message'].startswith(
            'of the 4 constraints and 1 joint that the files of 2 sub-assemblies hold between their own occurrences, 4 are written'), nested['message'])
        self.assertIn('and 1 constraint not', nested['message'])
        self.assertTrue(nested['message'].endswith('the first: S/Mate:2'), nested['message'])
        # not spread over the opened assembly's items
        self.assertNotIn('assembly-constraint-not-satisfied', items)
        self.assertIn('4 constraints and 1 joint read, 4 written', items['assembly-constraints'][0]['message'])
        # one opening for the commands, one to prove the design as written: no refusal
        self.assertEqual(self.report['check']['designs_opened'], 2)

    def test_nothing_moves_when_the_design_is_opened(self):
        self.assertTrue(self.report['rebuild']['ok'], self.report['rebuild'])
        with zipfile.ZipFile(os.path.join(self.out, 'plan.sc')) as z:
            saved = json.loads(z.read('document.json'))
        self.assertEqual(sorted(j['name'] for j in saved['assembly']['joints']), NAMES)
        before = {o['id']: o['transform'] for o in self.doc['occurrences']}
        for o in saved['occurrences']:
            for row, want in zip(o['transform'], before[o['id']]):
                for a, b in zip(row, want):
                    self.assertAlmostEqual(a, b, delta=1e-9, msg=o['name'])

    def test_solidcraft_finds_no_conflict(self):
        script = os.path.join(self.tmp.name, 'list.json')
        with open(script, 'w') as f: json.dump([{'command': 'joint.list', 'params': {'quiet': True}}], f)
        got = subprocess.run(['solidcraft-cli', 'run', script, '--in', os.path.join(self.out, 'plan.document.json'), '--results'],
                             capture_output=True, text=True)
        self.assertEqual(got.returncode, 0, got.stderr)
        listed = json.loads(got.stdout)[0]
        self.assertEqual((listed['conflicts'], listed['errors']), ([], []))

    def test_a_joint_in_the_component_holds_in_every_placement(self):
        """Nothing held and the upper bar of S written 5 mm too high: SolidCraft's joints put it
        back, and it is back in every placement of S (also the one inside W, placed twice)."""
        doc = json.loads(json.dumps(self.doc))
        doc['assembly']['rigid_groups'] = []
        occ = {o['id']: o for o in doc['occurrences']}
        mate = next(j for j in doc['assembly']['joints'] if j['name'] == 'S/Mate:1')
        doc['assembly']['joints'] = [mate]
        upper = next(occ[mate[s]['occurrence']] for s in 'ab' if occ[mate[s]['occurrence']]['name'] == 'bar:2')
        for o in doc['occurrences']: o['grounded'] = o is not upper
        upper['transform'][3][2] = 45.0
        path = os.path.join(self.tmp.name, 'moved.json')
        with open(path, 'w') as f: json.dump(doc, f)
        script = os.path.join(self.tmp.name, 'measure.json')
        with open(script, 'w') as f: json.dump([{'command': 'joint.list', 'params': {'quiet': True}}, {'command': 'inspect.measure', 'params': {}}], f)
        got = subprocess.run(['solidcraft-cli', 'run', script, '--in', path, '--results'], capture_output=True, text=True)
        self.assertEqual(got.returncode, 0, got.stderr)
        listed, measured = json.loads(got.stdout)
        self.assertEqual(listed['conflicts'], [])
        # every upper bar of the shared component stands 40 mm above its lower one again
        low = {b['name']: b['bbox']['min'][2] for b in measured['bodies']}
        pairs = [(n, n.replace('bar:2', 'bar:1')) for n in low if n.endswith('bar:2)') and '/S:3/' not in n]
        self.assertEqual(len(pairs), 4, sorted(low))
        for upper_name, lower_name in pairs:
            self.assertAlmostEqual(low[upper_name] - low[lower_name], 40.0, delta=1e-6, msg=upper_name)


class ThePluginsRoute(unittest.TestCase):
    """Through `autodesk2sc --as-plugin` the joints of sub-assemblies are written as SolidCraft saves
    them, proved on the stand-in design; the constraints are named as not written by the plugin."""
    @classmethod
    def setUpClass(cls):
        cls.tmp = tempfile.TemporaryDirectory()
        cls.out = os.path.join(cls.tmp.name, 'out')
        cls.ran, cls.report, cls.doc = run(cls.tmp.name, cls.out, '--as-plugin')
        _, _, cls.made = run(cls.tmp.name, os.path.join(cls.tmp.name, 'made'), '--check-only')

    @classmethod
    def tearDownClass(cls): cls.tmp.cleanup()

    def test_the_joints_are_written_as_the_command_line_writes_them(self):
        self.assertEqual(self.ran.returncode, 0, self.ran.stdout + self.ran.stderr)
        joints = self.doc['assembly']['joints']
        self.assertEqual(sorted(j['name'] for j in joints), ['S, copy 2/Rigid:1', 'S/Rigid:1'])
        made = {j['name']: j for j in self.made['assembly']['joints']}
        for j in joints:
            want = made[j['name']]
            for s in 'ab':
                self.assertEqual(j[s]['occurrence'], want[s]['occurrence'], j['name'])
                for key in ('point', 'z', 'x'):
                    for a, b in zip(j[s]['snap'][key], want[s]['snap'][key]):
                        self.assertAlmostEqual(a, b, delta=1e-9, msg=(j['name'], s, key))
            self.assertEqual((j['kind'], j.get('flip'), j['offset']), (want['kind'], want.get('flip'), want['offset']))

    def test_the_constraints_are_named(self):
        c = self.report['totals']['constraints']
        self.assertEqual((c['read'], c['written'], c['written_by_rule']), (5, 1, {'rigid': 1}), c)
        self.assertEqual(c['in_sub_assemblies']['copies'], {'asked': 1, 'written': 1, 'not_written': 0})
        nested = [l for l in self.report['loss'] if l['code'] == 'assembly-constraints-nested']
        self.assertEqual(len(nested), 1)
        self.assertEqual(nested[0]['severity'], 'degraded')
        self.assertIn('1 is written', nested[0]['message'])
        self.assertIn('3: not written by the plugin', nested[0]['message'])


if __name__ == '__main__':
    unittest.main()
