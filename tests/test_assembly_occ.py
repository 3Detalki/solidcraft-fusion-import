"""tools/assembly_occ.py: the survey of the occurrences of assemblies, run against a stand-in
for `inventor2sc --occurrences` (no Inventor file needed)."""
import json, os, stat, sys, tempfile, unittest
from pathlib import Path
sys.path.insert(0, os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), 'tools'))
import assembly_occ

# answers by assembly file name, as `inventor2sc --occurrences --check` prints them (shortened)
STANDIN = r'''#!/usr/bin/env python3
import json, sys
path = sys.argv[1]
name = path.rsplit("/", 1)[-1]
assert "--occurrences" in sys.argv and "--check" in sys.argv and "--root" in sys.argv
def occ(name, check=None, kind="part", result="found", placed=True, flags=0, names=None, **more):
    o = dict(id=1, name=name, name_from="browser", instance=1, names=names or {"browser": name},
             reference=0, document="x.ipt", kind=kind, result=result,
             flags=dict(suppressed=bool(flags & 1), grounded_presumed=bool(flags & 2), pattern_element=bool(flags & 4)))
    if placed:
        o["transform"] = dict(rotation=[[1, 0, 0], [0, 1, 0], [0, 0, 1]], translation_mm=[0, 0, 0], mirrored=bool(flags & 8))
    else:
        o["no_placement"] = "the file holds no placement for it"
    if check:
        o["check"] = check
    o.update(more)
    return o
if name == "broken.iam":
    print("broken: cannot be read", file=sys.stderr); sys.exit(1)
if name == "old.iam":
    print(json.dumps({"assemblies": [{"file": "s1/old.iam", "release": 2007,
        "occurrences_unread": "the blocks after the list of references do not read (the blocks after the list of references are not decoded for release 2007)"}]}))
    sys.exit(0)
bead = dict(id=9, name="", name_from="none", instance=1, names={}, document=None, flags=None,
            transform=dict(rotation=[], translation_mm=[], mirrored=False))
occs = [
    occ("Lid:1", dict(result="equal", off_mm=0.0), flags=2, names={"browser": "Lid:1", "default": "Lid:1"}),
    occ("Lid:2", dict(result="within bounds", off_mm=0.4), flags=4 | 8, pattern=dict(node=5, element=2),
        names={"browser": "Lid:2", "label": "Cover:2"}),
    occ("Pin:1", dict(result="differs", off_mm=3.0, how="the stored box is smaller than the solid"), flags=1),
    occ("Gone:1", dict(result="not checked", why="a file of it is not found"), result="missing"),
    occ("Sub:1", dict(result="equal", off_mm=0.001, levels=2, turned=True), kind="sub-assembly"),
    occ("Loose:1", placed=False),
    bead,
]
print(json.dumps({"assemblies": [{"file": "s1/a/top.iam", "release": 2022, "occurrences": occs},
                                 {"file": "s1/a/sub.iam", "release": 2022, "occurrences": [occ("Deep:1")]}]}))
'''


class Survey(unittest.TestCase):
    def test_release_groups_and_reasons(self):
        self.assertEqual([assembly_occ.release_group(y) for y in (2011, 2015, 2021, 2027, None)],
                         ['up to 2014', '2015 to 2021', '2015 to 2021', '2022 and later', 'unread'])
        # what differs from file to file is taken out of a reason
        self.assertEqual(assembly_occ.reason('block 3 of 17: end: not zero at offset 0x1f2a'),
                         'block N of N end: not zero at offset N')

    def test_survey_against_a_stand_in(self):
        with tempfile.TemporaryDirectory() as tmp:
            tmp = Path(tmp)
            standin = tmp / 'inventor2sc'
            standin.write_text(STANDIN)
            standin.chmod(standin.stat().st_mode | stat.S_IEXEC)
            corpus = tmp / 'files'
            for p in ('s1/a/top.iam', 's1/old.iam', 's1/broken.iam', 's1/a/OldVersions/top.0001.iam'):
                (corpus / p).parent.mkdir(parents=True, exist_ok=True)
                (corpus / p).write_bytes(b'')
            paths = list(assembly_occ.assemblies(corpus))
            rows = [assembly_occ.survey_one(standin, corpus, p, True) for p in paths]
            top = next(r for r in rows if r['path'].endswith('top.iam'))['counts']
            # the occurrences of the assembly itself only: not those of its sub-assembly
            self.assertEqual((top['occurrences'], top['with document'], top['with document and placement'],
                              top['no document'], top['document on disk']), (7, 6, 5, 1, 5))
            self.assertEqual((top['suppressed'], top['pattern elements'], top['mirrored'], top['without flags']), (1, 1, 1, 1))
            text = assembly_occ.report(rows)
            # 2022: 1 assembly, 7 occurrences, 1 without a document, 6 with, 5 placed; parts: 3
            # compared (1 equal, 1 within bounds, 1 differs); sub-assemblies: 1 compared, equal
            self.assertIn('| 2022 and later | 1 | 0 | 7 | 1 | 6 | 5 (83.3 %) | 5 | 3 | 1 (33.3 %) | 1 | 1 | 1 | 1 (100.0 %) | 0 | 0 | 1 | 1 | 1 |', text)
            self.assertIn('| up to 2014 | 1 | 1 | 0 |', text)
            self.assertIn('| unread | 1 | 1 | 0 |', text)
            self.assertIn('- 1 (up to 2014): the blocks after the list of references do not read', text)
            self.assertIn('- 1 (unread): broken: cannot be read', text)
            self.assertIn('  - check part: differs: the stored box is smaller than the solid: 1', text)
            self.assertIn('  - check part: not checked: a file of it is not found: 1', text)
            self.assertIn('  - no placement: the file holds no placement for it: 1', text)
            self.assertIn("  - names: default equals the browser's name: 1", text)
            self.assertIn("  - names: label differs from the browser's name: 1", text)
            self.assertIn('  - composed with turned placements, two or more levels: equal: 1', text)
            self.assertNotIn(str(tmp), text)
            self.assertNotIn('Lid', text)


if __name__ == '__main__':
    unittest.main()
