"""A Fusion design through the installed plugin, end to end: `tools/check_fusion.py --plugin`
on one small design of the corpus. Skipped without solidcraft-cli, the built plugin
(out/autodesk-import.zip, or the file PLUGIN_ZIP names) or the corpus (never committed)."""
import contextlib, glob, io, os, shutil, sys, tempfile, unittest

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, os.path.join(ROOT, 'tools'))
import check_fusion

ZIP = os.environ.get('PLUGIN_ZIP') or os.path.join(ROOT, 'out', 'autodesk-import.zip')
# one body in a component placed once: the smallest design that has an occurrence
DESIGN = (glob.glob(os.path.join(check_fusion.FILES, '**', 'Lego.f3d'), recursive=True) + [None])[0]


@unittest.skipUnless(shutil.which('solidcraft-cli') and os.path.exists(ZIP) and DESIGN,
                     'needs solidcraft-cli, the built plugin (tools/package-plugin.sh) and corpus/fusion/files')
class ThroughThePlugin(unittest.TestCase):
    def test_a_design_opens_as_its_exact_solids_confirmed_in_the_plugin(self):
        with tempfile.TemporaryDirectory() as out:
            with contextlib.redirect_stdout(io.StringIO()):
                rows = check_fusion.main([DESIGN, '--plugin', '--plugin-zip', ZIP, '--out', out, '--jobs', '2'])
            self.assertEqual(len(rows), 1)
            opened = rows[0]['opened']
            plugin = opened['plugin']
            self.assertEqual((opened['result'], plugin['result'], plugin['differences']), ('DESIGN EXACT', 'PLUGIN EXACT', []))
            self.assertEqual(plugin['bodies'], {'reported': 1, 'in_design': 1, 'expected': 1, 'equal': 1, 'not_compared': 0})
            # SolidCraft confirmed the body inside the plugin, in one staged design
            self.assertFalse(plugin['unchecked'])
            self.assertEqual((plugin['check']['outcome'], plugin['check']['designs_staged']), ('bodies confirmed', 1))
            self.assertLess(plugin['budget']['memory_mib'], 128)
            # the plugins folder is the run's own
            self.assertTrue(os.path.isdir(os.path.join(out, 'plugins')))
            with open(os.path.join(out, 'check-fusion.md'), encoding='utf-8') as f:
                self.assertIn('Fusion files through the plugin: 1 files: 1 PLUGIN EXACT', f.read())


if __name__ == '__main__':
    unittest.main()
