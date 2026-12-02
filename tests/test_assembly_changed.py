"""Occurrences that a feature of the assembly changed, placed with the solid the assembly stores
for them (docs/inventor/MAPPING.md "Assemblies: the changed solid placed"), on a plan made by hand from the
project's own fixture parts (no Inventor assembly made for the project exists). The changed solids
are made here from the parts' own stored solids by SolidCraft: `bar.ipt` with a pocket of radius
6 mm and 5 mm deep in its top face, `seitenteil.ipt` with a hole of radius 5 mm through it.

- `bar` placed twice, `bar:1` changed by the top's feature: `bar:1` gets a component of its own,
  `bar:2` keeps the part's;
- the sub-assembly `sub` placed twice, its `seitenteil:1` changed by the top's feature in `sub:1`
  only: `sub:1` gets a copy of `sub`'s component, `sub:2` keeps the shared one;
- a rigid joint on `bar:1` (frames in the part's coordinates, which are the changed solid's);
  a mate on `bar:1`'s top face picked beside the pocket, and one picked inside it, where the face
  is cut away: SolidCraft takes the top face around the pocket for both (the face the
  constraint is made on), and both hold;
- `bar:3` changed by having its whole top face cut 1 mm lower (made the same way), with a mate
  on that face as the file has it: the face is gone, SolidCraft takes the lower one, finds that
  the mate does not hold, and it is left out by the rule for constraints SolidCraft finds not to
  hold (never written to conflict).

Both routes (`autodesk2sc --plan` and `--as-plugin`) and the assembly check of both. Needs the built
`autodesk2sc` and solidcraft-cli (about a minute)."""
import json, os, subprocess, sys, tempfile, unittest
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, ROOT)
sys.path.insert(0, os.path.join(ROOT, 'tools'))
sys.path.insert(0, os.path.join(ROOT, 'tests'))
import autodesk2sc
import check_assembly
from test_assembly_joints import BOTTOM, TOP, asked, placed, side

FIX = os.path.join(ROOT, 'tests', 'fixtures')
UP, DOWN = [0, 0, 1], [0, 0, -1]
POCKET = [200, 97]          # in bar's top face: solid there, a pocket of radius 6 cut 5 mm deep
FACE = [150, 110]           # in bar's top face, away from the pocket


def plane(z, n, pick):
    return {'plane': {'origin': [0, 0, z], 'normal': n}, 'pick_mm': pick}


def cut(step, out, command):
    """`step` with the cut `command` (SolidCraft's solid.cylinder), written as STEP to `out`."""
    script = out + '.json'
    with open(script, 'w') as f: json.dump([{'command': 'solid.cylinder', 'params': command}], f)
    ran = subprocess.run(['solidcraft-cli', 'run', script, '--in', step, '--out', out, '--quiet'], capture_output=True, text=True, timeout=300)
    assert ran.returncode == 0 and os.path.isfile(out), ran.stdout + ran.stderr


def plan(pocket, drilled, skimmed):
    top = [{'name': 'bar:1', 'part': 'bar', 'grounded': True, 'changed': pocket},
           {'name': 'bar:2', 'part': 'bar', 'translation_mm': [0, 0, 30]},
           # below bar:1, turned over, its top frame 5 mm under bar:1's bottom frame
           placed('jbar:1', TOP, asked(BOTTOM, [0, 0, 5])),
           {'name': 'sub:1', 'assembly': 1, 'translation_mm': [0, -600, 0]},
           {'name': 'sub:2', 'assembly': 1, 'translation_mm': [0, -900, 0]},
           {'name': 'bar:3', 'part': 'bar', 'translation_mm': [0, 400, 0], 'changed': skimmed},
           {'name': 'bar:4', 'part': 'bar', 'translation_mm': [0, 400, 30]}]
    return {'parts': {'bar': os.path.join(FIX, 'bar.ipt'), 'seit': os.path.join(FIX, 'seitenteil.ipt')},
            'assemblies': [{'name': 'top', 'occurrences': top,
                            'features': [{'kind': 'Extrusion', 'number': 1, 'participants': [[1]]},
                                         {'kind': 'Hole', 'number': 2, 'participants': [[4, 1]]},
                                         {'kind': 'Extrusion', 'number': 3, 'participants': [[6]]}],
                            'changed': [{'path': ['sub:1', 'seitenteil:1'], 'file': drilled}]},
                           {'name': 'sub', 'occurrences': [{'name': 'seitenteil:1', 'part': 'seit'}]}],
            'constraints': [
                {'kind': 'rigid', 'name': 'Rigid:1', 'gap_mm': 5, 'sides': [side(['jbar:1'], TOP), side(['bar:1'], BOTTOM)]},
                {'kind': 'mate', 'name': 'Mate:1', 'value_mm': 0,
                 'sides': [dict(plane(15, UP, FACE + [15]), occurrence=['bar:1']), dict(plane(-15, DOWN, FACE + [-15]), occurrence=['bar:2'])]},
                {'kind': 'mate', 'name': 'Mate:2', 'value_mm': 0,
                 'sides': [dict(plane(15, UP, POCKET + [15]), occurrence=['bar:1']), dict(plane(-15, DOWN, POCKET + [-15]), occurrence=['bar:2'])]},
                {'kind': 'mate', 'name': 'Mate:3', 'value_mm': 0,
                 'sides': [dict(plane(15, UP, FACE + [15]), occurrence=['bar:3']), dict(plane(-15, DOWN, FACE + [-15]), occurrence=['bar:4'])]}]}


class ChangedOccurrences(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.tmp = tempfile.TemporaryDirectory()
        t = cls.tmp.name
        for part in ('bar', 'seitenteil'):
            ran = subprocess.run([autodesk2sc.tool(), os.path.join(FIX, part + '.ipt'), '-o', os.path.join(t, 'parts'), '--no-run'], capture_output=True, text=True)
            assert ran.returncode == 0, ran.stdout + ran.stderr
        cls.pocket, cls.drilled, cls.skimmed = (os.path.join(t, f) for f in ('bar-pocket.step', 'seitenteil-drilled.step', 'bar-skimmed.step'))
        cut(os.path.join(t, 'parts', 'bar.step'), cls.pocket, {'radius': 6, 'height': 10, 'base': POCKET + [10], 'axis': 'Z', 'operation': 'cut', 'targets': ['bar'], 'name': 'pocket'})
        cut(os.path.join(t, 'parts', 'seitenteil.step'), cls.drilled, {'radius': 5, 'height': 30, 'base': [10, 10, -5], 'axis': 'Z', 'operation': 'cut', 'targets': ['seitenteil'], 'name': 'drill'})
        cut(os.path.join(t, 'parts', 'bar.step'), cls.skimmed, {'radius': 700, 'height': 2, 'base': [0, 0, 14], 'axis': 'Z', 'operation': 'cut', 'targets': ['bar'], 'name': 'skim'})
        cls.plan = os.path.join(t, 'plan.json')
        with open(cls.plan, 'w') as f: json.dump(plan(cls.pocket, cls.drilled, cls.skimmed), f)
        cls.out = {}
        for route, more in (('cli', []), ('plugin', ['--as-plugin'])):
            out = os.path.join(t, route)
            ran = subprocess.run([autodesk2sc.tool(), cls.plan, '--plan', '-o', out] + more, capture_output=True, text=True)
            assert ran.returncode == 0, ran.stdout + ran.stderr
            with open(os.path.join(out, 'plan.report.json')) as f: report = json.load(f)
            with open(os.path.join(out, 'plan.document.json')) as f: doc = json.load(f)
            cls.out[route] = (report, doc, out)

    @classmethod
    def tearDownClass(cls): cls.tmp.cleanup()

    def test_a_changed_occurrence_has_a_component_of_its_own(self):
        for route in ('cli', 'plugin'):
            report, doc, _ = self.out[route]
            comps = {c['id']: c for c in doc['components']}
            top = next(c['id'] for c in doc['components'] if c['parent'] == 0)
            occ = lambda parent, name: next(o for o in doc['occurrences'] if o['parent'] == parent and o['name'] == name)
            self.assertEqual(comps[occ(top, 'bar:1')['component']]['name'], 'bar:1', route)
            self.assertEqual(comps[occ(top, 'bar:2')['component']]['name'], 'bar', route)
            self.assertEqual(comps[occ(top, 'jbar:1')['component']]['name'], 'bar', route)
            sub1, sub2 = occ(top, 'sub:1')['component'], occ(top, 'sub:2')['component']
            self.assertNotEqual(sub1, sub2)
            self.assertEqual((comps[sub1]['name'], comps[sub2]['name']), ('sub', 'sub'))
            self.assertEqual(comps[occ(sub1, 'seitenteil:1')['component']]['name'], 'seitenteil:1', route)
            self.assertEqual(comps[occ(sub2, 'seitenteil:1')['component']]['name'], 'seitenteil', route)
            placed_as = {i['path']: i.get('placed_as') for i in report['instances']}
            self.assertEqual(placed_as, {'top:1/bar:1': 0, 'top:1/bar:2': None, 'top:1/jbar:1': None, 'top:1/bar:3': 1, 'top:1/bar:4': None,
                                         'top:1/sub:1/seitenteil:1': 2, 'top:1/sub:2/seitenteil:1': None}, route)
            self.assertEqual([c.get('step') for c in report['changed']], ['bar_1.step', 'bar_3.step', 'seitenteil_1.step'], route)
            items = [l for l in report['loss'] if l['code'].startswith('assembly-feature')]
            self.assertEqual([(l['code'], l['severity']) for l in items], [('assembly-feature-as-solid', 'degraded')] * 3, route)
            self.assertIn('its result is placed as the exact solid the assembly stores (occurrence bar:1)', items[0]['message'])
            self.assertIn('as the assembly was saved last', items[0]['message'])
            self.assertIn('(occurrence sub:1/seitenteil:1)', items[1]['message'])
            self.assertEqual(report['totals']['assembly_features']['changed_placed'], 3)
        # the plugin says that the history of the part does not hold for it
        self.assertIn('whatever the option "Feature history" says', self.out['plugin'][0]['loss'][1]['message'] + ''.join(l['message'] for l in self.out['plugin'][0]['loss']))

    def test_the_joint_on_a_changed_occurrence_holds(self):
        for route in ('cli', 'plugin'):
            report, doc, out = self.out[route]
            self.assertEqual(sorted(j['name'] for j in doc['assembly'].get('joints', []) if j['name'].startswith('Rigid')), ['Rigid:1'], route)
            script = os.path.join(out, 'list.json')
            with open(script, 'w') as f: json.dump([{'command': 'joint.list', 'params': {'quiet': True}}], f)
            run = subprocess.run(['solidcraft-cli', 'run', script, '--in', os.path.join(out, 'plan.document.json'), '--results'], capture_output=True, text=True)
            self.assertEqual(run.returncode, 0, run.stderr)
            listed = json.loads(run.stdout)[0]
            self.assertEqual((listed['conflicts'], listed['errors']), ([], []), route)

    def test_a_pick_in_removed_material_is_left_out(self):
        report, doc, _ = self.out['cli']
        joints = {j['name']: j for j in doc['assembly']['joints']}
        self.assertEqual(sorted(joints), ['Mate:1', 'Mate:2', 'Rigid:1'])
        # the pick inside the pocket: the top face around it, as beside it
        self.assertEqual(joints['Mate:2']['a']['snap']['face'], joints['Mate:1']['a']['snap']['face'])
        refused = ' '.join(l['message'] for l in report['loss'] if l['code'] == 'assembly-constraint-refused')
        self.assertIn('Mate:3', refused)
        self.assertIn('does not hold on the faces it picks', refused)

    def test_the_check_finds_every_body_where_the_assembly_has_it(self):
        with tempfile.TemporaryDirectory() as tmp:
            checker = check_assembly.Checker(jobs=4, timeout=300, cache=os.path.join(tmp, 'cache'), plugin=True)
            r = check_assembly.check(1, self.plan, [os.path.dirname(self.plan)], os.path.join(tmp, 'out'), checker, plan=True)
        for row in (r, r['plugin']):
            self.assertEqual(row['result'], 'ASSEMBLY EXACT', row)
            self.assertEqual(row['bodies'], {'expected': 7, 'measured': 7, 'placement_only': 0, 'not_compared': 0})
            f = row['by_features']
            self.assertEqual((f['placements'], f['placed'], f['differ'], f['equal'], f['not_compared']), (3, 3, 0, 0, {}))
            self.assertEqual(row['loss_codes'].get('assembly-feature-as-solid'), 3)


if __name__ == '__main__':
    unittest.main()
