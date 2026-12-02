"""tools/assembly_refs.py: the survey of where assemblies find their files, run against a
stand-in for `autodesk2sc --references` (no Inventor file needed)."""
import json, os, stat, sys, tempfile, unittest
from pathlib import Path
sys.path.insert(0, os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), 'tools'))
import assembly_refs

# answers by assembly file name and reach, as `autodesk2sc --references` prints them (shortened)
STANDIN = r'''#!/usr/bin/env python3
import json, sys
path, reach = sys.argv[1], sys.argv[sys.argv.index("--reach") + 1]
name = path.rsplit("/", 1)[-1]
def ref(result, path="", how="", kind="part", loc=1, **more):
    return dict(result=result, path=path, how=how, kind=kind, location_kind=loc, **more)
def totals(**t):
    base = dict(assemblies=1, unread=0, references=0, found=0, by_stored_path=0, copies=0, ambiguous=0,
                not_reachable=0, not_reachable_below=0, missing=0, cycles=0, complete=False)
    base.update(t)
    return base
if name == "broken.iam":
    print("broken: cannot be read", file=sys.stderr); sys.exit(1)
if name == "empty.iam":
    print(json.dumps({"assemblies": [{"file": "s1/empty.iam", "release": 2014, "references": []}],
                      "totals": totals(complete=True)})); sys.exit(0)
refs = [ref("found", "s1/a/lid.ipt", "by stored path"), ref("found", "s1/parts/screw.ipt", "by stored path"),
        ref("missing", tried=["s1/a/gone.ipt"]),
        ref("found", "s1/a/x/pin.ipt", "by internal name: 2 of 3 files of that name are copies of the document, the nearest taken")]
if reach == "project":
    t = totals(references=4, found=3, by_stored_path=2, copies=1, missing=1)
else:
    t = totals(references=4, found=1, by_stored_path=1, not_reachable=2, not_reachable_below=1, missing=1)
print(json.dumps({"assemblies": [{"file": "s1/a/top.iam", "release": 2022, "references": refs}], "totals": t}))
'''


class Survey(unittest.TestCase):
    def test_sets_groups_and_release_groups(self):
        top = Path('/c')
        self.assertEqual(assembly_refs.set_of(top, Path('/c/github/o__r/x/a.iam')), Path('/c/github/o__r'))
        self.assertEqual(assembly_refs.set_of(top, Path('/c/autodesk-samples-2019/a/b.iam')), Path('/c/autodesk-samples-2019'))
        self.assertEqual(assembly_refs.group(top, Path('/c/autodesk-samples-2019')), 'Autodesk samples 2019')
        self.assertEqual(assembly_refs.group(top, Path('/c/github/o__r')), 'GitHub projects')
        self.assertEqual(assembly_refs.group(top, Path('/c/papacad-ball-screw')), 'PapaCAD')
        self.assertEqual([assembly_refs.release_group(y) for y in (2011, 2015, 2021, 2027, None)],
                         ['up to 2014', '2015 to 2018', '2019 to 2021', '2022 and later', 'unread'])

    def test_plugin_classes(self):
        t = dict(complete=False, missing=0, ambiguous=0, unread=0, not_reachable=2, not_reachable_below=1)
        self.assertEqual(assembly_refs.plugin_class(dict(t, complete=True)), 'complete')
        self.assertEqual(assembly_refs.plugin_class(t), 'outside')
        self.assertEqual(assembly_refs.plugin_class(dict(t, not_reachable=1)), 'below')
        self.assertEqual(assembly_refs.plugin_class(dict(t, missing=1)), 'nowhere')
        self.assertEqual(assembly_refs.plugin_class({'error': 'x'}), 'unread')

    def test_survey_against_a_stand_in(self):
        with tempfile.TemporaryDirectory() as tmp:
            tmp = Path(tmp)
            standin = tmp / 'autodesk2sc'
            standin.write_text(STANDIN)
            standin.chmod(standin.stat().st_mode | stat.S_IEXEC)
            corpus = tmp / 'files'
            for p in ('s1/a/top.iam', 's1/empty.iam', 's1/broken.iam', 's1/a/OldVersions/top.0001.iam', 's1/a/lid.ipt'):
                (corpus / p).parent.mkdir(parents=True, exist_ok=True)
                (corpus / p).write_bytes(b'')
            paths = list(assembly_refs.assemblies(corpus))
            self.assertEqual(sorted(p.name for p in paths), ['broken.iam', 'empty.iam', 'top.iam'])
            rows = [assembly_refs.survey_one(standin, corpus, p) for p in paths]
            text = assembly_refs.report(rows)
            self.assertIn('| 2022 and later | 1 | 1 | 0 | 0 |', text)
            self.assertIn('| up to 2014 | 1 | 0 | 1 | 0 |', text)
            self.assertIn('- not read (1): cannot be read', text)
            # top.iam: lid and pin below its folder, screw elsewhere, gone missing
            self.assertIn('| s1 | 3 | 2 | 4 | 2 | 1 | 2 | 1 | 0 | 1 | 1 |', text)
            self.assertIn('0 with one carrying the stored internal name, 1 with several', text)
            self.assertIn('| incomplete: files that are nowhere (or ambiguous, or an unreadable sub-assembly) | 1 | 100.0 % |', text)
            self.assertNotIn(str(tmp), text)


if __name__ == '__main__':
    unittest.main()
