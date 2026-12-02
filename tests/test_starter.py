"""Holds the importer to the best result reached on each starter part (tests/starter.json).

Run: python3 tools/run_tests.py        (needs the built `autodesk2sc`, solidcraft-cli and, for
the third-party parts, the corpus files; a part whose file is missing is skipped, since corpus/inventor/files
is not in the repository).

`reference` is the check against the solid stored in the part: a part that was exact must stay
exact, one within the stored solid's tolerance must stay at least that, one that was compared must
still be compared. `shape` is the weak bounding-box check.

SolidCraft's answers are read from and kept in out/cache/ as tools/check.py does: a part whose
script did not change is not rebuilt again."""
import json, os, sys, tempfile, unittest
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, os.path.join(ROOT, 'tools')); sys.path.insert(0, ROOT)
import check, starter

SHAPES = ['differs', 'unknown', 'inside', 'contains', 'match']      # worst to best
REFERENCES = ['none', 'differs', 'within tolerance', 'exact']      # worst to best


class Starter(unittest.TestCase):
    pass


def make(part):
    def test(self):
        path = os.path.join(ROOT, part['file'])
        if not os.path.exists(path): self.skipTest('missing: ' + part['file'])
        want = part['expect']
        with tempfile.TemporaryDirectory() as out:
            got = starter.run_part(part['file'], out, check.answers_folder())
        self.assertEqual(got['release'], want['release'])
        self.assertEqual(got['rebuild'], want['rebuild'], got['message'])
        self.assertGreaterEqual(REFERENCES.index(got['reference']), REFERENCES.index(want.get('reference', 'none')),
                                'reference check got worse: %s (%s)' % (got['reference'], '; '.join(got['differences'])))
        self.assertGreaterEqual(SHAPES.index(got['shape']), SHAPES.index(want['shape']), 'shape got worse: %s' % got['shape'])
        self.assertGreaterEqual(got['features_built'], want['features_built'])
        self.assertLessEqual(got['losses'], want['max_losses'], [l['message'] for l in got['loss_items']])
    return test


for _p in json.load(open(os.path.join(ROOT, 'tests', 'starter.json')))['parts']:
    if 'expect' in _p:
        setattr(Starter, 'test_' + ''.join(c if c.isalnum() else '_' for c in os.path.splitext(os.path.basename(_p['file']))[0]), make(_p))

if __name__ == '__main__':
    unittest.main()
