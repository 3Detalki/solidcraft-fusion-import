"""tools/depart.py: what it prints for a part and how it groups parts (no SolidCraft needed),
and the feature it finds on the fixtures (`Fixtures` needs the built `inventor2sc` and
solidcraft-cli)."""
import os, shutil, sys, tempfile, unittest
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, os.path.join(ROOT, 'tools')); sys.path.insert(0, ROOT)
import depart, inventor2sc


def measure(volume, area=600.0, bodies=1):
    return {'bodies': bodies, 'volume': volume, 'area': area, 'faces': 6, 'min': [0, 0, 0], 'max': [10, 10, 10], 'com': [5, 5, 5]}


def feature(name, kind, built, stored=None, compared=None, differences=(), skipped=None, status='built', inputs=None):
    f = {'name': name, 'kind': kind, 'status': status, 'inputs': inputs or {}, 'built': built}
    if skipped: f['skipped'] = skipped
    if compared: f.update(stored=stored, compared=compared, differences=list(differences))
    return f


def found(at='Fillet1'):
    feats = [feature('Extrusion1', 'extrude', measure(1000.0), measure(1000.0), 'exact'),
             feature('Pattern1', 'pattern', measure(1000.0), skipped='the history kept with the stored solid has no step of this feature'),
             feature('Fillet1', 'fillet', measure(990.0, 590.0), measure(985.0, 588.0), 'differs', ['volume +0.5076%', 'area +0.3401%'],
                     inputs={'radius': 'd4 (2 mm)', 'edges': 4, 'tangent_chain': True, 'angle': None}),
             feature('Hole1', 'hole', measure(980.0))]
    departs = {'at': at, 'kind': 'fillet', 'equal_after': 'Extrusion1', 'not_compared': ['Pattern1'], 'differences': ['volume +0.5076%', 'area +0.3401%']}
    if at is None:
        feats = feats[:2]; departs = {'at': None, 'equal_after': 'Extrusion1', 'not_compared': ['Pattern1'], 'differences': []}
    return {'part': 'plate', 'file': '/x/plate.ipt', 'verdict': 'differs', 'differences': ['volume +0.5%'], 'mode': 'first', 'departs': departs, 'features': feats,
            'loss': [{'subject': 'Fillet1', 'message': 'feature Fillet1 is carried over, but ...', 'code': 'feature-departs', 'severity': 'degraded'}]}


class Printed(unittest.TestCase):
    def test_the_departing_feature_with_its_numbers(self):
        lines = depart.describe(found())
        self.assertEqual(lines[0], 'plate.ipt: differs (volume +0.5%)')
        self.assertEqual(lines[1], '  departs at Fillet1 (fillet): volume +0.5076%, area +0.3401%')
        self.assertIn('    asked: radius d4 (2 mm), edges 4, tangent chain True', lines)
        self.assertIn('    loss: feature Fillet1 is carried over, but ...', lines)
        text = '\n'.join(lines)
        self.assertIn('rebuilt  bodies 1  volume 990.0000 mm³  area 590.0000 mm²', text)
        self.assertIn('file     bodies 1  volume 985.0000 mm³  area 588.0000 mm²', text)
        # what the fillet itself took away on each side
        self.assertIn('the feature itself (against Extrusion1, equal): rebuilt volume -10.0000, area -10.0000; file volume -15.0000, area -12.0000', text)
        self.assertIn('  equal before it: Extrusion1', lines)
        self.assertIn('  not compared: Pattern1 (pattern): the history kept with the stored solid has no step of this feature', lines)

    def test_one_line(self):
        self.assertEqual(depart.describe(found(), brief=True),
                         ['plate.ipt: differs (volume +0.5%) | departs at Fillet1 (fillet): volume +0.5076%, area +0.3401%; not compared: Pattern1'])

    def test_nothing_that_can_be_compared_departs(self):
        lines = depart.describe(found(at=None))
        self.assertEqual(lines[1], '  every feature that can be compared is equal up to Extrusion1')
        self.assertEqual(depart.kind_of(found(at=None)), 'not compared: pattern')

    def test_a_part_that_was_not_looked_at(self):
        failed = {'part': 'x', 'file': '/x/x.ipt', 'error': 'no result after 600 s (killed)'}
        self.assertEqual(depart.describe(failed), ['x.ipt: not looked at (no result after 600 s (killed))'])
        self.assertEqual(depart.kind_of(failed), 'not looked at')

    def test_groups(self):
        left_out = found(); left_out['features'][2]['status'] = 'left out'; left_out['file'] = '/y/plate.ipt'
        exact = {'part': 'e', 'file': '/x/e.ipt', 'verdict': 'exact', 'departs': {'at': None}, 'features': []}
        self.assertEqual(depart.kind_of(left_out), 'fillet (left out)')
        lines = depart.table([found(), found(), left_out, exact])
        self.assertIn('| fillet | 2 | 1 |', lines)
        self.assertIn('| fillet (left out) | 1 | 1 |', lines)
        self.assertIn('| no departure (exact) | 1 | 1 |', lines)


@unittest.skipUnless(shutil.which(inventor2sc.CLI) and os.path.isfile(os.path.join(ROOT, 'target', 'release', 'inventor2sc')), 'needs solidcraft-cli and the built inventor2sc')
class Fixtures(unittest.TestCase):
    def look(self, name, mode='--depart'):
        with tempfile.TemporaryDirectory() as out:
            return depart.look(0, os.path.join(ROOT, 'tests', 'fixtures', name), out, mode)

    def test_bar_departs_at_the_fillet_solidcraft_refuses(self):
        """SolidCraft 0.46.2 builds Fillet1 (four edges, 20 mm) exactly and refuses part of
        Fillet2 (twelve edges, 15 mm)."""
        r = self.look('bar.ipt')
        self.assertEqual(r['verdict'], 'differs')
        self.assertEqual((r['departs']['at'], r['departs']['kind'], r['departs']['equal_after']), ('Fillet2', 'fillet', 'Hole2'))
        at, equal, _ = depart.departing(r)
        self.assertEqual(at['status'], 'partly left out')
        self.assertEqual(at['inputs']['edges'], 12)
        self.assertEqual(equal['compared'], 'exact')
        self.assertAlmostEqual(equal['stored']['volume'], 1478932.5694, places=3)
        self.assertAlmostEqual(at['stored']['volume'], 1257685.8069, places=3)
        self.assertNotAlmostEqual(at['built']['volume'], at['stored']['volume'], places=0)
        self.assertEqual(depart.kind_of(r), 'fillet (partly left out)')
        # features after the first that departs are not compared unless asked
        self.assertNotIn('compared', r['features'][-1])
        # a lost feature explains the difference: the report names no departing feature
        self.assertFalse([l for l in r['loss'] if l['code'] == 'feature-departs'])

    def test_an_exact_part_departs_nowhere(self):
        r = self.look('verbinder.ipt', '--depart-all')
        self.assertEqual((r['verdict'], r['departs']['at']), ('exact', None))
        by = {f['name']: f for f in r['features']}
        self.assertEqual([by[n].get('compared') for n in ('Extrusion1', 'Extrusion2', 'Rundung1', 'Extrusion3', 'Rundung2')], ['exact'] * 5)
        # a mirror makes no face alone; its step is the first whose names list it as a maker
        self.assertEqual(by['Spiegeln1'].get('compared'), 'exact')
        self.assertEqual(depart.kind_of(r), 'no departure (exact)')


if __name__ == '__main__':
    unittest.main()
