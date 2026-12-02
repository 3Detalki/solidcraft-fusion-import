"""The design of an assembly (docs/inventor/MAPPING.md "Assemblies: the design"), from a plan made by hand
(`autodesk2sc PLAN.json --plan`; no Inventor assembly made for the project exists yet): two fixture
parts, one placed three times (once suppressed), a sub-assembly placed twice, one placement
turned 90 degrees about x and shifted, one turned about z. Opened with solidcraft-cli, every
placed body must stand where hand calculation puts it. A second plan holds a part whose solid
SolidCraft does not import (a STEP text without a solid): on both routes (the command line's and
`--as-plugin`, the plugin's code) it is left out and named, and the rest opens. Needs the built
`autodesk2sc` and solidcraft-cli (seconds)."""
import json, os, subprocess, sys, tempfile, unittest, zipfile
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, ROOT)
import autodesk2sc

FIX = os.path.join(ROOT, 'tests', 'fixtures')
PLAN = {
    'parts': {'bar': os.path.join(FIX, 'bar.ipt'), 'seit': os.path.join(FIX, 'seitenteil.ipt')},
    'assemblies': [
        {'name': 'top', 'occurrences': [
            {'name': 'bar:1', 'part': 'bar', 'grounded': True},
            # 90 degrees about x (y goes to z, z to -y), then 500 mm up
            {'name': 'bar:2', 'part': 'bar', 'rotation': [[1, 0, 0], [0, 0, -1], [0, 1, 0]], 'translation_mm': [0, 0, 500]},
            {'name': 'sub:1', 'assembly': 1},
            # 90 degrees about z (x goes to y), then shifted
            {'name': 'sub:2', 'assembly': 1, 'rotation': [[0, -1, 0], [1, 0, 0], [0, 0, 1]], 'translation_mm': [10, 20, 30]},
            {'name': 'bar:3', 'part': 'bar', 'suppressed': True}]},
        {'name': 'sub', 'occurrences': [
            {'name': 'seitenteil:1', 'part': 'seit'},
            {'name': 'seitenteil:2', 'part': 'seit', 'translation_mm': [0, 0, 100]}]}]}

# the stored solids as SolidCraft measures them at their own place (box min, max; volume)
BAR = ([-518.524, -127.599, -15.0], [518.524, 140.0, 15.0], 2515371.614)
SEIT = ([0.0, 0.0, 0.0], [223.26, 170.71, 20.0], 257026.849)


def moved(box, rows, t):
    """The box of a box turned by `rows` (a quarter turn: each axis goes to an axis) and shifted."""
    lo, hi = box
    corners = [[(lo, hi)[(k >> i) & 1][i] for i in range(3)] for k in range(8)]
    pts = [[sum(r[j] * c[j] for j in range(3)) + t[i] for i, r in enumerate(rows)] for c in corners]
    return [min(p[i] for p in pts) for i in range(3)], [max(p[i] for p in pts) for i in range(3)]


# a STEP text SolidCraft does not import: it holds no solid
NO_SOLID = ("ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION((''),'2;1');\nFILE_NAME('bad.step','',(''),(''),'','','');\n"
            "FILE_SCHEMA(('AUTOMOTIVE_DESIGN { 1 0 10303 214 1 1 1 1 }'));\nENDSEC;\nDATA;\n#1=CARTESIAN_POINT('',(0.,0.,0.));\nENDSEC;\nEND-ISO-10303-21;\n")
REFUSED = {
    'parts': {'bar': os.path.join(FIX, 'bar.ipt'), 'bad': 'bad.step'},
    'assemblies': [{'name': 'top', 'occurrences': [
        {'name': 'bar:1', 'part': 'bar', 'grounded': True},
        {'name': 'bad:1', 'part': 'bad', 'translation_mm': [0, 0, 100]},
        {'name': 'bad:2', 'part': 'bad', 'translation_mm': [0, 0, 200]}]}]}

I = [[1, 0, 0], [0, 1, 0], [0, 0, 1]]
RX = [[1, 0, 0], [0, 0, -1], [0, 1, 0]]
RZ = [[0, -1, 0], [1, 0, 0], [0, 0, 1]]


class AssemblyDesign(unittest.TestCase):
    def test_the_bodies_stand_where_the_placements_say(self):
        with tempfile.TemporaryDirectory() as tmp:
            plan = os.path.join(tmp, 'plan.json')
            with open(plan, 'w') as f:
                json.dump(PLAN, f)
            out = os.path.join(tmp, 'out')
            run = subprocess.run([autodesk2sc.tool(), plan, '--plan', '-o', out], capture_output=True, text=True)
            self.assertEqual(run.returncode, 0, run.stdout + run.stderr)
            report = json.load(open(os.path.join(out, 'plan.report.json')))
            self.assertTrue(report['rebuild']['ok'], report['rebuild'])
            self.assertEqual(report['totals']['placed'], 6)
            self.assertEqual(report['totals']['left_out'], {'occurrence-suppressed': 1})
            codes = [l['code'] for l in report['loss']]
            for c in ('occurrence-suppressed', 'occurrence-grounded-presumed', 'assembly-parts-as-solids',
                      'assembly-constraints'):
                self.assertIn(c, codes)
            # a plan names no features of its assemblies: nothing is said of any
            self.assertEqual([c for c in codes if c.startswith('assembly-feature')], [])
            bodies = json.load(open(os.path.join(out, 'plan.measure.json')))['bodies']
            # hand calculation: each placement of each part
            expected = [
                (BAR, I, [0, 0, 0]),
                (BAR, RX, [0, 0, 500]),  # x [-518.5, 518.5], y [-15, 15], z [372.4, 640]
                (SEIT, I, [0, 0, 0]),
                (SEIT, I, [0, 0, 100]),
                (SEIT, RZ, [10, 20, 30]),  # x [-160.71, 10], y [20, 243.26], z [30, 50]
                (SEIT, RZ, [10, 20, 130]),
            ]
            self.assertAlmostEqual(moved(BAR[:2], RX, [0, 0, 500])[0][2], 372.401)
            got = sorted((round(b['volume_mm3'], 2), [round(x, 2) for x in b['bbox']['min'] + b['bbox']['max']]) for b in bodies)
            want = sorted((round(v, 2), [round(x, 2) for x in lo + hi]) for (box, r, t) in expected
                          for v in [box[2]] for lo, hi in [moved(box[:2], r, t)])
            self.assertEqual(len(got), len(want))
            for g, w in zip(got, want):
                self.assertAlmostEqual(g[0], w[0], places=1)
                for a, b in zip(g[1], w[1]):
                    self.assertAlmostEqual(a, b, delta=0.02)
            # the saved design keeps the structure: one definition per part, the sub-assembly twice
            with zipfile.ZipFile(os.path.join(out, 'plan.sc')) as z:
                d = json.loads(z.read('document.json'))
            names = sorted(c['name'] for c in d['components'])
            self.assertEqual(names, ['bar', 'seitenteil', 'sub', 'top'])
            self.assertEqual(sum(1 for f in d['features'] if f['type'] == 'import'), 2)
            self.assertEqual(len(d['occurrences']), 7)
            self.assertEqual(len(d['assembly']['rigid_groups'][0]['members']), 6)

    def refused(self, tmp, *flags):
        plan = os.path.join(tmp, 'plan.json')
        with open(plan, 'w') as f:
            json.dump(REFUSED, f)
        with open(os.path.join(tmp, 'bad.step'), 'w') as f:
            f.write(NO_SOLID)
        out = os.path.join(tmp, 'out' + ''.join(flags))
        run = subprocess.run([autodesk2sc.tool(), plan, '--plan', '-o', out, *flags], capture_output=True, text=True)
        self.assertEqual(run.returncode, 0, run.stdout + run.stderr)
        with open(os.path.join(out, 'plan.report.json')) as f:
            report = json.load(f)
        # opened once with the part, once without it
        check = report['check']
        self.assertEqual((check['outcome'], check['designs_opened'], check['bodies']), ('opened', 2, 1), check)
        self.assertEqual([r['name'] for r in check['refused']], ['bad'])
        self.assertIn('STEP import', check['refused'][0]['reason'])
        self.assertEqual(report['totals']['placed'], 1)
        self.assertEqual(report['totals']['left_out'], {'part-solid-refused': 2})
        item = next(l for l in report['loss'] if l['code'] == 'part-solid-refused')
        self.assertIn('bad', item['subject'])
        self.assertIn('2 occurrence', item['message'])
        self.assertIn('STEP import', item['message'])
        # the design that is handed over holds the one part that imports, no failed feature
        with open(os.path.join(out, 'plan.document.json')) as f:
            d = json.load(f)
        self.assertEqual([f['name'] for f in d['features']], ['bar'])
        self.assertEqual(sorted(o['name'] for o in d['occurrences']), ['bar:1', 'top:1'])
        return out, report

    def test_a_part_solidcraft_does_not_import_is_left_out(self):
        with tempfile.TemporaryDirectory() as tmp:
            out, report = self.refused(tmp)
            self.assertEqual(report['route'], 'command line')
            self.assertTrue(report['rebuild']['ok'], report['rebuild'])
            self.assertEqual(report['rebuild']['bodies'], 1)
            # the check alone: the same design, nothing saved
            out, report = self.refused(tmp, '--check-only')
            self.assertNotIn('rebuild', report)
            self.assertFalse(os.path.exists(os.path.join(out, 'plan.sc')))

    def test_the_plugin_leaves_it_out_the_same_way(self):
        with tempfile.TemporaryDirectory() as tmp:
            # (every part as its stored solid: the plugin's option content set to exact; the
            # parts' histories are tests/test_assembly_history.py)
            out, report = self.refused(tmp, '--as-plugin', '--exact-only')
            self.assertEqual(report['route'], 'plugin')
            with open(os.path.join(out, 'plan.plugin.json')) as f:
                plugin = json.load(f)
            self.assertEqual(plugin['gives'], 'assembly')
            items = plugin['report']['items']
            # the first item says that SolidCraft opened the design; the option that made the parts solids is named
            self.assertEqual((items[0]['code'], items[0]['severity']), ('assembly-checked', 'info'))
            solids = next(i for i in items if i['code'] == 'assembly-parts-as-solids')
            self.assertIn('the import option "Feature history" is "Leave out (faster)"', solids['message'])
            self.assertEqual(report['loss'], items)
            self.assertIn('1 of 3 occurrences placed', plugin['report']['summary'])

    def test_without_solidcraft_the_design_is_given_unchecked_and_says_so(self):
        with tempfile.TemporaryDirectory() as tmp:
            plan = os.path.join(tmp, 'plan.json')
            with open(plan, 'w') as f:
                json.dump(REFUSED, f)
            with open(os.path.join(tmp, 'bad.step'), 'w') as f:
                f.write(NO_SOLID)
            out = os.path.join(tmp, 'out')
            run = subprocess.run([autodesk2sc.tool(), plan, '--plan', '-o', out, '--as-plugin', '--no-run'], capture_output=True, text=True)
            self.assertEqual(run.returncode, 0, run.stdout + run.stderr)
            with open(os.path.join(out, 'plan.plugin.json')) as f:
                plugin = json.load(f)
            self.assertEqual(plugin['gives'], 'assembly unchecked')
            first = plugin['report']['items'][0]
            self.assertEqual((first['code'], first['severity']), ('assembly-unchecked', 'degraded'))


if __name__ == '__main__':
    unittest.main()
