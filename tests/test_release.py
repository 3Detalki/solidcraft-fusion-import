"""tools/release.py: what verifies a SolidCraft version and what its release says (no SolidCraft needed)."""
import os, sys, unittest
sys.path.insert(0, os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), 'tools'))
import release

RUN = {'run': 55, 'commit': 'abc1234', 'date': '2026-11-27', 'solidcraft': '0.49.1', 'parts': 100, 'exact': 40,
       'within_tolerance': 2, 'import_only': 20, 'differs': 30, 'no_reference': 5, 'no_solid': 3,
       'distinct_exact': 30, 'assemblies': {'assemblies': 10, 'exact': 6}}


class Release(unittest.TestCase):
    def test_the_workshop_listing_names_the_plugin_as_it_is(self):
        import json
        w, m = json.load(open(release.WORKSHOP)), json.load(open(release.MANIFEST))
        self.assertEqual(w['version'], m['version'])                     # the Workshop lists by tag
        self.assertEqual(w['min_app_version'], release.supported()[0])
        self.assertEqual(w['permissions'], sorted(k for k, v in m['runtime']['permissions'].items() if v))
        self.assertEqual([f['asset'] for f in w['files'] if f['role'] == 'package'], ['autodesk-import.zip'])
        for f in w['files']:
            if 'path' in f: self.assertTrue(os.path.exists(os.path.join(release.ROOT, f['path'])), f['path'])

    def test_set_version_moves_the_workshop_listing_too(self):
        import shutil, tempfile
        with tempfile.TemporaryDirectory() as d:
            saved = release.MANIFEST, release.CARGO, release.WORKSHOP
            try:
                for name in ('MANIFEST', 'CARGO', 'WORKSHOP'):
                    copy = os.path.join(d, os.path.basename(getattr(release, name)))
                    shutil.copy(getattr(release, name), copy); setattr(release, name, copy)
                release.set_version('9.8.7', '1.2.3')
                text = open(release.WORKSHOP).read()
                self.assertIn('"version": "9.8.7"', text)
                self.assertIn('"min_app_version": "1.2.3"', text)
                self.assertIn('"version": "9.8.7"', open(release.MANIFEST).read())
            finally:
                release.MANIFEST, release.CARGO, release.WORKSHOP = saved

    def test_claude_md_names_the_supported_version(self):
        version, about = release.supported()
        self.assertRegex(version, r'^\d+\.\d+\.\d+$')
        self.assertIn('solidcraft/', about)
        self.assertIn('craft:plugin@', about)

    def test_versions(self):
        self.assertEqual(release.next_version('0.1.0', [], '0.49.1'), '0.1.0')
        done = [{'version': '0.1.0', 'solidcraft': '0.49.1'}]
        self.assertEqual(release.next_version('0.1.0', done, '0.50.0'), '0.2.0')
        self.assertEqual(release.next_version('0.1.0', done, '0.49.1'), '0.1.1')

    def test_evidence_holds(self):
        self.assertEqual(release.evidence(RUN, '0.49.1', '0.49.1', [], []), [])

    def test_each_gap_stops_it(self):
        def stops(**kw):
            a = dict(run=RUN, sc_installed='0.49.1', sc_supported='0.49.1', entries=[], changed=[])
            a.update(kw)
            return release.evidence(**a)
        self.assertTrue(stops(sc_supported='0.48.1'))                     # not moved to the new version
        self.assertTrue(stops(run=dict(RUN, solidcraft='0.48.1')))        # run on the old version
        self.assertTrue(stops(run={k: v for k, v in RUN.items() if k != 'solidcraft'}))
        self.assertTrue(stops(run={k: v for k, v in RUN.items() if k != 'assemblies'}))
        self.assertTrue(stops(changed=['crates/inventor-core/src/lib.rs']))   # code after the run
        self.assertTrue(stops(sc_installed=None))
        same = [{'version': '0.1.0', 'solidcraft': '0.49.1', 'run': 55, 'counts': release.counts(RUN)}]
        self.assertTrue(stops(entries=same))                              # verified already

    def test_the_notes_name_fusion_and_its_run(self):
        f = {'run': 5, 'date': '2026-12-03', 'designs': 100, 'files': 40, 'solids': 90,
             'opened': {'files': 40, 'exact': 30, 'incomplete': 9, 'differs': 0}, 'plugin': {'exact': 29, 'refused': 2}}
        text = release.notes('0.3.0', '0.54.1', 'x', RUN, None, [], None, f)
        self.assertIn('`.f3d`, `.f3z`', text)
        self.assertIn('Fusion, run 5 (2026-12-03): 100 designs in 40 files; 90 (90.0 %)', text)
        self.assertIn('30 of 40 files exact, 9 incomplete', text)
        self.assertIn('through the plugin 29 exact, 2 refused', text)

    def test_fusions_run_must_be_on_the_installed_solidcraft(self):
        self.assertEqual(release.fusion_stop({'run': 5, 'solidcraft': '0.54.1-1-2'}, '0.54.1'), [])
        self.assertEqual(release.fusion_stop({'run': 5, 'solidcraft': '0.54.1'}, '0.54.1'), [])
        self.assertIn('0.52.0', release.fusion_stop({'run': 4, 'solidcraft': '0.52.0-1-2'}, '0.54.1')[0])
        self.assertTrue(release.fusion_stop(None, '0.54.1'))

    def test_a_fall_needs_a_reason(self):
        better = dict(RUN, exact=45)
        before = [{'version': '0.1.0', 'solidcraft': '0.48.1', 'run': 50, 'counts': release.counts(better)}]
        self.assertTrue(release.evidence(RUN, '0.49.1', '0.49.1', before, []))
        self.assertEqual(release.evidence(RUN, '0.49.1', '0.49.1', before, [], accept_drop='kernel change'), [])
        text = release.notes('0.2.0', '0.49.1', 'x', RUN, before[0], [], 'kernel change')
        self.assertIn('parts exact 45 → 40', text)
        self.assertIn('kernel change', text)

    def test_notes_name_the_version_first(self):
        text = release.notes('0.2.0', '0.49.1', 'design document `solidcraft/68`', RUN, None, ['feat(import): x'], None)
        self.assertTrue(text.startswith('# Autodesk Import 0.2.0 for SolidCraft 0.49.1\n'))
        self.assertIn('**Verified for SolidCraft 0.49.1**', text)
        for asset in ('autodesk-import.zip', 'batch-import.sh', 'batch-import.cmd', 'autodesk2sc-'):
            self.assertIn(asset, text)
        self.assertIn('- feat(import): x', text)


if __name__ == '__main__':
    unittest.main()
