"""tools/record_run.py counts a report and writes the table and the chart (no SolidCraft needed)."""
from unittest import mock
import json, os, sys, tempfile, unittest
sys.path.insert(0, os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), 'tools'))
import record_run



def setUpModule():
    # Fusion's recorded runs are each test's own: none unless it writes them
    global FUSION_SAVED, FUSION_TMP
    FUSION_SAVED, FUSION_TMP = record_run.FUSION_DATA, tempfile.TemporaryDirectory()
    record_run.FUSION_DATA = os.path.join(FUSION_TMP.name, 'results-fusion.json')


def tearDownModule():
    record_run.FUSION_DATA = FUSION_SAVED
    FUSION_TMP.cleanup()


class Fusion(unittest.TestCase):
    def test_a_fusion_run_is_counted_in_designs_and_shown_without_a_bar(self):
        with tempfile.TemporaryDirectory() as tmp:
            report = os.path.join(tmp, 'check-fusion.json')
            rows = [{'file': 'a.f3d', 'design': '', 'result': 'SOLIDS', 'solids': 3, 'others': 1},
                    {'file': 'b.f3z', 'design': '1.f3d', 'result': 'SOLIDS', 'solids': 1, 'others': 0},
                    {'file': 'b.f3z', 'design': '2.f3d', 'result': 'NO REFERENCE', 'solids': 0, 'others': 0},
                    {'file': 'c.f3d', 'design': '', 'result': 'NO SOLID', 'solids': 0, 'others': 0}]
            json.dump({'files': 3, 'sample': None, 'solidcraft': 'b1', 'designs': rows}, open(report, 'w'))
            run, sample = record_run.measure_fusion(report)
            self.assertEqual((run['designs'], run['files'], run['solids'], run['no_reference'], run['no_solid'], run['bodies'], sample), (4, 3, 2, 1, 1, 4, None))
            json.dump({'files': 1, 'sample': 'a sample of 1 files', 'designs': rows[:1]}, open(report, 'w'))
            self.assertEqual(record_run.measure_fusion(report)[1], 'a sample of 1 files')
            opened = lambda result, placed: {'result': result, 'totals': {'bodies': 2, 'bodies_placed': placed, 'occurrences': 3, 'placed': 3}}
            both = [dict(rows[0], opened=opened('DESIGN EXACT', 2)), rows[1], dict(rows[2], opened=opened('DESIGN INCOMPLETE', 1)), rows[3]]
            json.dump({'files': 3, 'sample': None, 'designs': both}, open(report, 'w'))
            o = record_run.measure_fusion(report)[0]['opened']
            self.assertEqual((o['files'], o['exact'], o['incomplete'], o['bodies'], o['occurrences']),
                             (2, 1, 1, {'distinct': 4, 'places': 3}, {'read': 6, 'placed': 6}))
            text = ''.join(record_run.fusion_section([dict(run, run=1, date='2026-12-02', commit='abc', change='x', opened=o)]))
            self.assertIn('### Opened as designs', text)
            self.assertIn('| 1 | 2026-12-02 | 2 | **50.0 %** | 50.0 % |', text)
            self.assertNotIn('plugin', record_run.measure_fusion(report)[0])       # a run without the third stage records none
            self.assertNotIn('### Through the plugin', text)
            self.assertNotIn('Not in the plugin', text)
            # the third stage (--plugin): what the plugin gives for each file, counted apart
            through = [dict(both[0], opened=dict(both[0]['opened'], plugin={'result': 'PLUGIN EXACT'})), both[1],
                       dict(both[2], opened=dict(both[2]['opened'], plugin={'result': 'REFUSED'})), both[3]]
            json.dump({'files': 3, 'sample': None, 'designs': through}, open(report, 'w'))
            got = record_run.measure_fusion(report)[0]
            self.assertEqual(got['opened'], o)
            self.assertEqual(got['plugin'], {'files': 2, 'exact': 1, 'incomplete': 0, 'unchecked': 0, 'differs': 0, 'no_reference': 0, 'no_solid': 0,
                                             'refused': 1, 'timeout': 0, 'error': 0})
            text = ''.join(record_run.fusion_section([dict(run, run=1, date='2026-12-02', commit='abc', change='x', opened=o),
                                                      dict(run, run=2, date='2026-12-03', commit='abd', change='y', opened=o, plugin=got['plugin'])]))
            self.assertIn('### Through the plugin', text)
            self.assertIn('1 of 2 files exact in run 2, 1 refused.', text)
            self.assertIn('| Run | Date | Files | Exact | Incomplete | Unchecked | Differs | No reference | No solid | Refused | Timeout | Error |', text)
            self.assertIn('| 2 | 2026-12-03 | 2 | **50.0 %** | 0.0 % | 0.0 % | 0.0 % | 0.0 % | 0.0 % | 50.0 % | 0.0 % | 0.0 % |', text)
            self.assertIn('| 1 | 2026-12-02 | – | – | – | – | – | – | – | – | – | – |', text)      # a run without the stage: dashes
            self.assertIn('No run yet', ''.join(record_run.fusion_section([])))
            self.assertEqual(record_run.not_open(), record_run.NOT_MEASURED)
            recorded = dict(run, run=1, date='2026-12-02', commit='abc', change='the first run')
            text = ''.join(record_run.fusion_section([recorded]))
            self.assertIn('| **Solids** | 2 | 50.0 % |', text)
            self.assertIn('- **Fusion run 1** (`abc`): the first run', text)
            json.dump([recorded], open(record_run.FUSION_DATA, 'w'))
            try:
                self.assertEqual(record_run.not_open(), [('Fusion designs', '4 designs', 'In work: all solids read in 50 % of the designs; they do not open yet')])
                self.assertIsNone(record_run.fusion_row())        # no run with the plugin stage: no bar
                json.dump([dict(recorded, plugin=got['plugin'])], open(record_run.FUSION_DATA, 'w'))
                with mock.patch.object(record_run, 'fusion_release', return_value=False):
                    self.assertIsNone(record_run.fusion_row())    # no release opens Fusion files yet: no bar
                with mock.patch.object(record_run, 'fusion_release', return_value='v0.3.0'):
                    self.assertEqual(record_run.fusion_row()[1], ('Fusion designs', '2 .f3d and .f3z files', 'files', 2,
                                     [('good', 'Exact', 1), ('solid', 'Incomplete (bodies left out)', 0), ('bad', 'Refused, unchecked or failed', 1)]))
                    self.assertEqual(record_run.not_open(), [])   # the bar takes the place of the "in work" row
            finally:
                os.remove(record_run.FUSION_DATA)


class RecordRun(unittest.TestCase):
    def test_a_run_names_its_solidcraft_version(self):
        with tempfile.TemporaryDirectory() as tmp:
            report = os.path.join(tmp, 'check-report.json')
            self.assertIsNone(record_run.solidcraft_of(report))
            json.dump({'solidcraft': '0.49.1-258289760-1795608472'}, open(os.path.join(tmp, 'check-report.run.json'), 'w'))
            self.assertEqual(record_run.solidcraft_of(report), '0.49.1')

    def test_no_solid_has_a_column_of_its_own(self):
        with tempfile.TemporaryDirectory() as tmp:
            parts = [{'part': 'a.ipt', 'result': 'EXACT'}, {'part': 'b.ipt', 'result': 'NO REFERENCE'},
                     {'part': 'c.ipt', 'result': 'NO SOLID'}, {'part': 'd.ipt', 'result': 'TIMEOUT'}]
            report = os.path.join(tmp, 'report.json'); json.dump(parts, open(report, 'w'))
            run = record_run.measure(report)
            self.assertEqual((run['no_reference'], run['no_solid'], run['other']), (1, 1, 1))
            self.assertEqual(run['percent']['no_solid'], 25.0)
            old = {'run': 1, 'date': '2026-11-20', 'commit': 'abc', 'change': 'before', 'parts': 4, 'exact': 1,
                   'within_tolerance': 0, 'import_only': 0, 'differs': 0, 'no_reference': 2, 'other': 1,
                   'distinct_parts': 4, 'distinct_exact': 1}
            new = dict(run, run=2, date='2026-11-21', commit='def', change='after')
            saved = record_run.TABLE, record_run.CHART
            record_run.TABLE, record_run.CHART = os.path.join(tmp, 'RESULTS.md'), os.path.join(tmp, 'status.svg')
            try:
                record_run.render([old, new])
            finally:
                record_run.TABLE, record_run.CHART = saved
            table = open(os.path.join(tmp, 'RESULTS.md')).read()
            self.assertIn('| No reference | No solid | Other |', table)
            self.assertIn('| **Unchecked or failed** | **2** | **50.0 %** |', table)
            self.assertIn('| **Correct** | **2** | **50.0 %** |', table)
            self.assertIn('| &emsp;No solid in the file | 1 | 25.0 % |', table)
            self.assertIn('| 2 | 2026-11-21 | 4 | **50.0 %** | 25.0 % | 0.0 % | 0.0 % | 25.0 % | 25.0 % | 25.0 % | – |', table)
            self.assertIn('| 1 | 2026-11-20 | 4 | **25.0 %** | 25.0 % | 0.0 % | 0.0 % | 50.0 % | – | 25.0 % | – |', table)
            chart = open(os.path.join(tmp, 'status.svg')).read()
            self.assertIn('Not yet: 2 files', chart)
            self.assertIn('Opens correctly: 2 files', chart)          # a file with no solid body counts as correct


def assembly(name, result, placed=3, left=None, constraints=None, plugin=None):
    """A row of check-assemblies.json as tools/check_assembly.py writes it."""
    r = {'assembly': name, 'file': '/x/' + name, 'set': 's', 'result': result, 'differences': [], 'left_out': left or {}, 'loss_codes': {},
         'totals': {'occurrences': placed + sum((left or {}).values()) + 1, 'placed': placed}, 'suppressed': 1,
         'bodies': {'expected': placed, 'measured': placed - 1, 'placement_only': 1, 'not_compared': 0}, 'seconds': 2}
    if constraints: r['constraints'] = constraints
    if plugin: r['plugin'] = {'result': plugin, 'left_out': {}, 'totals': {'placed': 1}}
    return r


ASSEMBLIES = [assembly('a.iam', 'ASSEMBLY EXACT', constraints={'read': 5, 'written': 3, 'left_out': {'assembly-constraint-refused': 1, 'assembly-constraint-kind': 1}}),
              assembly('b.iam', 'ASSEMBLY INCOMPLETE', left={'part-not-found': 2}),
              assembly('c.iam', 'NO REFERENCE', placed=0, left={'part-no-solid': 4}), assembly('d.iam', 'TIMEOUT', placed=0)]


class Kinds(unittest.TestCase):
    """Each kind of file is recorded apart: the parts as before, the assemblies in a block of their own."""
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory(); d = self.tmp.name
        self.report = os.path.join(d, 'check-report.json')
        json.dump([{'part': 'a.ipt', 'result': 'EXACT'}, {'part': 'b.ipt', 'result': 'DIFFERS'}], open(self.report, 'w'))
        json.dump({'importer': 'h1', 'solidcraft': 'b1', 'sample': False}, open(os.path.join(d, 'check-report.run.json'), 'w'))
        json.dump(ASSEMBLIES, open(os.path.join(d, 'check-assemblies.json'), 'w'))
        self.record = os.path.join(d, 'check-assemblies.run.json')
        json.dump({'importer': 'h1', 'solidcraft': 'b1', 'plugin': False, 'sample': False, 'seconds': 70, 'assemblies': 4}, open(self.record, 'w'))
        self.saved = record_run.TABLE, record_run.CHART

    def tearDown(self):
        record_run.TABLE, record_run.CHART = self.saved
        self.tmp.cleanup()

    def render(self, runs):
        record_run.TABLE, record_run.CHART = (os.path.join(self.tmp.name, n) for n in ('RESULTS.md', 'status.svg'))
        record_run.render(runs)
        return open(record_run.TABLE).read(), open(record_run.CHART).read()

    def test_the_parts_phase_is_timed_when_its_record_says(self):
        self.assertNotIn('seconds', record_run.measure(self.report))      # a record written before the time was kept
        json.dump({'importer': 'h1', 'solidcraft': 'b1', 'sample': False, 'seconds': 120}, open(os.path.join(self.tmp.name, 'check-report.run.json'), 'w'))
        self.assertEqual(record_run.measure(self.report)['seconds'], 120)

    def test_the_assemblies_block(self):
        b = record_run.beside(self.report)['assemblies']
        self.assertEqual((b['assemblies'], b['exact'], b['incomplete'], b['no_reference'], b['timeout'], b['differs']), (4, 1, 1, 1, 1, 0))
        self.assertEqual(b['percent']['exact'], 25.0)
        self.assertEqual(b['occurrences'], {'read': 16, 'placed': 6, 'suppressed': 4, 'left_out': 6, 'left_out_by_reason': {'part-no-solid': 4, 'part-not-found': 2}})
        self.assertEqual(b['bodies'], {'expected': 6, 'measured': 2, 'placement_only': 4, 'not_compared': 0})
        self.assertEqual(b['constraints'], {'read': 5, 'written': 3, 'refused': 1, 'not_imported': 1})
        self.assertNotIn('plugin', b)
        self.assertEqual(b['seconds'], 70)
        self.assertEqual(record_run.sampled(self.report, {'assemblies': b}), [])

    def test_what_the_plugin_would_give_is_counted_when_measured(self):
        rows = [dict(r, plugin={'result': 'ASSEMBLY EXACT', 'totals': {'placed': 2}}) for r in ASSEMBLIES]
        b = record_run.measure_assemblies(rows, {})
        self.assertEqual((b['plugin']['exact'], b['plugin']['placed'], b['percent']['plugin_exact']), (4, 8, 100.0))

    def test_another_importer_or_a_sample(self):
        json.dump({'importer': 'h2', 'solidcraft': 'b1', 'sample': False}, open(self.record, 'w'))
        self.assertEqual(record_run.beside(self.report), {})          # not mixed with the parts of another importer
        json.dump({'importer': 'h1', 'solidcraft': 'b1', 'sample': True}, open(self.record, 'w'))
        blocks = record_run.beside(self.report)
        self.assertEqual(record_run.sampled(self.report, blocks), ['assemblies'])

    def test_two_tables_and_the_old_runs(self):
        parts = record_run.measure(self.report)
        old = dict(parts, run=1, date='2026-11-20', commit='abc', change='parts only')
        table, chart = self.render([old])
        self.assertIn('### Parts (.ipt)', table)
        self.assertIn('No run has measured the assemblies yet', table)
        self.assertNotIn('.iam', chart)                              # the parts alone
        new = dict(parts, run=2, date='2026-11-21', commit='def', change='with assemblies', assemblies=record_run.beside(self.report)['assemblies'])
        table, chart = self.render([old, new])
        self.assertIn('| 2 | 2026-11-21 | 2 | **50.0 %** |', table)    # the parts' row as before
        self.assertIn('| 1 | 2026-11-20 | 2 | **50.0 %** |', table)
        asm = table[table.index('## All runs'):].split('### Assemblies (.iam)')[1]
        self.assertIn('| 2 | 2026-11-21 | 4 | **25.0 %** | 25.0 % | 0.0 % | 25.0 % | 25.0 % | 0.0 % | 6 of 16 | 2 of 6 | 3 of 5 | – |', asm)
        self.assertNotIn('| 1 |', asm)                                # an old run has no assemblies: absent, not zero
        self.assertIn('| **Exact** | **1** | **25.0 %** |', table)
        self.assertIn('Constraints: 5 read, 3 written, 1 refused by SolidCraft, 1 not imported.', table)
        self.assertIn('2 .ipt and 4 .iam files', chart)          # one bar for both kinds
        fusion = open(os.path.join(self.tmp.name, 'status-fusion.svg')).read()   # each system its own picture
        self.assertIn('Fusion: opens correctly', fusion)
        self.assertNotIn('Fusion', chart)
        self.assertIn('Opens correctly: 2 files', chart)              # 1 part correct, 1 assembly exact
        self.assertIn('Not yet: 2 files', chart)
        later = dict(parts, run=3, date='2026-11-22', commit='ghi', change='parts only again')
        table, chart = self.render([old, new, later])
        self.assertIn('Measured in run 2, not in run 3.', table)
        self.assertIn('assemblies: run 2,', chart)


if __name__ == '__main__':
    unittest.main()
