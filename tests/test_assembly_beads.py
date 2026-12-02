"""A weldment's weld beads placed as one solid (docs/inventor/MAPPING.md "Assemblies: the weld beads
placed"), on a plan made by hand from the project's own fixture part `bar.ipt` (no Inventor
weldment made for the project exists). The bead solid is made here by SolidCraft: two boxes of
2 × 2 × 300 mm along the seam where `bar:2` stands on `bar:1` (bar's box is 15 mm either side
of its middle plane), one body of two lumps, in the weldment's coordinates, written as the
importer writes a stored solid (unnamed solids, the product named `Welds`).

- the weldment `frame` (bar:1, bar:2 on top of it, its occurrence without a document standing
  for the beads, one fillet weld and one cosmetic weld) placed twice in `top`, once turned and
  moved: the beads are one component `Welds` inside `frame`'s, placed in both placements, and
  their two lumps are bodies of their own, `Welds` and `Welds (2)`;
- the welds' items: the fillet weld `assembly-weld-as-solid`, the cosmetic weld info;
- the check compares every bead body with the bead STEP alone, moved by its placement: ASSEMBLY
  EXACT, the beads counted apart;
- the same plan with a bead file that cannot be read: the occurrence is left out
  (`weld-beads-not-placed`), the weld is not imported, and the check says ASSEMBLY INCOMPLETE.
- a weldment without fillet or groove welds (none, then a cosmetic one only): its bead
  occurrence stands for nothing, is not placed and not a loss, counted as `bead_standins`;
  the check says ASSEMBLY EXACT and counts it apart.

Both routes (`autodesk2sc --plan` and `--as-plugin`). Needs the built `autodesk2sc` and solidcraft-cli."""
import json, os, re, subprocess, sys, tempfile, unittest
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, ROOT)
sys.path.insert(0, os.path.join(ROOT, 'tools'))
import autodesk2sc
import check_assembly

FIX = os.path.join(ROOT, 'tests', 'fixtures')
TURN = [[0, -1, 0], [1, 0, 0], [0, 0, 1]]


def beads(out):
    """Two boxes along the seam at z = 15 mm, as one STEP file `out`."""
    script = out + '.json'
    with open(script, 'w') as f:
        json.dump([{'command': 'solid.box', 'params': {'length': 300, 'width': 2, 'height': 2, 'corner': [0, -2, 14], 'name': 'a'}},
                   {'command': 'solid.box', 'params': {'length': 300, 'width': 2, 'height': 2, 'corner': [0, 40, 14], 'operation': 'new', 'name': 'b'}}], f)
    ran = subprocess.run(['solidcraft-cli', 'run', script, '--out', out, '--quiet'], capture_output=True, text=True, timeout=300)
    assert ran.returncode == 0 and os.path.isfile(out), ran.stdout + ran.stderr
    # as the importer writes a stored solid: the solids unnamed, the product named after the beads
    with open(out, encoding='utf-8') as f: text = f.read()
    text = re.sub(r"MANIFOLD_SOLID_BREP\('[^']*'", "MANIFOLD_SOLID_BREP(''", text).replace("'%s'" % os.path.splitext(os.path.basename(out))[0], "'Welds'")
    with open(out, 'w', encoding='utf-8') as f: f.write(text)


def plan(bead_file):
    frame = [{'name': '', 'weld_beads': bead_file},
             {'name': 'bar:1', 'part': 'bar', 'grounded': True},
             {'name': 'bar:2', 'part': 'bar', 'translation_mm': [0, 0, 30]}]
    return {'parts': {'bar': os.path.join(FIX, 'bar.ipt')},
            'assemblies': [{'name': 'top', 'occurrences': [{'name': 'frame:1', 'assembly': 1},
                                                           {'name': 'frame:2', 'assembly': 1, 'rotation': TURN, 'translation_mm': [500, 0, 100]}]},
                           {'name': 'frame', 'occurrences': frame,
                            'features': [{'kind': 'Fillet Weld', 'number': 1, 'group': 'welds'},
                                         {'kind': 'Cosmetic Weld', 'number': 1, 'group': 'welds'}]}]}


def empty_plan(cosmetic):
    """`plan` with a weldment without beads: no feature (`weldment`), or a cosmetic weld only."""
    p = plan(None)
    frame = p['assemblies'][1]
    frame['occurrences'][0] = {'name': '', 'weld_beads': True}
    frame['features'] = [{'kind': 'Cosmetic Weld', 'number': 1, 'group': 'welds'}] if cosmetic else []
    frame['weldment'] = True
    return p


class WeldBeads(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.tmp = tempfile.TemporaryDirectory()
        t = cls.tmp.name
        cls.beads = os.path.join(t, 'beads.step')
        beads(cls.beads)
        cls.plan, cls.missing = os.path.join(t, 'plan.json'), os.path.join(t, 'missing.json')
        with open(cls.plan, 'w') as f: json.dump(plan(cls.beads), f)
        with open(cls.missing, 'w') as f: json.dump(plan(os.path.join(t, 'no such beads.step')), f)
        cls.empty = []
        for k in (0, 1):
            cls.empty.append(os.path.join(t, 'empty%d.json' % k))
            with open(cls.empty[k], 'w') as f: json.dump(empty_plan(k == 1), f)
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

    def test_the_beads_are_one_component_in_the_weldment(self):
        for route in ('cli', 'plugin'):
            report, doc, out = self.out[route]
            comps = {c['id']: c for c in doc['components']}
            welds = [c for c in doc['components'] if c['name'] == 'Welds']
            self.assertEqual(len(welds), 1, route)
            self.assertEqual(comps[welds[0]['parent']]['name'], 'frame', route)
            self.assertNotIn('metadata', welds[0])
            placed = [o for o in doc['occurrences'] if o['component'] == welds[0]['id']]
            self.assertEqual([o['name'] for o in placed], ['Welds:1'], route)
            self.assertIn(placed[0]['id'], doc['assembly']['rigid_groups'][0]['members'])
            self.assertEqual([i['path'] for i in report['bead_instances']], ['top:1/frame:1/Welds:1', 'top:1/frame:2/Welds:1'], route)
            self.assertEqual(report['bead_instances'][1]['translation_mm'], [500, 0, 100])
            self.assertEqual(report['beads'][0]['step'], 'Welds.step')
            self.assertEqual(report['totals']['left_out'], {}, route)
            items = {(l['code'], l['severity']) for l in report['loss'] if 'weld' in l['code'] or l['code'].startswith('assembly-feature')}
            self.assertEqual(items, {('assembly-weld-as-solid', 'degraded'), ('assembly-feature-not-imported', 'info')}, route)
            # the two lumps: two bodies of their own where the weldment stands
            script = os.path.join(out, 'names.json')
            with open(script, 'w') as f: json.dump([{'command': 'inspect.measure', 'params': {'names_only': True}}], f)
            run = subprocess.run(['solidcraft-cli', 'run', script, '--in', os.path.join(out, 'plan.document.json'), '--results'], capture_output=True, text=True)
            self.assertEqual(run.returncode, 0, run.stderr)
            names = sorted(b['name'] for b in json.loads(run.stdout)[0]['bodies'] if b.get('definition', '').startswith('Welds'))
            self.assertEqual(len(names), 4, names)
            self.assertIn('Welds', names)
            self.assertIn('Welds (2)', names)

    def test_the_check_compares_the_bead_bodies(self):
        with tempfile.TemporaryDirectory() as tmp:
            checker = check_assembly.Checker(jobs=4, timeout=300, cache=os.path.join(tmp, 'cache'), plugin=True)
            r = check_assembly.check(1, self.plan, [os.path.dirname(self.plan)], os.path.join(tmp, 'out'), checker, plan=True)
            m = check_assembly.check(2, self.missing, [os.path.dirname(self.missing)], os.path.join(tmp, 'out'), checker, plan=True)
        for row in (r, r['plugin']):
            self.assertEqual(row['result'], 'ASSEMBLY EXACT', row)
            self.assertEqual(row['bodies'], {'expected': 8, 'measured': 8, 'placement_only': 0, 'not_compared': 0})
            self.assertEqual(row['beads'], {'bodies': 4, 'compared': 4, 'differ': 0})
            self.assertEqual(row['loss_codes'].get('assembly-weld-as-solid'), 1)
        for row in (m, m['plugin']):
            self.assertEqual(row['result'], 'ASSEMBLY INCOMPLETE', row)
            self.assertEqual(row['left_out'], {'weld-beads-not-placed': 1})
            self.assertNotIn('beads', row)
            self.assertIn('1 occurrences left out: weld-beads-not-placed', row['differences'])

    def test_a_weldment_without_beads_leaves_nothing_out(self):
        with tempfile.TemporaryDirectory() as tmp:
            checker = check_assembly.Checker(jobs=4, timeout=300, cache=os.path.join(tmp, 'cache'), plugin=True)
            for k, path in enumerate(self.empty):
                for more in ([], ['--as-plugin']):
                    out = os.path.join(tmp, 'w%d%s' % (k, more and 'p' or ''))
                    ran = subprocess.run([autodesk2sc.tool(), path, '--plan', '-o', out] + more, capture_output=True, text=True)
                    self.assertEqual(ran.returncode, 0, ran.stdout + ran.stderr)
                    with open(os.path.join(out, 'empty%d.report.json' % k)) as f: report = json.load(f)
                    self.assertEqual(report['totals']['left_out'], {})
                    self.assertEqual(report['totals']['bead_standins'], 1, 'each file once')
                    self.assertEqual(report['totals']['placed'], 4)
                    self.assertFalse(report.get('bead_instances'))
                    self.assertNotIn('weld-beads-not-placed', {l['code'] for l in report['loss']})
                row = check_assembly.check(3 + k, path, [os.path.dirname(path)], os.path.join(tmp, 'out'), checker, plan=True)
                for r in (row, row['plugin']):
                    self.assertEqual(r['result'], 'ASSEMBLY EXACT', r)
                    self.assertEqual(r['left_out'], {})
                self.assertEqual(row['totals']['bead_standins'], 1)
                self.assertIn('Weld bead stand-ins without beads (', '\n'.join(check_assembly.markdown([row], 300)))


if __name__ == '__main__':
    unittest.main()
