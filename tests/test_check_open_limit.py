"""A design over SolidCraft's open limit with a part SolidCraft refused alone (tools/check_assembly.py,
docs/WORKING-NOTES.md "A design over the open limit keeps its refused parts"): the check must not
give the importer `--refused`. Leaving the parts out before the first opening is "one opening less"
only for a design SolidCraft opens; one over the limit is refused for its size before any part,
and without those parts it can fall below the limit and be opened for minutes (472-0000 in run 54:
273 MB written, 252 MB without its two refused parts, TIMEOUT instead of DIFFERS in 41 s).

The plan of tests/test_assembly_design.py (`REFUSED`: a part whose STEP text SolidCraft does not
import), checked with two stand-ins: `inventor2sc` runs the built importer and, for its `--no-run`,
names the design over the limit in its report as the importer does for one of more than 256 MB;
`solidcraft-cli` refuses every design for its size as 0.49.1 does and runs the real program for
the parts' own measures. Needs the built `inventor2sc` and solidcraft-cli (seconds)."""
import json, os, shutil, sys, tempfile, unittest, unittest.mock
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, os.path.join(ROOT, 'tools'))
sys.path.insert(0, os.path.join(ROOT, 'tests'))
import check_assembly, inventor2sc
from test_assembly_design import NO_SOLID, REFUSED

IMPORTER = '''#!%(python)s
import json, os, subprocess, sys
args = sys.argv[1:]
with open(os.environ['STANDIN_LOG'], 'a') as f: f.write(json.dumps(args) + '\\n')
ran = subprocess.run([%(real)r] + args)
if ran.returncode == 0 and '--no-run' in args and os.environ.get('STANDIN_OVER'):
    out = args[args.index('-o') + 1]
    report = os.path.join(out, [n for n in os.listdir(out) if n.endswith('.report.json')][0])
    rep = json.load(open(report))
    rep['loss'].append({'code': 'design-over-open-limit', 'severity': 'degraded', 'message': 'over the open limit (stand-in)'})
    json.dump(rep, open(report, 'w'))
sys.exit(ran.returncode)
'''
CLI = '''#!%(python)s
import os, sys
args = sys.argv[1:]
if args and args[0] == 'run' and '--in' in args and args[args.index('--in') + 1].endswith('.document.json'):
    name = args[args.index('--in') + 1]
    print('error: %%s: file too large (273 MB; the limit for design files is 256 MB). Raise the limit in Preferences > General > Largest file to open, or start SolidCraft with --max-file-size (for example --max-file-size 2GB).' %% name, file=sys.stderr)
    sys.exit(1)
os.execv(%(real)r, [%(real)r] + args)
'''
TOO_LARGE = 'file too large (273 MB; the limit for design files is 256 MB)'


class OverOpenLimit(unittest.TestCase):
    def check(self, over):
        """(the row, the importer's calls) of the plan checked with the design named over the limit
        (`over`) or not."""
        real_cli = shutil.which(inventor2sc.CLI)
        if not real_cli: self.skipTest('solidcraft-cli is not installed')
        with tempfile.TemporaryDirectory() as tmp:
            bin_dir = os.path.join(tmp, 'bin'); os.makedirs(bin_dir)
            for name, text, real in (('inventor2sc', IMPORTER, inventor2sc.tool()), (inventor2sc.CLI, CLI, real_cli)):
                with open(os.path.join(bin_dir, name), 'w') as f: f.write(text % {'python': sys.executable, 'real': real})
                os.chmod(os.path.join(bin_dir, name), 0o755)
            d = os.path.join(tmp, 'plan'); os.makedirs(d)
            with open(os.path.join(d, 'bad.step'), 'w') as f: f.write(NO_SOLID)
            path = os.path.join(d, 'plan.json')
            with open(path, 'w') as f: json.dump(REFUSED, f)
            log = os.path.join(tmp, 'calls.log')
            env = {'PATH': bin_dir + os.pathsep + os.environ['PATH'], 'INVENTOR2SC': os.path.join(bin_dir, 'inventor2sc'), 'STANDIN_LOG': log, 'STANDIN_OVER': '1' if over else ''}
            with unittest.mock.patch.dict(os.environ, env):
                checker = check_assembly.Checker(jobs=2, timeout=300, cache=os.path.join(tmp, 'cache'))
                row = check_assembly.check(1, path, [d], os.path.join(tmp, 'out'), checker, plan=True)
            with open(log) as f: calls = [json.loads(l) for l in f]
        return row, calls

    def test_a_design_over_the_limit_is_opened_with_its_refused_parts(self):
        row, calls = self.check(over=True)
        self.assertTrue(any('--check-only' in c for c in calls), calls)
        self.assertFalse(any('--refused' in c for c in calls), calls)
        self.assertEqual(row['result'], 'ASSEMBLY DIFFERS', row)
        self.assertIn(TOO_LARGE, '; '.join(row['differences']))

    def test_a_design_within_the_limit_leaves_them_out_first(self):
        _, calls = self.check(over=False)
        self.assertTrue(any('--refused' in c for c in calls), calls)


if __name__ == '__main__':
    unittest.main()
