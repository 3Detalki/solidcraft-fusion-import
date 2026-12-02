"""tools/check_fusion.py: which files are designs, what a run counts and compares (no SolidCraft,
no Fusion file needed)."""
import os, sys, tempfile, unittest

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, os.path.join(ROOT, 'tools'))
import check_fusion


def row(file, result, design='', reasons=(), size=1000, solids=0, others=0):
    return {'file': file, 'design': design, 'result': result, 'reasons': list(reasons), 'solids': solids, 'others': others, 'bytes': size}


class Files(unittest.TestCase):
    def test_resource_forks_are_no_designs(self):
        with tempfile.TemporaryDirectory() as top:
            for name in ('a.f3d', 'b.F3Z', '._a.f3d', 'notes.txt', '__MACOSX/._c.f3d', '__MACOSX/c.f3d', 'sub/d.f3d'):
                path = os.path.join(top, name)
                os.makedirs(os.path.dirname(path), exist_ok=True)
                open(path, 'w').close()
            found = [check_fusion.label(p, [top]) for p in check_fusion.files([top])]
            self.assertEqual(found, ['a.f3d', 'b.F3Z', os.path.join('sub', 'd.f3d')])


class Report(unittest.TestCase):
    rows = [row('a.f3d', 'SOLIDS', solids=3, others=1),
            row('b.f3z', 'SOLIDS', '1.f3d', solids=1),
            row('b.f3z', 'INCOMPLETE', '2.f3d', ['spline-surface (VBL_SURF)'], size=500),
            row('c.f3d', 'NO REFERENCE', reasons=['spline-surface (VBL_SURF)', 'SolidCraft turns faces of the stored solid over'], size=90000),
            row('d.f3d', 'NO SOLID')]

    def test_the_summary_counts_designs_not_files(self):
        self.assertEqual(check_fusion.summary(self.rows, 4),
                         'Fusion designs (.f3d, .f3z): 5 designs in 4 files: 2 SOLIDS, 1 INCOMPLETE, 1 NO REFERENCE, 1 NO SOLID')

    def test_the_losses_of_the_choice_of_bodies_are_counted(self):
        loss = lambda code, count: {'code': code, 'count': count, 'message': ''}
        rows = [dict(self.rows[0], losses=[loss('bodies-not-chosen', 1)]),
                dict(self.rows[1], losses=[loss('blob-unnamed', 3), loss('bodies-not-chosen', 1)]), self.rows[2]]
        text = check_fusion.markdown(rows, 2, None, '')
        self.assertIn('| blob-unnamed | 1 | 3 |', text)
        self.assertIn('| bodies-not-chosen | 2 | 2 |', text)
        self.assertNotIn('choice of the bodies', check_fusion.markdown(self.rows, 4, None, ''))

    def test_blockers_name_the_smallest_file(self):
        found = check_fusion.blockers(self.rows)
        self.assertEqual([(why, n, check_fusion.key(r)) for why, n, r in found],
                         [('spline-surface (VBL_SURF)', 2, 'b.f3z!2.f3d'), ('SolidCraft turns faces of the stored solid over', 1, 'c.f3d')])

    def test_a_refusal_by_solidcraft_counts_once_whatever_file_and_faces_it_names(self):
        a = 'SolidCraft cannot measure the stored solid: error: BREP.1.smb.step: the operation failed: STEP import: no bodies (solid #11375: not imported: pcurves failed on 1 of 250 faces; first: face #11130: x)'
        b = 'SolidCraft cannot measure the stored solid: error: BREP.2.smbh.step: the operation failed: STEP import: no bodies (solid #12: not imported: pcurves failed on 3 of 267 faces (face #218, face #7595); first: y)'
        self.assertEqual(check_fusion.kind(a), 'SolidCraft cannot measure the stored solid: pcurves failed')
        found = check_fusion.blockers([row('a.f3d', 'NO REFERENCE', reasons=[a]), row('b.f3d', 'NO REFERENCE', reasons=[b], size=10)])
        self.assertEqual([(why, n, r['file']) for why, n, r in found], [('SolidCraft cannot measure the stored solid: pcurves failed', 2, 'b.f3d')])
        self.assertEqual(check_fusion.kind('lump with several shells'), 'lump with several shells')

    def test_changes_against_the_run_before(self):
        before = [row('a.f3d', 'INCOMPLETE'), row('b.f3z', 'SOLIDS', '1.f3d'), row('b.f3z', 'SOLIDS', '2.f3d'), row('c.f3d', 'INCOMPLETE')]
        gained, lost, moves = check_fusion.changes(self.rows, before)
        self.assertEqual((gained, lost), (['a.f3d'], ['b.f3z!2.f3d']))
        self.assertEqual(moves[('INCOMPLETE', 'NO REFERENCE')], 1)      # d.f3d is new: no move
        text = check_fusion.markdown(self.rows, 4, before, '')
        self.assertIn('Against the run before: 1 became SOLIDS, 1 no longer SOLIDS; 1 INCOMPLETE -> NO REFERENCE.', text)
        self.assertIn('4 solid bodies carried over', text)
        self.assertIn('| spline-surface (VBL_SURF) | 2 | `b.f3z!2.f3d` (0 KB) |', text)


if __name__ == '__main__':
    unittest.main()
