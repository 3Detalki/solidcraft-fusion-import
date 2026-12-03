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


def opened(result, differences=(), **more):
    return dict({'result': result, 'differences': list(differences), 'left_out': {}, 'bodies': {}, 'seconds': 1, 'root': ''}, **more)


class Opened(unittest.TestCase):
    """The second stage: the file written as a design and opened."""

    def test_a_design_is_exact_only_when_nothing_is_left_out_and_nothing_differs(self):
        known = [{'world': 'a'}]
        self.assertEqual(check_fusion.judged([], known, {}, {}, {}), ('DESIGN EXACT', []))
        # what is placed is right, something is missing: by code, and what was not compared
        result, why = check_fusion.judged([], known, {'occurrence-unlisted': 2, 'body-not-read': 1}, {'no volume': 3}, {'x': 1})
        self.assertEqual(result, 'DESIGN INCOMPLETE')
        self.assertEqual(why[:2], ['1 left out: body-not-read', '2 left out: occurrence-unlisted'])
        self.assertIn('3 placements not compared', why[2])
        self.assertIn('1 placed bodies not compared', why[3])
        # a difference wins over what is left out; no body with a measure alone is no reference
        self.assertEqual(check_fusion.judged(['a: volume 1, expected 2'], known, {'body-not-read': 1}, {}, {})[0], 'DESIGN DIFFERS')
        self.assertEqual(len(check_fusion.judged(['d'] * 30, known, {}, {}, {})[1]), 21)
        self.assertEqual(check_fusion.judged([], [], {}, {'refused': 2}, {})[0], 'NO REFERENCE')

    def test_a_design_over_the_open_limit_is_not_opened_and_neither_right_nor_wrong(self):
        result, why = check_fusion.over_open_limit([], 265)
        self.assertEqual(result, 'NO REFERENCE')
        self.assertIn('265 MB', why[0]); self.assertIn('design-over-open-limit', why[0])
        # what the document itself shows wrong still differs
        self.assertEqual(check_fusion.over_open_limit(['top:1/pin:2: not in the document'], 265), ('DESIGN DIFFERS', ['top:1/pin:2: not in the document']))
        # the report counts it by its code, beside what is left out
        o = opened('NO REFERENCE', why, left_out={'occurrence-not-rigid': 4}, loss_codes={'design-over-open-limit': 1, 'occurrence-not-rigid': 4, 'body-removed': 2})
        self.assertEqual(check_fusion.opened_reasons(o), ['design-over-open-limit', 'occurrence-not-rigid'])
        self.assertEqual(check_fusion.opened_reasons(opened('NO REFERENCE', why, loss_codes={'design-over-open-limit': 1})), ['design-over-open-limit'])

    def test_nothing_placed_is_no_solid_only_when_nothing_is_missing(self):
        self.assertEqual(check_fusion.nothing_placed({}), 'NO SOLID')
        self.assertEqual(check_fusion.nothing_placed({'other-design-unresolved': 4}), 'NO REFERENCE')
        self.assertEqual(check_fusion.left_lines({'body-not-read': 2}, {'wire, spline-surface (VBL_SURF)': 2},
                                                 {'SolidCraft turns faces of the stored solid over': 1}),
                         ['2 left out: body-not-read', '2 bodies not read: wire, spline-surface (VBL_SURF)',
                          '1 bodies not confirmed: SolidCraft turns faces of the stored solid over'])

    def test_the_reasons_name_the_bodies_reasons_in_place_of_their_codes(self):
        o = opened('DESIGN INCOMPLETE', left_out={'body-not-read': 2, 'body-not-confirmed': 1, 'occurrence-unlisted': 3},
                   refused={'spline-surface (VBL_SURF), wire': 2},
                   not_confirmed={'SolidCraft cannot measure the stored solid: error: the body\'s STEP: the operation failed: STEP import: no bodies (solid #1: not imported: pcurves failed on 1 of 9 faces)': 1})
        self.assertEqual(check_fusion.opened_reasons(o),
                         ['body not confirmed: SolidCraft cannot measure the stored solid: pcurves failed',
                          'body not read: spline-surface (VBL_SURF)', 'body not read: wire', 'occurrence-unlisted'])
        # a design that differs is counted by what differs, without its names and numbers
        a = opened('DESIGN DIFFERS', ['top:1/pin:2 (pin): volume 12.5, expected 13'])
        b = opened('DESIGN DIFFERS', ['top:1/bolt:7 (bolt): volume 3.25e3, expected 4'])
        self.assertEqual(check_fusion.opened_reasons(a), check_fusion.opened_reasons(b))
        self.assertEqual(check_fusion.opened_reasons(opened('TIMEOUT', ['no result within 300 s'])), ['no result within 300 s'])
        self.assertEqual(check_fusion.opened_reasons(opened('DESIGN EXACT')), [])

    def test_the_second_stage_is_counted_by_files_apart_from_the_first(self):
        rows = [row('a.f3d', 'SOLIDS', solids=1), row('b.f3z', 'SOLIDS', '1.f3d'), row('b.f3z', 'SOLIDS', '2.f3d', size=700),
                row('c.f3d', 'NO REFERENCE', size=90), row('d.f3d', 'NO SOLID')]
        check_fusion.attach(rows, 'a.f3d', opened('DESIGN EXACT', totals={'bodies': 1, 'bodies_placed': 1, 'occurrences': 0, 'placed': 0, 'components': 1},
                                                  bodies={'measured': 1}), 5000)
        # the row of a file's root design carries it, whatever the order of the rows
        check_fusion.attach(rows, 'b.f3z', opened('DESIGN INCOMPLETE', ['3 left out: occurrence-unlisted'], root='2.f3d', left_out={'occurrence-unlisted': 3},
                                                  totals={'bodies': 4, 'bodies_placed': 9, 'occurrences': 12, 'placed': 9, 'components': 5},
                                                  bodies={'measured': 7, 'placement_only': 2}), 9000)
        check_fusion.attach(rows, 'c.f3d', opened('DESIGN INCOMPLETE', left_out={'occurrence-unlisted': 1, 'body-not-confirmed': 1},
                                                  not_confirmed={'SolidCraft turns faces of the stored solid over': 1}), 2000)
        check_fusion.attach(rows, 'd.f3d', opened('NO SOLID', loss_codes={'occurrence-removed': 3, 'body-removed': 2, 'body-no-solid': 1}), 100)
        check_fusion.attach(rows, 'e.f3z', opened('ERROR', ['no end record']), 50)      # a file without a row of the first stage
        self.assertEqual([check_fusion.key(r) for r in rows if r.get('opened')], ['a.f3d', 'b.f3z!2.f3d', 'c.f3d', 'd.f3d', 'e.f3z'])
        self.assertEqual(check_fusion.opened_summary(rows),
                         'Fusion files opened as designs: 5 files: 1 DESIGN EXACT, 2 DESIGN INCOMPLETE, 1 NO SOLID, 1 ERROR')
        # the first stage's numbers stay its own
        self.assertEqual(check_fusion.summary(rows[:5], 4), 'Fusion designs (.f3d, .f3z): 5 designs in 4 files: 3 SOLIDS, 1 NO REFERENCE, 1 NO SOLID')
        found = [(why, n, r['file']) for why, n, r in check_fusion.opened_blockers(rows)]
        self.assertEqual(found, [('occurrence-unlisted', 2, 'c.f3d'), ('body not confirmed: SolidCraft turns faces of the stored solid over', 1, 'c.f3d'),
                                 ('no end record', 1, 'e.f3z')])
        text = check_fusion.markdown(rows, 5, None, '')
        self.assertIn('## Opened as designs', text)
        self.assertIn('5 bodies in 10 places and 9 of 12 occurrences placed, in 6 components; 8 placed bodies measured in the design, 2 checked by their placement only', text)
        self.assertIn('| occurrence-unlisted | 2 | 4 |', text)
        self.assertIn('| occurrence-unlisted | 2 | `c.f3d` (1 KB) |', text)
        self.assertIn('- `b.f3z`: 3 left out: occurrence-unlisted', text)
        # what the timeline removed is counted apart, and is no loss
        self.assertIn('### What the timeline removed', text)
        self.assertIn('| occurrence-removed | 1 | 3 |', text)
        self.assertIn('| body-removed | 1 | 2 |', text)
        self.assertNotIn('| body-no-solid | 1 | 1 |', text)
        # a second run puts the new result in the place of the old one
        check_fusion.attach(rows, 'b.f3z', opened('DESIGN EXACT', root='1.f3d'), 9000)
        self.assertEqual([check_fusion.key(r) for r in rows if r['file'] == 'b.f3z' and r.get('opened')], ['b.f3z!1.f3d'])
        self.assertNotIn('## Opened as designs', check_fusion.markdown([row('a.f3d', 'SOLIDS')], 1, None, ''))


if __name__ == '__main__':
    unittest.main()
